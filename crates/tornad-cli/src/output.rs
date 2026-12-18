use indicatif::{MultiProgress, ProgressBar};
use std::io::{IsTerminal, Write};
use std::{cell::RefCell, collections::BTreeMap};
use tornad_client::Event;

pub(crate) fn result(value: &impl serde::Serialize, human: &str, json: bool) -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    if json {
        serde_json::to_writer(&mut out, &serde_json::json!({"v":1,"data":value}))?;
        writeln!(out)?;
    } else {
        write!(out, "{human}")?;
    }
    Ok(())
}
pub(crate) struct Progress {
    json: bool,
    progress: MultiProgress,
    bars: RefCell<BTreeMap<String, ProgressBar>>,
}
impl Progress {
    pub fn new(json: bool) -> Self {
        Self {
            json,
            progress: MultiProgress::new(),
            bars: RefCell::default(),
        }
    }
    pub fn event(&self, event: Event) {
        if self.json {
            if let Ok(line) = serde_json::to_string(&serde_json::json!({"v":1,"event":event})) {
                let _ = writeln!(std::io::stderr().lock(), "{line}");
            }
            return;
        }
        match event {
            Event::Started { name, size } => {
                let bar = if std::io::stderr().is_terminal() {
                    self.progress.add(ProgressBar::new(size))
                } else {
                    ProgressBar::hidden()
                };
                bar.set_message(name.clone());
                self.bars.borrow_mut().insert(name, bar);
            }
            Event::Progress { name, bytes } => {
                if let Some(bar) = self.bars.borrow().get(&name) {
                    bar.set_position(bytes);
                }
            }
            Event::Finished { name } => {
                if let Some(bar) = self.bars.borrow_mut().remove(&name) {
                    bar.finish_and_clear();
                }
            }
            Event::Cached { .. } => {}
            Event::Published {
                id, url, created, ..
            } => {
                let verb = if created {
                    "Published"
                } else {
                    "Already published"
                };
                let _ = writeln!(
                    std::io::stderr().lock(),
                    "{verb}: {url}\nContent id: tornad:{id}"
                );
            }
            Event::Serving { id, address } => {
                let _ = writeln!(std::io::stdout().lock(), "{id}\n{address}");
            }
            Event::Synced { source, seq } => {
                let _ = writeln!(std::io::stderr().lock(), "Synced {source} (sequence {seq})");
            }
            Event::Warning { message } => {
                let _ = writeln!(std::io::stderr().lock(), "Warning: {message}");
            }
        }
    }
}
impl Drop for Progress {
    fn drop(&mut self) {
        let _ = self.progress.clear();
    }
}

pub(crate) fn browser(s: &tornad_client::BrowserStats, json: bool) {
    let line = if json {
        serde_json::json!({"v":1, "event":{"type":"webrtc", "stats":s}}).to_string()
    } else {
        format_browser(s)
    };
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

fn format_browser(s: &tornad_client::BrowserStats) -> String {
    fn number(value: Option<impl std::fmt::Display>) -> String {
        value.map_or_else(|| "-".into(), |n| n.to_string())
    }
    let mode = if s.probed { "probed" } else { "legacy" };
    let phase = if s.closed { "closed" } else { "open" };
    format!(
        "WebRTC #{} {mode} {phase} setup={}ms elapsed={}ms QUIC={:.2}MB/s bytes={} sent={} lost={} acks={} tx_drops={} rx_drops={} rtt_us={} cwnd={} mtu={} sctp_pending={}",
        s.session,
        s.setup_ms,
        s.elapsed_ms,
        s.bytes_per_second as f64 / 1e6,
        s.quic_bytes,
        s.sent,
        s.lost,
        s.acks,
        s.tx_drops,
        s.rx_drops,
        number(s.rtt_us),
        number(s.cwnd),
        number(s.mtu),
        number(s.sctp_pending),
    )
}

#[test]
fn verbose_line_distinguishes_drops_from_quic_loss() {
    let sample = tornad_client::BrowserStats {
        session: 2,
        probed: true,
        elapsed_ms: 2000,
        bytes_per_second: 13_250_000,
        quic_bytes: 26_500_000,
        sent: 22304,
        lost: 43,
        tx_drops: 4,
        rx_drops: 3,
        mtu: Some(1200),
        ..Default::default()
    };
    assert_eq!(
        format_browser(&sample),
        "WebRTC #2 probed open setup=0ms elapsed=2000ms QUIC=13.25MB/s bytes=26500000 sent=22304 lost=43 acks=0 tx_drops=4 rx_drops=3 rtt_us=- cwnd=- mtu=1200 sctp_pending=-"
    );
}
