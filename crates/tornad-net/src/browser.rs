//! Browser negotiation uses one short iroh stream. The data endpoint has
//! exactly one transport and shares the normal provider's authorization hook.
use bytes::BytesMut;
use iroh::{
    SecretKey,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use iroh_blobs::BlobsProtocol;
use rtc_ice::mdns::MulticastDnsMode;
use std::{io, sync::Arc, time::Duration};
use tokio::{
    sync::{Notify, Semaphore, mpsc},
    time::timeout,
};
use tornad_rtc::{Link, MAX_PACKET, MAX_SDP, description};
use webrtc::{
    data_channel::{DataChannel, DataChannelEvent},
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfigurationBuilder,
        RTCIceGatheringState, RTCIceServer, RTCSessionDescription, SettingEngineBuilder,
    },
};

const SETUP: Duration = Duration::from_secs(12);

pub(crate) struct Browser {
    key: SecretKey,
    blobs: BlobsProtocol,
    stun: Option<String>,
    slots: Semaphore,
}

impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Browser").finish_non_exhaustive()
    }
}

impl Browser {
    pub(crate) fn new(key: SecretKey, blobs: BlobsProtocol, stun: Option<String>) -> Self {
        Self {
            key,
            blobs,
            stun,
            slots: Semaphore::new(8),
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
        let remote = control.remote_id();
        let (mut send, offer) = timeout(SETUP, async {
            let (send, mut recv) = control.accept_bi().await.map_err(invalid)?;
            let raw = recv.read_to_end(MAX_SDP).await.map_err(invalid)?;
            let text = description(std::str::from_utf8(&raw).map_err(invalid)?)
                .ok_or_else(|| invalid(()))?;
            let offer = RTCSessionDescription::offer(text).map_err(invalid)?;
            io::Result::Ok((send, offer))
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
        let mut settings = SettingEngineBuilder::new();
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
            .with_data_channel_send_buffer_limit(512 * 1024)
            .build()
            .await
            .map_err(invalid)?;

        let setup = timeout(SETUP, async {
            pc.set_remote_description(offer).await.map_err(invalid)?;
            let answer = pc.create_answer(None).await.map_err(invalid)?;
            pc.set_local_description(answer).await.map_err(invalid)?;
            let _ = timeout(Duration::from_secs(3), events.gathered.notified()).await;
            let answer = pc.local_description().await.ok_or_else(|| invalid(()))?;
            let text = tornad_rtc::answer(&answer.sdp, remote).ok_or_else(|| invalid(()))?;
            send.write_all(text.as_bytes()).await.map_err(invalid)?;
            send.finish().map_err(invalid)?;
            let dc = incoming.recv().await.ok_or_else(|| invalid(()))?;
            let link = tornad_rtc::bind(self.key.clone(), Some(iroh_blobs::ALPN)).await?;
            io::Result::Ok((dc, link))
        })
        .await;
        drop(control);
        let result = match setup {
            Ok(Ok((dc, link))) => self.serve(dc, link, remote).await,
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
    ) -> Result<(), AcceptError> {
        let Link {
            endpoint,
            inbound,
            mut outbound,
        } = link;
        let receive = async {
            while let Some(event) = dc.poll().await {
                match event {
                    DataChannelEvent::OnMessage(msg)
                        if !msg.data.is_empty() && msg.data.len() <= MAX_PACKET =>
                    {
                        let _ = inbound.try_send(msg.data.to_vec());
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
                if dc.send(BytesMut::from(packet.as_slice())).await.is_err() {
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
                Some(conn) if conn.remote_id() == remote => self.blobs.accept(conn).await,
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
    use tornad_core::ContentId;

    #[tokio::test]
    async fn channel_authenticates_the_peer_and_enforces_sharing() {
        let store = MemStore::new();
        let data = vec![47; 256 * 1024];
        let public = store.blobs().add_slice(&data).await.unwrap();
        let private = store.blobs().add_slice(b"private").await.unwrap();
        let policy = Sharing::default();
        policy.activate([ContentId::of(&data)].into()).unwrap();
        let blobs = BlobsProtocol::new(&store, Some(policy.intercept()));
        let mut provider = tornad_rtc::bind(SecretKey::generate(), Some(iroh_blobs::ALPN))
            .await
            .unwrap();
        let mut client = tornad_rtc::bind(SecretKey::generate(), None).await.unwrap();
        let addr = tornad_rtc::provider(provider.endpoint.id());
        let client_id = client.endpoint.id();
        let forward = async {
            loop {
                tokio::select! {
                    Some(packet) = provider.outbound.recv() => client.inbound.send(packet).await.unwrap(),
                    Some(packet) = client.outbound.recv() => provider.inbound.send(packet).await.unwrap(),
                }
            }
        };
        let serve = async {
            let conn = provider.endpoint.accept().await.unwrap().await.unwrap();
            assert_eq!(conn.remote_id(), client_id);
            blobs.accept(conn).await.unwrap();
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
            assert!(get_blob(conn, private.hash).bytes().await.is_err());
        };
        tokio::select! {
            _ = forward => panic!("channel closed"),
            _ = serve => panic!("provider stopped"),
            result = timeout(SETUP,fetch) => result.unwrap(),
        }
    }
}
