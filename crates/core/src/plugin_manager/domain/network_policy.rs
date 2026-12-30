//! Which network addresses the core may call for an external service plugin (P2): everything private, local,
//! reserved or translated to such an address is blocked unless the administrator allowed a private network for
//! that service (SSRF — cloud metadata, the site's own database or cache). Pure.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-external-service-client

use std::net::IpAddr;

/// The rule of internal addresses, shared with the SMTP transport (ADR-compat-foundation-substore-smtp-network-guard).
pub use crate::kernel::network::{is_internal, is_metadata_or_link_local};

/// Addresses a call to a service may go to.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Public addresses only.
    Public,
    /// Private networks too: an administrator allowed it for this service.
    Private,
    /// Private networks only: an unencrypted call must not leave the building.
    PrivateOnly,
}

impl Reach {
    /// The reach of a call over `scheme` to a service that may be on a private network when `allow_private`.
    pub fn of(scheme: &str, allow_private: bool) -> Self {
        match (allow_private, scheme) {
            (false, _) => Self::Public,
            (true, "http") => Self::PrivateOnly,
            (true, _) => Self::Private,
        }
    }
}

/// Whether the core may connect to `ip` for a service. The addresses where clouds hand out the credentials of the machine
/// are refused whatever an administrator allowed: no service lives there.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn may_connect(ip: IpAddr, reach: Reach) -> bool {
    !is_metadata_or_link_local(ip)
        && match reach {
            Reach::Public => !is_internal(ip),
            Reach::Private => true,
            Reach::PrivateOnly => is_internal(ip),
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("test address")
    }

    #[test]
    fn a_service_allowed_on_a_private_network_may_reach_it() {
        assert!(!may_connect(ip("10.0.0.5"), Reach::Public));
        assert!(may_connect(ip("10.0.0.5"), Reach::Private));
        assert!(may_connect(ip("8.8.8.8"), Reach::Public) && may_connect(ip("8.8.8.8"), Reach::Private));
    }

    #[test]
    fn no_service_reaches_the_credentials_of_the_machine() {
        for address in [
            "169.254.169.254",
            "168.63.129.16",
            "100.100.100.200",
            "fd00:ec2::254",
            "fd20:ce::254",
            "fe80::1",
        ] {
            for reach in [Reach::Public, Reach::Private, Reach::PrivateOnly] {
                assert!(!may_connect(ip(address), reach), "{address} {reach:?}");
            }
        }
    }

    #[test]
    fn an_unencrypted_call_stays_on_the_private_network() {
        assert_eq!(Reach::of("https", true), Reach::Private);
        assert_eq!(Reach::of("http", false), Reach::Public);
        let plain = Reach::of("http", true);
        assert!(may_connect(ip("192.168.1.20"), plain) && may_connect(ip("127.0.0.1"), plain));
        assert!(!may_connect(ip("8.8.8.8"), plain));
    }
}
