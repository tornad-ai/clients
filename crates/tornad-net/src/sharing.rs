//! Incoming requests start closed. Each client operation installs its allowlist once,
//! after verification. Requests never read the installation registry or filesystem.
use crate::Error;
use iroh_blobs::{
    Hash,
    provider::events::{
        AbortReason, EventMask, EventSender, ObserveMode, ProviderMessage, RequestMode,
    },
};
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
};
use tornad_core::ContentId;

#[derive(Clone, Default)]
pub(super) struct Sharing(Arc<OnceLock<HashSet<ContentId>>>);

impl Sharing {
    pub fn activate(&self, hashes: HashSet<ContentId>) -> Result<(), Error> {
        self.0
            .set(hashes)
            .map_err(|_| Error::Invalid("sharing is already configured".into()))
    }

    pub fn permits(&self, id: ContentId) -> bool {
        self.0.get().is_some_and(|allowed| allowed.contains(&id))
    }

    fn check(&self, hash: Hash, single: bool) -> Result<(), AbortReason> {
        if single && self.permits(ContentId::from_bytes(*hash.as_bytes())) {
            Ok(())
        } else {
            Err(AbortReason::Permission)
        }
    }

    pub fn intercept(&self) -> EventSender {
        let mask = EventMask {
            get: RequestMode::Intercept,
            // Tornad fetches individual blobs. Never let a permitted root authorize
            // a sequence of child hashes, an unrelated batch or a remote write.
            get_many: RequestMode::Disabled,
            push: RequestMode::Disabled,
            observe: ObserveMode::Intercept,
            ..EventMask::DEFAULT
        };
        let (sender, mut events) = EventSender::channel(32, mask);
        let policy = self.clone();
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                match event {
                    ProviderMessage::GetRequestReceived(msg) => {
                        let result = policy.check(msg.request.hash, msg.request.ranges.is_blob());
                        let _ = msg.tx.send(result).await;
                    }
                    ProviderMessage::ObserveRequestReceived(msg) => {
                        let result = policy.check(msg.request.hash, true);
                        let _ = msg.tx.send(result).await;
                    }
                    _ => {}
                }
            }
        });
        sender
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_authorized_hash_can_pass_after_activation() {
        let policy = Sharing::default();
        let id = ContentId::of(b"public");
        let hash = Hash::from_bytes(id.bytes());
        assert!(policy.check(hash, true).is_err());
        policy.activate(HashSet::from([id])).unwrap();
        assert!(policy.check(hash, true).is_ok());
        assert!(policy.check(hash, false).is_err());
        assert!(policy.check(Hash::new(b"private"), true).is_err());
        assert!(policy.activate(HashSet::new()).is_err());
    }
}
