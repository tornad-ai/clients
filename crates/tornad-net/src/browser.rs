//! Browser negotiation uses one short iroh stream. The data endpoint has
//! exactly one transport and shares the normal provider's authorization hook.
mod stats;
use bytes::{Bytes, BytesMut};
use iroh::{
    SecretKey,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use iroh_blobs::BlobsProtocol;
use rtc::ice::mdns::MulticastDnsMode;
pub use stats::BrowserStats;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, Semaphore, mpsc},
    time::timeout,
};
use tornad_rtc::{Link, MAX_PACKET, MAX_SDP, PROBE_SIZE, description};
use webrtc::{
    data_channel::{DataChannel, DataChannelEvent},
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfigurationBuilder,
        RTCIceGatheringState, RTCIceServer, RTCSessionDescription, SettingEngineBuilder,
    },
};

const SETUP: Duration = Duration::from_secs(12);

// Signaling-only attribute. Older peers strip it before processing SDP.
const PROBE: &str = "a=x-tornad-probe:1200\r\n";
const SCTP_HEADERS: u32 = 12 + 16;

/// Bytes in flight or waiting in the data channel. A page gets at most this much per round
/// trip: 512 KiB would allow 5 MB/s at 100 ms. Chrome and Safari allow 4.5 MiB in flight.
const SEND_BUFFER: u32 = 8 * 1024 * 1024;

fn requests_probe(raw: &str, filtered: &str) -> bool {
    raw.strip_suffix(PROBE)
        .is_some_and(|sdp| sdp.ends_with("\r\n"))
        && filtered.len() + PROBE.len() <= MAX_SDP
        && !filtered
            .lines()
            .any(|line| line.starts_with("a=candidate:") && line.ends_with(" typ relay"))
}

fn append_probe(answer: &mut String) -> io::Result<()> {
    if answer.len() + PROBE.len() > MAX_SDP {
        return Err(invalid(()));
    }
    answer.push_str(PROBE);
    Ok(())
}

/// QUIC can only set the rate if it sees each loss. A channel that resends hides them.
async fn shows_losses(dc: &dyn DataChannel) -> bool {
    matches!(
        (dc.ordered().await, dc.max_retransmits().await),
        (Ok(false), Ok(Some(0)))
    )
}

async fn answer_probe(dc: &dyn DataChannel) -> io::Result<()> {
    dc.send(BytesMut::zeroed(PROBE_SIZE.into()))
        .await
        .map_err(invalid)
}

async fn probe_path(dc: &dyn DataChannel) -> io::Result<()> {
    while let Some(event) = dc.poll().await {
        match event {
            DataChannelEvent::OnOpen => {}
            DataChannelEvent::OnMessage(msg) if msg.data.as_ref() == [0] => {
                return answer_probe(dc).await;
            }
            DataChannelEvent::OnBufferedAmountLow | DataChannelEvent::OnBufferedAmountHigh => {}
            _ => break,
        }
    }
    Err(invalid(()))
}

pub(crate) struct Browser {
    key: SecretKey,
    blobs: BlobsProtocol,
    stun: Option<String>,
    slots: Semaphore,
    stats: Option<mpsc::Sender<BrowserStats>>,
}

impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Browser").finish_non_exhaustive()
    }
}

impl Browser {
    pub(crate) fn new(
        key: SecretKey,
        blobs: BlobsProtocol,
        stun: Option<String>,
        stats: Option<mpsc::Sender<BrowserStats>>,
    ) -> Self {
        Self {
            key,
            blobs,
            stun,
            slots: Semaphore::new(8),
            stats,
        }
    }
}

// UDP connect selects the multicast interface without sending a packet.
// A missing route must not disable connections over public ICE candidates.
fn multicast_interface() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("224.0.0.251:5353").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    matches!(ip, std::net::IpAddr::V4(v) if v.is_private()).then_some(ip)
}

struct Events {
    gathered: Notify,
    channel: mpsc::Sender<Arc<dyn DataChannel>>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for Events {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            self.gathered.notify_one();
        }
    }

    async fn on_data_channel(&self, channel: Arc<dyn DataChannel>) {
        let _ = self.channel.try_send(channel);
    }
}

// Do not surface peer descriptions, addresses or ICE credentials in router errors.
fn invalid<T>(_: T) -> io::Error {
    io::ErrorKind::InvalidData.into()
}

impl ProtocolHandler for Browser {
    async fn accept(&self, control: Connection) -> Result<(), AcceptError> {
        let Ok(_slot) = self.slots.try_acquire() else {
            return Ok(());
        };
        let started = Instant::now();
        let remote = control.remote_id();
        let (mut send, offer, probe) = timeout(SETUP, async {
            let (send, mut recv) = control.accept_bi().await.map_err(invalid)?;
            let raw = recv.read_to_end(MAX_SDP).await.map_err(invalid)?;
            let raw = std::str::from_utf8(&raw).map_err(invalid)?;
            let text = description(raw).ok_or_else(|| invalid(()))?;
            let probe = requests_probe(raw, &text);
            let offer = RTCSessionDescription::offer(text).map_err(invalid)?;
            io::Result::Ok((send, offer, probe))
        })
        .await
        .map_err(invalid)??;

        let (channel, mut incoming) = mpsc::channel(1);
        let events = Arc::new(Events {
            gathered: Notify::new(),
            channel,
        });
        let servers = self
            .stun
            .iter()
            .map(|url| RTCIceServer {
                urls: vec![url.clone()],
                ..Default::default()
            })
            .collect();
        // QUIC alone sets the rate. An SCTP window smaller than the buffer would shrink for the
        // same losses, then grow back by one packet per round trip.
        let mut settings = SettingEngineBuilder::new().with_sctp_min_congestion_window(SEND_BUFFER);
        if probe {
            settings = settings.with_sctp_mtu(u32::from(PROBE_SIZE) + SCTP_HEADERS);
        }
        if let Some(ip) = multicast_interface() {
            settings = settings
                .with_multicast_dns_mode(MulticastDnsMode::QueryAndGather)
                .with_multicast_dns_local_ip(Some(ip))
                .with_multicast_dns_local_name(tornad_rtc::local_name(remote));
        }
        let pc = PeerConnectionBuilder::new()
            .with_setting_engine(settings.build())
            .with_configuration(
                RTCConfigurationBuilder::new()
                    .with_ice_servers(servers)
                    .build(),
            )
            .with_handler(events.clone())
            .with_udp_addrs(vec!["0.0.0.0:0"])
            .with_data_channel_send_buffer_limit(SEND_BUFFER as usize)
            .build()
            .await
            .map_err(invalid)?;

        let setup = timeout(SETUP, async {
            pc.set_remote_description(offer).await.map_err(invalid)?;
            let answer = pc.create_answer(None).await.map_err(invalid)?;
            pc.set_local_description(answer).await.map_err(invalid)?;
            let _ = timeout(Duration::from_secs(3), events.gathered.notified()).await;
            let answer = pc.local_description().await.ok_or_else(|| invalid(()))?;
            let mut text = tornad_rtc::answer(&answer.sdp, remote).ok_or_else(|| invalid(()))?;
            if probe {
                append_probe(&mut text)?;
            }
            send.write_all(text.as_bytes()).await.map_err(invalid)?;
            send.finish().map_err(invalid)?;
            let dc = incoming.recv().await.ok_or_else(|| invalid(()))?;
            if !shows_losses(dc.as_ref()).await {
                return Err(invalid(()));
            }
            let link = if probe {
                probe_path(dc.as_ref()).await?;
                tornad_rtc::bind_probed(self.key.clone(), iroh_blobs::ALPN).await?
            } else {
                tornad_rtc::bind(self.key.clone(), Some(iroh_blobs::ALPN)).await?
            };
            io::Result::Ok((dc, link))
        })
        .await;
        drop(control);
        let result = match setup {
            Ok(Ok((dc, link))) => self.serve(dc, link, remote, probe, started).await,
            Ok(Err(err)) => Err(err.into()),
            Err(_) => Ok(()),
        };
        let _ = pc.close().await;
        result
    }
}

impl Browser {
    async fn serve(
        &self,
        dc: Arc<dyn DataChannel>,
        link: Link,
        remote: iroh::EndpointId,
        probe: bool,
        started: Instant,
    ) -> Result<(), AcceptError> {
        let Link {
            endpoint,
            inbound,
            mut outbound,
            outbound_drops,
        } = link;
        let inbound_drops = AtomicUsize::new(0);
        let receive = async {
            while let Some(event) = dc.poll().await {
                match event {
                    // The page asks again when the answer was lost. No QUIC packet is one byte.
                    // Sending fails only on a closed channel, which ends this loop by itself.
                    DataChannelEvent::OnMessage(msg) if probe && msg.data.as_ref() == [0] => {
                        let _ = answer_probe(dc.as_ref()).await;
                    }
                    DataChannelEvent::OnMessage(msg)
                        if !msg.data.is_empty() && msg.data.len() <= MAX_PACKET =>
                    {
                        match inbound.try_reserve() {
                            Ok(slot) => slot.send(msg.data.to_vec()),
                            Err(mpsc::error::TrySendError::Full(_)) => {
                                inbound_drops.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(mpsc::error::TrySendError::Closed(_)) => break,
                        }
                    }
                    DataChannelEvent::OnOpen => {}
                    DataChannelEvent::OnClose
                    | DataChannelEvent::OnError
                    | DataChannelEvent::OnMessage(_) => break,
                    _ => {}
                }
            }
        };
        let transmit = async {
            while let Some(packet) = outbound.recv().await {
                if dc.send(Bytes::from(packet).into()).await.is_err() {
                    break;
                }
            }
        };
        let handle = async {
            let connection = timeout(SETUP, async { endpoint.accept().await?.await.ok() })
                .await
                .ok()
                .flatten();
            match connection {
                Some(conn) if conn.remote_id() == remote => {
                    let Some(tx) = self.stats.as_ref().filter(|tx| !tx.is_closed()) else {
                        return self.blobs.accept(conn).await;
                    };
                    let monitor = stats::Monitor::new(
                        &conn,
                        tx,
                        probe,
                        started.elapsed(),
                        &outbound_drops,
                        &inbound_drops,
                    );
                    tokio::select! {
                        result = self.blobs.accept(conn.clone()) => result,
                        never = monitor.watch(dc.as_ref()) => never,
                    }
                }
                _ => Err(invalid(()).into()),
            }
        };
        let result = tokio::select! {
            _ = receive => Ok(()),
            _ = transmit => Ok(()),
            result = handle => result,
        };
        endpoint.close().await;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::Sharing;
    use iroh_blobs::{get::request::get_blob, store::mem::MemStore};
    use std::collections::BTreeMap;
    use tokio::time::{sleep, sleep_until};
    use tornad_core::ContentId;

    #[test]
    fn only_direct_offers_can_opt_in() {
        let media = "m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n";
        let relay = "a=candidate:1 1 udp 12 8.8.8.8 4400 typ relay raddr 0.0.0.0 rport 0\r\n";
        for (attr, expected) in [
            (PROBE, true),
            ("", false),
            ("a=x-tornad-probe:1400\r\n", false),
        ] {
            let raw = format!("{media}{attr}");
            assert_eq!(requests_probe(&raw, &description(&raw).unwrap()), expected);
        }
        let raw = format!("{media}{relay}{PROBE}");
        assert!(!requests_probe(&raw, &description(&raw).unwrap()));
    }

    #[test]
    fn probe_reply_respects_the_signaling_limit() {
        let mut text = "x".repeat(MAX_SDP - PROBE.len());
        append_probe(&mut text).unwrap();
        assert_eq!(text.len(), MAX_SDP);
        assert!(append_probe(&mut text).is_err());
        assert_eq!(text.len(), MAX_SDP);
    }

    #[tokio::test]
    async fn aligned_channel_recovers_loss_with_fewer_acknowledgements() {
        check_channel(true).await;
    }

    #[tokio::test]
    async fn legacy_channel_enforces_sharing() {
        check_channel(false).await;
    }

    /// A controller that halves its window for each loss takes more than 20 s here.
    #[tokio::test]
    async fn losses_do_not_slow_a_page_to_a_crawl() {
        download(100, Duration::ZERO).await;
    }

    /// Every wake-up comes late. A pace that never catches up does not finish in time.
    #[tokio::test]
    async fn a_busy_computer_does_not_slow_a_page_to_a_crawl() {
        download(u32::MAX, Duration::from_millis(20)).await;
    }

    /// 4 MiB over a line with a round trip of 60 ms, that loses one packet in `loss`. Every 5 ms,
    /// the computer is `busy` with something else.
    async fn download(loss: u32, busy: Duration) {
        const ONE_WAY: Duration = Duration::from_millis(30);
        const PACKET: Duration = Duration::from_micros(100);
        let store = MemStore::new();
        let data = vec![47; 4 * 1024 * 1024];
        let file = store.blobs().add_slice(&data).await.unwrap();
        let blobs = BlobsProtocol::new(&store, None);
        let mut provider = tornad_rtc::bind_probed(SecretKey::generate(), iroh_blobs::ALPN)
            .await
            .unwrap();
        let mut client = tornad_rtc::bind(SecretKey::generate(), None).await.unwrap();
        let addr = tornad_rtc::provider(provider.endpoint.id());
        let line = async {
            let (mut sent, mut free) = (0, Instant::now());
            let mut flying = BTreeMap::new();
            loop {
                let due = flying.first_key_value().map(|((due, _), _)| *due);
                tokio::select! {
                    Some(packet) = provider.outbound.recv() => {
                        sent += 1;
                        free = free.max(Instant::now()) + PACKET;
                        if sent % loss != 0 {
                            flying.insert((free + ONE_WAY, sent), (&client.inbound, packet));
                        }
                    }
                    Some(packet) = client.outbound.recv() => {
                        sent += 1;
                        let due = Instant::now() + ONE_WAY;
                        flying.insert((due, sent), (&provider.inbound, packet));
                    }
                    () = sleep_until(due.unwrap_or_else(Instant::now).into()), if due.is_some() => {
                        let (_, (end, packet)) = flying.pop_first().unwrap();
                        end.send(packet).await.unwrap();
                    }
                }
            }
        };
        let work = async {
            loop {
                sleep(Duration::from_millis(5)).await;
                std::thread::sleep(busy);
            }
        };
        let serve = async {
            let conn = provider.endpoint.accept().await.unwrap().await.unwrap();
            blobs.accept(conn).await.unwrap();
        };
        let fetch = async {
            let endpoint = &client.endpoint;
            let conn = endpoint.connect(addr, iroh_blobs::ALPN).await.unwrap();
            assert_eq!(get_blob(conn, file.hash).bytes().await.unwrap(), data);
        };
        tokio::select! {
            _ = line => panic!("channel closed"),
            _ = work => {}
            _ = serve => panic!("provider stopped"),
            result = timeout(SETUP, fetch) => result.unwrap(),
        }
    }

    async fn check_channel(probed: bool) {
        let store = MemStore::new();
        let data = vec![47; 4 * 1024 * 1024];
        let public = store.blobs().add_slice(&data).await.unwrap();
        let private = store.blobs().add_slice(b"private").await.unwrap();
        let policy = Sharing::default();
        policy.activate([ContentId::of(&data)].into()).unwrap();
        let blobs = BlobsProtocol::new(&store, Some(policy.intercept(None)));
        let mut provider = if probed {
            tornad_rtc::bind_probed(SecretKey::generate(), iroh_blobs::ALPN)
                .await
                .unwrap()
        } else {
            tornad_rtc::bind(SecretKey::generate(), Some(iroh_blobs::ALPN))
                .await
                .unwrap()
        };
        let mut client = tornad_rtc::bind(SecretKey::generate(), None).await.unwrap();
        let addr = tornad_rtc::provider(provider.endpoint.id());
        let client_id = client.endpoint.id();
        let dropped = std::cell::Cell::new(false);
        let forward = async {
            let mut full_packets = 0;
            loop {
                tokio::select! {
                    Some(packet) = provider.outbound.recv() => {
                        if probed {
                            assert!(
                                packet.len() <= usize::from(PROBE_SIZE),
                                "oversized datagram: {}",
                                packet.len()
                            );
                            // Drop full-sized datagrams during the transfer, after setup.
                            if packet.len() == usize::from(PROBE_SIZE) {
                                full_packets += 1;
                                if full_packets % 331 == 0 {
                                    dropped.set(true);
                                    continue;
                                }
                            }
                        }
                        client.inbound.send(packet).await.unwrap();
                    },
                    Some(packet) = client.outbound.recv() => provider.inbound.send(packet).await.unwrap(),
                }
            }
        };
        let (tx, mut rx) = mpsc::channel(2);
        let inbound_drops = AtomicUsize::new(0);
        let serve = async {
            let conn = provider.endpoint.accept().await.unwrap().await.unwrap();
            assert_eq!(conn.remote_id(), client_id);
            let _monitor = stats::Monitor::new(
                &conn,
                &tx,
                probed,
                Duration::from_millis(32),
                &provider.outbound_drops,
                &inbound_drops,
            );
            blobs.accept(conn.clone()).await.unwrap();
        };
        let fetch = async {
            let conn = client
                .endpoint
                .connect(addr, iroh_blobs::ALPN)
                .await
                .unwrap();
            assert_eq!(
                get_blob(conn.clone(), public.hash).bytes().await.unwrap(),
                data
            );
            let stats = conn.stats();
            assert_eq!(stats.frame_rx.ack_frequency > 0, probed);
            if probed {
                assert!(dropped.get());
                // Check the actual return traffic, including recovery packets.
                assert!(stats.udp_tx.datagrams * 3 < stats.udp_rx.datagrams);
            }
            assert!(get_blob(conn, private.hash).bytes().await.is_err());
        };
        tokio::select! {
            _ = forward => panic!("channel closed"),
            _ = serve => panic!("provider stopped"),
            result = timeout(SETUP,fetch) => result.unwrap(),
        }
        let start = rx.try_recv().unwrap();
        assert_eq!(start.setup_ms, 32);
        assert!(!start.closed);
        let end = rx.try_recv().unwrap();
        assert_eq!(end.probed, probed);
        assert_eq!(end.session, start.session);
        assert!(end.closed);
        assert!(end.quic_bytes >= data.len() as u64);
        assert!(end.sent > start.sent && end.acks > 0);
        if probed {
            assert!(end.lost > 0);
        }
    }
}
