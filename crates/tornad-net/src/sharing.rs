//! Incoming requests start closed. Each client operation installs its allowlist once,
//! after verification. Requests never read the installation registry or filesystem.
use crate::Error;
use iroh_blobs::{
    Hash,
    provider::events::{
        AbortReason, EventMask, EventSender, ObserveMode, ProviderMessage, RequestMode,
        ThrottleMode,
    },
};
use std::{
    collections::HashSet,
    num::NonZeroU64,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::time::Instant;
use tornad_core::ContentId;

/// Unused time that later chunks may catch up on. It absorbs late timers without letting a
/// quiet minute turn into a burst.
const CATCH_UP: Duration = Duration::from_millis(100);

/// Spaces out the chunks of every upload, so that all peers together stay under one rate.
struct Pace {
    bytes_per_second: NonZeroU64,
    next: Instant,
}

impl Pace {
    fn new(bytes_per_second: NonZeroU64, now: Instant) -> Self {
        Self {
            bytes_per_second,
            next: now,
        }
    }

    /// When the request may go on after this chunk. The library asks once a chunk is written,
    /// so the first one of each request never waits, and pays for the next ones.
    fn slot(&mut self, now: Instant, bytes: u64) -> Instant {
        let slot = self.next.max(now.checked_sub(CATCH_UP).unwrap_or(now));
        self.next =
            slot + Duration::from_secs_f64(bytes as f64 / self.bytes_per_second.get() as f64);
        slot
    }
}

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

    /// Check every request, and pace the chunks sent when there is an upload limit.
    pub fn intercept(&self, upload_limit: Option<NonZeroU64>) -> EventSender {
        let mask = EventMask {
            get: RequestMode::Intercept,
            // Tornad fetches individual blobs. Never let a permitted root authorize
            // a sequence of child hashes, an unrelated batch or a remote write.
            get_many: RequestMode::Disabled,
            push: RequestMode::Disabled,
            observe: ObserveMode::Intercept,
            // One round trip to this task per 16 KiB, so only when it is needed.
            throttle: match upload_limit {
                Some(_) => ThrottleMode::Intercept,
                None => ThrottleMode::None,
            },
            ..EventMask::DEFAULT
        };
        let (sender, mut events) = EventSender::channel(32, mask);
        let policy = self.clone();
        // A request waits for each chunk's turn, so this holds one entry per active request.
        let (chunks, mut queue) = tokio::sync::mpsc::unbounded_channel();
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
                    ProviderMessage::Throttle(msg) => {
                        let _ = chunks.send(msg);
                    }
                    _ => {}
                }
            }
        });
        // Waiting has its own task: a paced upload must not delay permission checks.
        if let Some(limit) = upload_limit {
            tokio::spawn(async move {
                let mut pace = Pace::new(limit, Instant::now());
                while let Some(msg) = queue.recv().await {
                    tokio::time::sleep_until(pace.slot(Instant::now(), msg.size)).await;
                    let _ = msg.tx.send(Ok(())).await;
                }
            });
        }
        sender
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunks_are_spaced_by_the_rate_and_idle_time_is_not_saved_up() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pace = Pace::new(NonZeroU64::new(1_000_000).unwrap(), start);
        // 100 kB take 100 ms at 1 MB/s, whoever asks for them.
        assert_eq!(pace.slot(start, 100_000), start);
        assert_eq!(pace.slot(start, 100_000), at(100));
        assert_eq!(pace.slot(start, 100_000), at(200));
        // A chunk asked for 50 ms late keeps its place, so the average rate holds.
        assert_eq!(pace.slot(at(350), 100_000), at(300));
        // After a minute of silence only the catch-up window is left.
        let late = start + Duration::from_secs(60);
        assert_eq!(pace.slot(late, 100_000), late - CATCH_UP);
        assert_eq!(pace.slot(late, 100_000), late);
        assert_eq!(pace.slot(late, 100_000), late + CATCH_UP);
    }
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
