//! How fast a seeder sends content.

use noq_proto::{
    RttEstimator,
    congestion::{Bbr3Config, Controller, ControllerFactory, ControllerMetrics},
};
use std::{
    any::Any,
    sync::Arc,
    time::{Duration, Instant},
};

/// BBR3 measures the line. A controller that halves its window for each loss crawls on a long
/// line that loses one packet in a thousand.
#[derive(Debug)]
pub(crate) struct ContentRate;

impl ControllerFactory for ContentRate {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(CatchUp::new(now, mtu))
    }
}

/// BBR3 with a pace that a late sender can catch up with.
///
/// noq 1.7 drops what a sender that wakes up late could not send. BBR3 takes the gap for a slower
/// line and stays there: a seeder crawls on a busy computer, or with the coarse timers of Windows
/// (<https://github.com/n0-computer/noq/issues/939>). Here, what is late leaves at once, up to the
/// window of BBR3.
///
/// Forward every method: those with a default do nothing, and BBR3 needs them.
#[derive(Debug)]
struct CatchUp {
    bbr: Box<dyn Controller>,
    /// What is left of the first ten packets, which do not wait for the window of BBR3.
    first: u64,
    /// The round trip is long enough to tell that data waits in the line.
    queued: bool,
    /// How many bytes behind its pace the sender was when it sent its last packet.
    behind: f64,
    last: Instant,
    /// The window or a lack of data held the next packet back. It is not late: a burst after
    /// each acknowledgement overflows the UDP buffer of a slow page.
    held: bool,
}

impl CatchUp {
    /// Until it has measured a round trip, noq 1.7 paces BBR3 as if it took 1 ms, and startup
    /// never lowers that rate. The usual window of ten packets then leaves at 33 MB/s, which
    /// overflows the UDP buffer of a browser. BBR3 therefore starts with two packets, at 7 MB/s,
    /// and `first` lets the ten leave.
    fn new(now: Instant, mtu: u16) -> Self {
        let mut config = Bbr3Config::default();
        config.initial_window(2 * u64::from(mtu));
        Self {
            bbr: Arc::new(config).build(now, mtu),
            first: 10 * u64::from(mtu),
            queued: false,
            behind: 0.0,
            last: now,
            held: true,
        }
    }

    fn acknowledged(&mut self, bytes: u64, rtt: Duration, shortest_rtt: Duration) {
        self.first = self.first.saturating_sub(bytes);
        self.queued = rtt > shortest_rtt * 5 / 4;
    }

    /// The pace in bytes per second. BBR3 in noq 1.7 forgets its best rate after two rounds and
    /// then stays 10 % below the line. Make up for it, but only until data waits in the line:
    /// going on would let the most distant of two pages push the other one out.
    fn pace(&self) -> f64 {
        let gain = if self.queued { 1.0 } else { 1.1 };
        gain * self.bbr.metrics().pacing_rate.unwrap_or(0) as f64
    }

    fn behind(&self, now: Instant) -> f64 {
        if self.held {
            return 0.0;
        }
        self.behind + self.pace() * now.saturating_duration_since(self.last).as_secs_f64()
    }
}

impl Controller for CatchUp {
    fn metrics(&self) -> ControllerMetrics {
        let mut metrics = self.bbr.metrics();
        if self.behind(Instant::now()) > 0.0 {
            // Without a pace, noq derives one from the window: this one is no limit.
            metrics.pacing_rate = None;
            metrics.congestion_window = u64::MAX;
        } else {
            metrics.pacing_rate = Some(self.pace() as u64);
        }
        metrics
    }

    fn on_packet_sent(&mut self, now: Instant, bytes: u16, pn: u64) {
        self.behind = self.behind(now) - f64::from(bytes);
        self.last = now;
        self.held = false;
        self.bbr.on_packet_sent(now, bytes, pn);
    }

    fn on_cwnd_limited(&mut self) {
        self.held = true;
        self.bbr.on_cwnd_limited();
    }

    fn on_end_acks(
        &mut self,
        now: Instant,
        in_flight: u64,
        app_limited: bool,
        largest_acked: Option<u64>,
    ) {
        self.held |= app_limited;
        self.bbr
            .on_end_acks(now, in_flight, app_limited, largest_acked);
    }

    fn on_sent(&mut self, now: Instant, bytes: u64, largest_pn: u64) {
        self.bbr.on_sent(now, bytes, largest_pn);
    }

    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        pn: u64,
        app_limited: bool,
        rtt: &RttEstimator,
    ) {
        self.acknowledged(bytes, rtt.get(), rtt.min());
        self.bbr.on_ack(now, sent, bytes, pn, app_limited, rtt);
    }

    fn on_congestion_event(
        &mut self,
        now: Instant,
        sent: Instant,
        persistent: bool,
        ecn: bool,
        lost_bytes: u64,
        largest_lost: u64,
    ) {
        self.bbr
            .on_congestion_event(now, sent, persistent, ecn, lost_bytes, largest_lost);
    }

    fn on_packet_lost(&mut self, lost_bytes: u16, pn: u64, now: Instant) {
        self.bbr.on_packet_lost(lost_bytes, pn, now);
    }

    fn on_spurious_congestion_event(&mut self) {
        self.bbr.on_spurious_congestion_event();
    }

    fn on_mtu_update(&mut self, mtu: u16) {
        self.bbr.on_mtu_update(mtu);
    }

    fn on_ack_frequency_update(&mut self, threshold: u64, max_delay: Duration) {
        self.bbr.on_ack_frequency_update(threshold, max_delay);
    }

    fn window(&self) -> u64 {
        self.bbr.window().max(self.first)
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            bbr: self.bbr.clone_box(),
            ..*self
        })
    }

    fn initial_window(&self) -> u64 {
        self.bbr.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self.bbr.into_any()
    }
}

#[test]
fn only_a_late_sender_catches_up() {
    let now = Instant::now();
    let past = now - Duration::from_millis(100);
    let late = |rate: &dyn Controller| rate.metrics().pacing_rate.is_none();
    let mut rate = Arc::new(ContentRate).build(past, 1200);
    rate.on_packet_sent(past, 1200, 0);
    assert!(late(&*rate));
    rate.on_cwnd_limited();
    assert!(!late(&*rate), "the window held it back");
    rate.on_packet_sent(past, 1200, 1);
    assert!(late(&*rate));
    rate.on_end_acks(now, 1200, true, None);
    assert!(!late(&*rate), "it had nothing to send");
    rate.on_packet_sent(past, 1200, 2);
    let mut sent = 3;
    while late(&*rate) {
        rate.on_packet_sent(now, 1200, sent);
        sent += 1;
    }
    // At 7 MB/s, for the 100 ms and for as long as this loop takes.
    let most = past.elapsed().as_secs_f64() * 8e6 / 1200.0;
    assert!((500..most as u64).contains(&sent), "{sent} of {most}");
}

#[test]
fn ten_packets_start_slowly_enough_for_a_browser() {
    let mut rate = CatchUp::new(Instant::now(), 1200);
    assert_eq!(rate.window(), 12_000);
    assert!(rate.pace() < 10e6);
    rate.acknowledged(12_000, Duration::ZERO, Duration::ZERO);
    assert_eq!(rate.window(), rate.bbr.window());
}

#[test]
fn goes_faster_than_bbr_until_data_waits_in_the_line() {
    let mut rate = CatchUp::new(Instant::now(), 1200);
    let mut gain = |rtt| {
        rate.acknowledged(0, Duration::from_millis(rtt), Duration::from_millis(20));
        100.0 * rate.pace() / rate.bbr.metrics().pacing_rate.unwrap_or(0) as f64
    };
    assert_eq!(gain(25).round() as u64, 110);
    assert_eq!(gain(26).round() as u64, 100);
}
