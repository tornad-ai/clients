//! Per-connection counters. No peer descriptions or application identifiers.
use iroh::endpoint::Connection;
use std::{
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use webrtc::data_channel::DataChannel;

/// Local sender statistics for one authenticated browser connection.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct BrowserStats {
    /// Process-local sequence number unrelated to the peer's identity.
    pub session: u64,
    /// The one-chunk probe succeeded before the QUIC handshake.
    pub probed: bool,
    /// Time from accepting signaling to authenticating the data connection.
    pub setup_ms: u64,
    /// Time since authentication.
    pub elapsed_ms: u64,
    /// Final sample, including interrupted transfers.
    pub closed: bool,
    /// Cumulative QUIC bytes sent including retransmits and protocol overhead.
    pub quic_bytes: u64,
    /// QUIC sender rate in bytes per second over the last interval.
    pub bytes_per_second: u64,
    /// Cumulative QUIC packets sent.
    pub sent: u64,
    /// Cumulative packets declared lost by QUIC.
    pub lost: u64,
    /// Cumulative ACK and PATH_ACK frames received.
    pub acks: u64,
    /// Local datagrams dropped at the outgoing queue.
    pub tx_drops: usize,
    /// Local datagrams dropped at the incoming queue.
    pub rx_drops: usize,
    /// Smoothed round-trip time in microseconds on the selected QUIC path.
    pub rtt_us: Option<u64>,
    /// Current congestion window in bytes.
    pub cwnd: Option<u64>,
    /// QUIC payload limit in bytes.
    pub mtu: Option<u16>,
    /// Sampled bytes waiting for SCTP acknowledgement or abandonment.
    pub sctp_pending: Option<usize>,
}

pub(super) struct Monitor<'a> {
    conn: &'a Connection,
    tx: &'a mpsc::Sender<BrowserStats>,
    tx_drops: &'a AtomicUsize,
    rx_drops: &'a AtomicUsize,
    since: Instant,
    sample: BrowserStats,
}

fn rate(bytes: u64, elapsed_ms: u64) -> u64 {
    bytes
        .saturating_mul(1000)
        .checked_div(elapsed_ms)
        .unwrap_or_default()
}

impl<'a> Monitor<'a> {
    pub(super) fn new(
        conn: &'a Connection,
        tx: &'a mpsc::Sender<BrowserStats>,
        probed: bool,
        setup: Duration,
        tx_drops: &'a AtomicUsize,
        rx_drops: &'a AtomicUsize,
    ) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut monitor = Self {
            conn,
            tx,
            tx_drops,
            rx_drops,
            since: Instant::now(),
            sample: BrowserStats {
                session: NEXT.fetch_add(1, Ordering::Relaxed),
                probed,
                setup_ms: setup.as_millis() as u64,
                ..Default::default()
            },
        };
        monitor.record(false, None);
        monitor
    }

    pub(super) async fn watch(mut self, channel: &dyn DataChannel) -> ! {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            self.record(false, channel.outstanding_bytes().await.ok());
        }
    }

    fn record(&mut self, closed: bool, pending: Option<usize>) {
        let elapsed_ms = self.since.elapsed().as_millis() as u64;
        let stats = self.conn.stats();
        let s = &mut self.sample;
        s.closed = closed;
        s.bytes_per_second = rate(
            stats.udp_tx.bytes.saturating_sub(s.quic_bytes),
            elapsed_ms - s.elapsed_ms,
        );
        s.elapsed_ms = elapsed_ms;
        s.quic_bytes = stats.udp_tx.bytes;
        s.sent = stats.sent_packets;
        s.lost = stats.lost_packets;
        s.acks = stats.frame_rx.acks + stats.frame_rx.path_acks;
        s.tx_drops = self.tx_drops.load(Ordering::Relaxed);
        s.rx_drops = self.rx_drops.load(Ordering::Relaxed);
        s.sctp_pending = pending;
        let path = self
            .conn
            .paths()
            .iter()
            .find(|p| p.is_selected())
            .map(|p| p.stats());
        s.rtt_us = path.as_ref().map(|p| p.rtt.as_micros() as u64);
        s.cwnd = path.as_ref().map(|p| p.cwnd);
        s.mtu = path.map(|p| p.current_mtu);
        // Diagnostics must never delay an upload, even if the CLI has stopped reading.
        let _ = self.tx.try_send(s.clone());
    }
}

impl Drop for Monitor<'_> {
    fn drop(&mut self) {
        // The channel may close while the blob handler is still running.
        self.record(true, None);
    }
}

#[test]
fn sender_rate_uses_the_measured_interval() {
    assert_eq!(rate(3_250_000, 2500), 1_300_000);
    assert_eq!(rate(0, 2000), 0);
    assert_eq!(rate(100, 0), 0);
}
