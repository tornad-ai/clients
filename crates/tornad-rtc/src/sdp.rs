use std::net::Ipv4Addr;

/// Keep a single data-channel description. Never resolve a peer-supplied host
/// name or send ICE probes to local services. Drop related (often LAN) addresses.
pub fn description(sdp: &str) -> Option<String> {
    if sdp.len() > super::MAX_SDP || !sdp.is_ascii() {
        return None;
    }
    let mut media = false;
    let mut candidates = 0;
    let mut result = String::new();
    for line in sdp.lines() {
        if line.bytes().any(|b| b.is_ascii_control()) || line.trim() != line {
            return None;
        }
        let line = if line.starts_with("m=") {
            let fields: Vec<_> = line.split(' ').collect();
            if media
                || !matches!(
                    fields.as_slice(),
                    ["m=application", _, "UDP/DTLS/SCTP", "webrtc-datachannel"]
                )
            {
                return None;
            }
            media = true;
            "m=application 9 UDP/DTLS/SCTP webrtc-datachannel"
        } else if line.starts_with("c=") {
            "c=IN IP4 0.0.0.0"
        } else if line.starts_with("a=candidate:") {
            if !media || candidates >= 8 {
                continue;
            }
            let Some(candidate) = public_candidate(line) else {
                continue;
            };
            candidates += 1;
            candidate
        } else if line.starts_with("a=") {
            let name = line.split(':').next()?;
            if !matches!(
                name,
                "a=group"
                    | "a=mid"
                    | "a=msid-semantic"
                    | "a=ice-ufrag"
                    | "a=ice-pwd"
                    | "a=fingerprint"
                    | "a=setup"
                    | "a=sctp-port"
                    | "a=max-message-size"
                    | "a=end-of-candidates"
                    | "a=sendrecv"
                    | "a=extmap-allow-mixed"
            ) {
                continue;
            }
            line
        } else {
            line
        };
        result.push_str(line);
        result.push_str("\r\n");
    }
    (media && result.len() <= super::MAX_SDP).then_some(result)
}

fn public_candidate(line: &str) -> Option<&str> {
    let mut fields = line.split(' ');
    let foundation = fields.next()?.strip_prefix("a=candidate:")?;
    if foundation.is_empty() || fields.next()? != "1" || !fields.next()?.eq_ignore_ascii_case("udp")
    {
        return None;
    }
    fields.next()?.parse::<u32>().ok()?;
    let ip: Ipv4Addr = fields.next()?.parse().ok()?;
    let port: u16 = fields.next()?.parse().ok()?;
    let [a, b, c, _] = ip.octets();
    if port < 1024
        || ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || matches!(
            (a, b, c),
            (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
        )
        || fields.next()? != "typ"
        || !matches!(fields.next()?, "host" | "srflx" | "relay")
    {
        return None;
    }
    Some(
        line.splitn(9, ' ')
            .nth(8)
            .map_or(line, |rest| &line[..line.len() - rest.len() - 1]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const DATA: &str = "m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n";

    #[test]
    fn only_public_udp_candidates_without_related_addresses() {
        let candidate = "a=candidate:1 1 UDP 42 8.8.8.8 13000 typ srflx";
        let input = format!("{DATA}{candidate} raddr hidden.local rport 50000\r\n");
        assert_eq!(description(&input), Some(format!("{DATA}{candidate}\r\n")));
        for host in [
            "localhost",
            "hidden.local",
            "127.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.1.1.1",
            "::1",
        ] {
            assert_eq!(
                description(&input.replace("8.8.8.8", host)).as_deref(),
                Some(DATA)
            );
        }
        for blocked in [
            input.replace("13000", "443"),
            input.replace("UDP 42", "TCP 42"),
        ] {
            assert_eq!(description(&blocked).as_deref(), Some(DATA));
        }
    }

    #[test]
    fn reject_other_media_control_characters_and_oversized_offers() {
        for invalid in [
            DATA.repeat(2),
            DATA.replace("application", "video"),
            format!("{DATA}a=x\ra=candidate:1"),
            "x".repeat(super::super::MAX_SDP + 1),
        ] {
            assert!(description(&invalid).is_none());
        }
    }
}
