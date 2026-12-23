//! Seeder reports. While it shares, a node tells each indexer that serves a catalog over
//! HTTPS which of that catalog's versions it serves, and answers the indexer's challenges
//! with proofs that it holds the files. Indexers count seeders from these reports.
use crate::{ContentId, Error, Pointer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use tornad_net::Node;

/// Most proofs sent in one report; each is about 17 KiB of hex.
const PROOFS: usize = 8;

/// A block of a file the indexer wants proved in the next report.
#[derive(Clone, Debug, Deserialize)]
pub struct Challenge {
    /// Indexer reference, echoed with the proof.
    pub id: String,
    /// Version the file belongs to.
    pub version: ContentId,
    /// File hash.
    pub hash: ContentId,
    /// File size in bytes.
    pub size: u64,
    /// Block to prove, in units of 16 KiB.
    pub block: u64,
}

#[derive(Serialize)]
struct Proof {
    challenge: String,
    bytes: String,
}
#[derive(Serialize)]
struct Payload<'a> {
    v: u32,
    node: String,
    versions: &'a [ContentId],
    ts: u64,
    discoverable: bool,
    proofs: Vec<Proof>,
}
#[derive(Serialize)]
struct Envelope {
    payload: String,
    signature: String,
}
#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    challenges: Vec<Challenge>,
}

/// One indexer and the versions of its catalog this node serves.
pub(crate) struct Target {
    url: String,
    versions: Vec<ContentId>,
    pending: Vec<Challenge>,
}

/// The report endpoint of an indexer: `/v1/seeders` at the origin of its first mirror.
pub fn report_url(pointer: &Pointer) -> Option<String> {
    let mirror = url::Url::parse(pointer.mirrors.first()?).ok()?;
    Some(format!(
        "{}/v1/seeders",
        mirror.origin().ascii_serialization()
    ))
}

impl crate::Client {
    /// Count endpoints of the enabled sources whose indexer serves its catalog over HTTPS.
    pub fn seeder_urls(&self) -> Result<Vec<String>, Error> {
        let mut urls = Vec::new();
        for source in self.sources().into_iter().filter(|s| s.enabled) {
            if let Some(url) = self.saved_pointer(&source)?.as_ref().and_then(report_url) {
                urls.push(url);
            }
        }
        urls.sort();
        urls.dedup();
        Ok(urls)
    }
}

#[derive(Deserialize)]
struct Counts {
    counts: std::collections::BTreeMap<ContentId, u32>,
}

/// Live seeders per version from each indexer at `urls`. An indexer that cannot be reached
/// adds nothing; counts from several indexers add up.
pub async fn seeder_counts(urls: &[String]) -> std::collections::BTreeMap<ContentId, u32> {
    let mut total = std::collections::BTreeMap::new();
    let Ok(http) = crate::publish::http() else {
        return total;
    };
    for url in urls {
        let Ok(response) = http.get(url).send().await else {
            continue;
        };
        if let Ok(Counts { counts }) = response.json::<Counts>().await {
            for (version, n) in counts {
                *total.entry(version).or_insert(0) += n;
            }
        }
    }
    total
}

impl Target {
    /// A target when the pointer names a mirror and this node serves some of its versions.
    pub(crate) fn new(
        pointer: &Pointer,
        catalog: &BTreeSet<ContentId>,
        served: &BTreeSet<ContentId>,
    ) -> Option<Self> {
        let versions: Vec<_> = served.intersection(catalog).copied().collect();
        if versions.is_empty() {
            return None;
        }
        Some(Self {
            url: report_url(pointer)?,
            versions,
            pending: Vec::new(),
        })
    }
    /// Send one report with proofs for the last challenges, and keep the new ones.
    pub(crate) async fn report(
        &mut self,
        node: &Node,
        http: &reqwest::Client,
        ts: u64,
        discoverable: bool,
    ) -> Result<(), Error> {
        let mut proofs = Vec::new();
        for challenge in self.pending.drain(..).take(PROOFS) {
            if !self.versions.contains(&challenge.version) {
                continue;
            }
            // A file missing from the store is simply not proved.
            if let Ok(bytes) = node.prove(challenge.hash, challenge.block).await {
                proofs.push(Proof {
                    challenge: challenge.id,
                    bytes: hex(&bytes),
                });
            }
        }
        let payload = serde_json::to_string(&Payload {
            v: 1,
            node: node.id(),
            versions: &self.versions,
            ts,
            discoverable,
            proofs,
        })?;
        let envelope = Envelope {
            signature: hex(&node.sign(payload.as_bytes())),
            payload,
        };
        let response = http
            .post(&self.url)
            .json(&envelope)
            .send()
            .await
            .map_err(|e| Error::Invalid(format!("cannot report to {}: {e}", self.url)))?;
        if !response.status().is_success() {
            return Err(Error::Invalid(format!(
                "{} refused the seeder report: {}",
                self.url,
                response.status()
            )));
        }
        let answer: Answer = response
            .json()
            .await
            .map_err(|e| Error::Invalid(format!("{} answered badly: {e}", self.url)))?;
        self.pending = answer.challenges;
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Optional hints for a version already resolved in a trusted, mirrored catalog.
/// Never disclose a bare hash to unrelated sources. A mirror outage cannot block P2P.
pub(crate) async fn hints(origin: &str, id: ContentId) -> Option<Vec<String>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut res = client
        .get(format!("{origin}/{id}/providers"))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if body.len() + chunk.len() > 4096 {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    parse_hints(&body)
}
fn parse_hints(body: &[u8]) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct Response {
        providers: Vec<String>,
    }
    let response: Response = serde_json::from_slice(body).ok()?;
    let mut peers = Vec::new();
    for peer in response.providers {
        if peer.len() == 64
            && peer.bytes().all(|b| b.is_ascii_hexdigit())
            && tornad_net::valid_endpoint(&peer)
            && !peers.contains(&peer)
        {
            peers.push(peer);
            if peers.len() == 8 {
                break;
            }
        }
    }
    Some(peers)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Read one HTTP request, return its JSON body, and answer with `reply`.
    pub(crate) async fn exchange(
        listener: &tokio::net::TcpListener,
        reply: &str,
    ) -> serde_json::Value {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = Vec::new();
        let body = loop {
            let mut chunk = [0; 65536];
            let n = stream.read(&mut chunk).await.unwrap();
            buffer.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buffer).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let length: usize = text[..end]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .map(|v| v.trim().parse().unwrap())
                    })
                    .unwrap();
                if buffer.len() >= end + 4 + length {
                    break buffer[end + 4..end + 4 + length].to_vec();
                }
            }
        };
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }
    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }
    /// The payload, after checking the envelope signature against the node id.
    fn signed_payload(envelope: &serde_json::Value) -> serde_json::Value {
        use ed25519_dalek::{Signature, Verifier, VerifyingKey};
        let payload = envelope["payload"].as_str().unwrap();
        let parsed: serde_json::Value = serde_json::from_str(payload).unwrap();
        let key: [u8; 32] = unhex(parsed["node"].as_str().unwrap()).try_into().unwrap();
        let signature: [u8; 64] = unhex(envelope["signature"].as_str().unwrap())
            .try_into()
            .unwrap();
        VerifyingKey::from_bytes(&key)
            .unwrap()
            .verify(payload.as_bytes(), &Signature::from_bytes(&signature))
            .unwrap();
        parsed
    }

    #[tokio::test]
    async fn a_report_is_signed_and_the_next_one_proves_the_challenged_block() {
        let home = tempfile::tempdir().unwrap();
        let node = Node::open(home.path(), true).await.unwrap();
        let weights: Vec<u8> = (0..70_000u32).map(|n| (n % 241) as u8).collect();
        let hash = node.import_bytes(&weights).await.unwrap();
        let version = ContentId::of(b"version");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut target = Target {
            url: format!("http://{}/v1/seeders", listener.local_addr().unwrap()),
            versions: vec![version],
            pending: Vec::new(),
        };
        let http = crate::publish::http().unwrap();
        let challenge = format!(
            r#"{{"challenges":[{{"id":"c1","version":"{version}","hash":"{hash}","size":{},"block":3}}]}}"#,
            weights.len()
        );
        let (sent, first) = tokio::join!(
            target.report(&node, &http, 1, false),
            exchange(&listener, &challenge)
        );
        sent.unwrap();
        let first = signed_payload(&first);
        assert_eq!(first["discoverable"], false);
        assert_eq!(first["versions"][0], version.to_string());
        assert_eq!(first["proofs"].as_array().unwrap().len(), 0);
        let (sent, second) = tokio::join!(
            target.report(&node, &http, 2, true),
            exchange(&listener, "{}")
        );
        sent.unwrap();
        let second = signed_payload(&second);
        assert_eq!(second["discoverable"], true);
        assert_eq!(second["ts"], 2);
        let proof = &second["proofs"][0];
        assert_eq!(proof["challenge"], "c1");
        let bytes = unhex(proof["bytes"].as_str().unwrap());
        assert!(tornad_net::verify_proof(
            hash,
            weights.len() as u64,
            3,
            &bytes
        ));
        assert!(target.pending.is_empty());
        node.shutdown().await.unwrap();
    }
    #[test]
    fn hints_only_accept_distinct_endpoint_keys() {
        let key = crate::OFFICIAL_SOURCE_KEY;
        let body =
            serde_json::to_vec(&serde_json::json!({"providers":["bad",key,"127.0.0.1:8080",key]}))
                .unwrap();
        assert_eq!(parse_hints(&body).unwrap(), vec![key]);
        assert!(parse_hints(b"broken").is_none());
    }
    fn pointer(mirrors: &[&str]) -> Pointer {
        Pointer {
            v: 1,
            seq: 1,
            catalog: ContentId::of(b"catalog"),
            stats: None,
            providers: Vec::new(),
            mirrors: mirrors.iter().map(|m| m.to_string()).collect(),
        }
    }
    #[test]
    fn reports_go_to_the_mirror_origin_and_cover_served_catalog_versions_only() {
        let p = pointer(&["https://beta.tornad.ai/v1/catalogs/"]);
        assert_eq!(
            report_url(&p).as_deref(),
            Some("https://beta.tornad.ai/v1/seeders")
        );
        assert_eq!(report_url(&pointer(&[])), None);
        let (a, b, c) = (
            ContentId::of(b"a"),
            ContentId::of(b"b"),
            ContentId::of(b"c"),
        );
        let catalog = BTreeSet::from([a, b]);
        let target = Target::new(&p, &catalog, &BTreeSet::from([b, c])).unwrap();
        assert_eq!(target.versions, vec![b], "c is not in this catalog");
        assert!(Target::new(&p, &catalog, &BTreeSet::from([c])).is_none());
    }
}
