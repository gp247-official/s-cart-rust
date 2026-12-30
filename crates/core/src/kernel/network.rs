//! Which network addresses never reach a public service: private, local, link-local (cloud metadata included), shared,
//! reserved, multicast or broadcast addresses, and IPv4 addresses of those kinds carried inside IPv6. One rule for every
//! connection the core opens on behalf of someone who must not reach the site's own network (SSRF): external service
//! plugins (P2) and the SMTP server of a store other than the root one. Pure.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-substore-smtp-network-guard
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-compat-foundation-substore-smtp-network-guard
// @aidlc-adr ADR-plugin-manager-external-service-client

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether `ip` is a private, local, link-local, shared, reserved, multicast or broadcast address (or an IPv6 form
/// of one).
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
pub fn is_internal(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_internal_v4(v4),
        IpAddr::V6(v6) => is_internal_v6(v6),
    }
}

/// Whether `ip` is link-local or a cloud metadata endpoint (or an IPv6 form of one): addresses no relay lives at, which
/// hand out the machine's own credentials — refused even where private networks are allowed.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
pub fn is_metadata_or_link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_metadata_or_link_local_v4(v4),
        IpAddr::V6(v6) => match embedded_v4(v6) {
            Some(v4) => is_metadata_or_link_local_v4(v4),
            // fd00:ec2::254: the instance metadata service of AWS over IPv6.
            // fd20:ce::254: that of Google Cloud.
            None => {
                v6.is_unicast_link_local()
                    || v6 == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)
                    || v6 == Ipv6Addr::new(0xfd20, 0x00ce, 0, 0, 0, 0, 0, 0x0254)
            }
        },
    }
}

/// IPv4 link-local (cloud metadata included), the Azure platform endpoint and the metadata of Alibaba Cloud.
fn is_metadata_or_link_local_v4(ip: Ipv4Addr) -> bool {
    ip.is_link_local() || ip == AZURE_WIRESERVER || ip == ALIBABA_METADATA
}

/// Instance metadata of Alibaba Cloud, inside the shared 100.64.0.0/10 range.
const ALIBABA_METADATA: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 200);

/// Azure's platform endpoint (WireServer), reachable from every Azure VM.
const AZURE_WIRESERVER: Ipv4Addr = Ipv4Addr::new(168, 63, 129, 16);

/// IPv4 ranges that never reach a public service.
fn is_internal_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
        || a == 0
        // 100.64.0.0/10: carrier-grade NAT, shared address space.
        || (a == 100 && (64..=127).contains(&b))
        // 192.0.0.0/24 (protocol assignments) and 198.18.0.0/15 (benchmarking).
        || (a == 192 && b == 0 && ip.octets()[2] == 0)
        || (a == 198 && (b == 18 || b == 19))
        // 240.0.0.0/4: reserved.
        || a >= 240
        || ip == AZURE_WIRESERVER
}

/// IPv6 ranges that never reach a public service, including IPv4 addresses carried inside IPv6.
fn is_internal_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = embedded_v4(ip) {
        return is_internal_v4(v4);
    }
    let first = ip.segments()[0];
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        // fec0::/10: deprecated site-local.
        || (first & 0xffc0) == 0xfec0
        // 2001:db8::/32: documentation; 2001::/32: Teredo tunnels, which hide the IPv4 address they lead to.
        || (first == 0x2001 && matches!(ip.segments()[1], 0x0db8 | 0x0000))
        // 64:ff9b:1::/48: local-use NAT64, translated to addresses of the operator's choosing.
        || (first == 0x0064 && ip.segments()[1] == 0xff9b && ip.segments()[2] == 0x0001)
}

/// The IPv4 address an IPv6 address carries: mapped (`::ffff:a.b.c.d`), translated (SIIT, `::ffff:0:a.b.c.d`),
/// compatible (`::a.b.c.d`), NAT64 (`64:ff9b::a.b.c.d`) or 6to4 (`2002:aabb:ccdd::/48`).
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(v4);
    }
    let s = ip.segments();
    if s[0] == 0x2002 {
        return Some(v4_of(s[1], s[2]));
    }
    let tail = v4_of(s[6], s[7]);
    let nat64 = s[0] == 0x0064 && s[1] == 0xff9b && s[2..6].iter().all(|&x| x == 0);
    let translated = s[..4].iter().all(|&x| x == 0) && s[4] == 0xffff && s[5] == 0;
    let compatible = s[..6].iter().all(|&x| x == 0) && !ip.is_loopback() && !ip.is_unspecified();
    (nat64 || translated || compatible).then_some(tail)
}

/// The IPv4 address written in two IPv6 segments.
fn v4_of(high: u16, low: u16) -> Ipv4Addr {
    let [a, b] = high.to_be_bytes();
    let [c, d] = low.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("test address")
    }

    #[test]
    fn private_local_and_metadata_addresses_are_internal() {
        for text in [
            "127.0.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.255",
            "224.0.0.1",
            "255.255.255.255",
            "198.18.0.1",
            "240.0.0.1",
            "::",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            "::10.0.0.1",
            "2001:db8::1",
            "168.63.129.16",
            "::ffff:0:a9fe:a9fe",
            "::ffff:0:7f00:1",
            "2002:7f00:1::1",
            "2002:a9fe:a9fe::",
            "2002:0a00:0001::5",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "64:ff9b:1::a00:1",
        ] {
            assert!(is_internal(ip(text)), "{text} should be internal");
        }
    }

    #[test]
    fn link_local_and_metadata_addresses_are_told_apart_from_other_private_ones() {
        for text in [
            "169.254.169.254",
            "169.254.0.1",
            "168.63.129.16",
            "fe80::1",
            "fd00:ec2::254",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            "2002:a9fe:a9fe::",
        ] {
            assert!(
                is_metadata_or_link_local(ip(text)),
                "{text} should be link-local / metadata"
            );
        }
        for text in ["10.0.0.1", "127.0.0.1", "192.168.1.1", "fd00::1", "::1", "8.8.8.8"] {
            assert!(
                !is_metadata_or_link_local(ip(text)),
                "{text} is not link-local / metadata"
            );
        }
    }

    #[test]
    fn public_addresses_are_not_internal() {
        for text in [
            "8.8.8.8",
            "1.1.1.1",
            "100.63.255.255",
            "100.128.0.1",
            "172.32.0.1",
            "2606:4700:4700::1111",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2002:0808:0808::1",
            "::ffff:0:808:808",
            "168.63.129.17",
        ] {
            assert!(!is_internal(ip(text)), "{text} should be public");
        }
    }
}
