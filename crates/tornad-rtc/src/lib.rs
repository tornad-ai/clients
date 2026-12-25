//! One unreliable, unordered data channel carries QUIC datagrams for exactly one peer.
//! Keep control and content on separate endpoints so a failed ICE path cannot
//! silently migrate a multi-gigabyte download to an iroh relay.

#[cfg(not(target_arch = "wasm32"))]
mod rate;
mod sdp;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr,
    endpoint::{
        AckFrequencyConfig, QuicTransportConfig, presets,
        transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit},
    },
};
use iroh_base::CustomAddr;
pub use sdp::{answer, description, local_name};
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
};
use tokio::sync::mpsc;

/// One SDP offer followed by one answer on an authenticated iroh stream.
pub const SIGNAL_ALPN: &[u8] = b"/tornad/rtc/1";
/// Maximum size of either description, including all ICE candidates.
pub const MAX_SDP: usize = 16 * 1024;
/// Upper bound for an incoming datagram before enqueuing it.
pub const MAX_PACKET: usize = 16 * 1024;

/// Endpoint with no IP or relay routes and bounded datagram queues.
pub struct Link {
    /// Connect or accept using the existing application protocol.
    pub endpoint: Endpoint,
    /// Incoming messages from the data channel.
    pub inbound: mpsc::Sender<Vec<u8>>,
    /// Outgoing messages for the data channel.
    pub outbound: mpsc::Receiver<Vec<u8>>,
    /// Local datagrams discarded when the channel sender fell behind.
    pub outbound_drops: Arc<AtomicUsize>,
}

/// Address the provider by its authenticated endpoint key on this channel.
pub fn provider(id: EndpointId) -> EndpointAddr {
    EndpointAddr::from_parts(id, [TransportAddr::Custom(address(1))])
}

fn address(side: u8) -> CustomAddr {
    CustomAddr::from_parts(0x746e64, &[side])
}
type Payload = Vec<u8>;
#[derive(Clone, Debug)]
struct Pipe {
    side: u8,
    local: n0_watcher::Watchable<Vec<CustomAddr>>,
    outbound: mpsc::Sender<Payload>,
    outbound_drops: Arc<AtomicUsize>,
    inbound: Arc<Mutex<mpsc::Receiver<Payload>>>,
}
/// Bind with the same identity used to authenticate signaling. Only the
/// seeder accepts incoming connections.
pub async fn bind(key: SecretKey, accept: Option<&[u8]>) -> io::Result<Link> {
    bind_channel(key, accept, false).await
}

/// Largest QUIC datagram carried by a single DATA chunk on a probed path.
pub const PROBE_SIZE: u16 = 1200;

/// Bind a seeder for a peer that negotiated the full-size channel probe.
pub async fn bind_probed(key: SecretKey, alpn: &[u8]) -> io::Result<Link> {
    bind_channel(key, Some(alpn), true).await
}

async fn bind_channel(key: SecretKey, accept: Option<&[u8]>, probed: bool) -> io::Result<Link> {
    let side = u8::from(accept.is_some());
    let (tx, rx) = mpsc::channel(512);
    // Hold the bursts of a seeder until its channel task runs.
    // 1024 full packets cost at most 1.2 MiB per probed connection.
    let (out, wire) = mpsc::channel(if probed { 1024 } else { 512 });
    let outbound_drops = Arc::default();
    let p = Pipe {
        outbound_drops: Arc::clone(&outbound_drops),
        side,
        local: n0_watcher::Watchable::new(vec![address(side)]),
        outbound: out,
        inbound: Arc::new(Mutex::new(rx)),
    };
    let ep = Endpoint::builder(presets::Minimal).clear_relay_transports();
    #[cfg(target_arch = "wasm32")]
    let ep = ep.crypto_provider(Arc::new(browser::crypto()));
    #[cfg(not(target_arch = "wasm32"))]
    let ep = ep.clear_ip_transports();
    let mut transport = QuicTransportConfig::builder();
    // Only native programs seed: the page's Wasm goes without this controller.
    #[cfg(not(target_arch = "wasm32"))]
    if accept.is_some() {
        transport = transport.congestion_controller_factory(Arc::new(rate::ContentRate));
    }
    if probed {
        // The channel can deliver larger messages via fragmentation, so QUIC's
        // normal MTU discovery would immediately undo the alignment.
        // Each QUIC ACK crosses the data channel in the reverse direction.
        // Ask for one per eight packets, with a short deadline for small replies.
        let mut acks = AckFrequencyConfig::default();
        acks.ack_eliciting_threshold(7u32.into())
            .max_ack_delay(Some(std::time::Duration::from_millis(5)));
        transport = transport
            .initial_mtu(PROBE_SIZE)
            .mtu_discovery_config(None)
            .ack_frequency_config(Some(acks));
    }
    let endpoint = ep
        .transport_config(transport.build())
        .secret_key(key)
        .alpns(accept.into_iter().map(<[u8]>::to_vec).collect())
        .add_custom_transport(Arc::new(p))
        .bind()
        .await
        .map_err(io::Error::other)?;
    Ok(Link {
        endpoint,
        inbound: tx,
        outbound: wire,
        outbound_drops,
    })
}
impl CustomTransport for Pipe {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        Ok(Box::new(self.clone()))
    }
}
impl CustomEndpoint for Pipe {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.local.watch()
    }
    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(self.clone())
    }
    fn poll_recv(
        &mut self,
        cx: &mut Context<'_>,
        bufs: &mut [io::IoSliceMut<'_>],
        meta: &mut [noq_udp::RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut r = self.inbound.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
        for i in 0..bufs.len() {
            let frame = match r.poll_recv(cx) {
                Poll::Ready(Some(frame)) => frame,
                Poll::Pending if i == 0 => return Poll::Pending,
                Poll::Ready(None) if i == 0 => {
                    return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
                }
                _ => return Poll::Ready(Ok(i)),
            };
            let n = frame.len();
            if n > bufs[i].len() || n == 0 {
                return Poll::Ready(Err(io::ErrorKind::InvalidData.into()));
            }
            bufs[i][..n].copy_from_slice(&frame);
            meta[i].len = n;
            meta[i].stride = n;
            infos[i] = RecvInfo::new(address(1 - self.side), Some(address(self.side)));
        }
        Poll::Ready(Ok(bufs.len()))
    }
}
impl CustomSender for Pipe {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        *addr == address(1 - self.side)
    }
    fn poll_send(
        &self,
        _cx: &mut Context<'_>,
        dest: &CustomAddr,
        _src: Option<&CustomAddr>,
        tx: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        if !self.is_valid_send_addr(dest) {
            return Poll::Ready(Err(io::ErrorKind::AddrNotAvailable.into()));
        }
        for data in tx
            .contents
            .chunks(tx.segment_size.unwrap_or(tx.contents.len()).max(1))
        {
            // Reserve before allocating. A full bounded queue still models
            // packet loss; iroh does not retry pending custom sends.
            self.enqueue(data)?;
        }
        Poll::Ready(Ok(()))
    }
}
impl Pipe {
    fn enqueue(&self, data: &[u8]) -> io::Result<()> {
        match self.outbound.try_reserve() {
            Ok(slot) => slot.send(data.to_vec()),
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.outbound_drops.fetch_add(1, Ordering::Relaxed);
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
        }
        Ok(())
    }
}

#[test]
fn only_full_queues_count_as_local_packet_loss() {
    let (outbound, mut rx) = mpsc::channel(1);
    let pipe = Pipe {
        side: 1,
        local: n0_watcher::Watchable::new(vec![address(1)]),
        outbound,
        outbound_drops: Arc::default(),
        inbound: Arc::new(Mutex::new(mpsc::channel(1).1)),
    };
    assert!(pipe.enqueue(&[1]).is_ok());
    assert!(pipe.clone().enqueue(&[2]).is_ok());
    assert_eq!(rx.try_recv().ok(), Some(vec![1]));
    drop(rx);
    assert_eq!(
        pipe.enqueue(&[3]).err().map(|e| e.kind()),
        Some(io::ErrorKind::BrokenPipe)
    );
    assert_eq!(pipe.outbound_drops.load(Ordering::Relaxed), 1);
}

#[cfg(any(target_arch = "wasm32", test))]
mod browser {
    use rustls::{CipherSuite, crypto::CryptoProvider};

    #[allow(
        deprecated,
        reason = "Ring without the post-quantum group that iroh 1.7 prefers; peers agree on X25519"
    )]
    pub(super) fn crypto() -> CryptoProvider {
        // Wasm lacks native AES instructions. Keep every fallback, including
        // AES-128-GCM for QUIC Initial packets, in its original relative order.
        let mut provider = rustls::crypto::ring::default_provider();
        provider
            .cipher_suites
            .sort_by_key(|suite| suite.suite() != CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
        provider
    }

    #[test]
    fn prefer_chacha_without_changing_the_other_suites() {
        let suites: Vec<_> = crypto().cipher_suites.iter().map(|s| s.suite()).collect();
        let chacha = CipherSuite::TLS13_CHACHA20_POLY1305_SHA256;
        assert_eq!(suites.first(), Some(&chacha));
        let fallback: Vec<_> = rustls::crypto::ring::DEFAULT_CIPHER_SUITES
            .iter()
            .map(|s| s.suite())
            .filter(|&s| s != chacha)
            .collect();
        assert_eq!(suites[1..], fallback);
        assert!(fallback.contains(&CipherSuite::TLS13_AES_128_GCM_SHA256));
    }
}
