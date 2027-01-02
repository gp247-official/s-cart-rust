//! Feature-Test: the owner's guide explains the headers, the emergency switch and the probe in three languages, the
//! deployment examples leave the application's headers to the application, and the admin bundle ships without source
//! maps.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-user-docs
// @aidlc-story US-security-headers-respect-server
// @aidlc-story US-security-headers-no-source-maps
// @aidlc-adr ADR-security-headers-doctor-checks-and-probe

const GUIDE_EN: &str = include_str!("../../../docs/security/headers.md");
const GUIDE_VI: &str = include_str!("../../../docs/security/headers_vi.md");
const GUIDE_JA: &str = include_str!("../../../docs/security/headers_ja.md");
const NGINX: &str = include_str!("../../../deploy/systemd/nginx.conf.example");
const CADDY: &str = include_str!("../../../deploy/docker/Caddyfile");
const VITE: &str = include_str!("../../../vite.config.ts");
const ENV_EXAMPLE: &str = include_str!("../../../.env.example");
const SECURITY_HEADERS: [&str; 5] = [
    "X-Frame-Options",
    "X-Content-Type-Options",
    "Referrer-Policy",
    "Permissions-Policy",
    "Strict-Transport-Security",
];

#[test]
fn every_guide_explains_every_header_the_emergency_switch_and_the_probe() {
    for guide in [GUIDE_EN, GUIDE_VI, GUIDE_JA] {
        for needed in SECURITY_HEADERS.iter().copied().chain([
            "GP247_SECURITY_HEADERS=0",
            "gp247:doctor --probe-headers",
            "GP247_TRUSTED_PROXIES",
        ]) {
            assert!(guide.contains(needed), "a guide does not mention {needed}");
        }
        assert!(guide.contains("<a name=\"embedding\"></a>"));
    }
    assert!(GUIDE_EN.contains("Security headers") && GUIDE_VI.contains("Header bảo mật"));
    assert!(GUIDE_JA.contains("セキュリティヘッダー"));
}

/// The link target of a heading, as GitHub and the website make it.
fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// Links go to a heading: the website drops other anchors, so they would open the page at the top.
#[test]
fn the_guides_link_to_a_heading_of_the_security_headers_guide() {
    for (guide, target, headers) in [
        (include_str!("../../../docs/install/docker.md"), "headers.md", GUIDE_EN),
        (include_str!("../../../docs/install/systemd.md"), "headers.md", GUIDE_EN),
        (include_str!("../../../docs/releases/beta.md"), "headers.md", GUIDE_EN),
        (
            include_str!("../../../docs/install/docker_vi.md"),
            "headers_vi.md",
            GUIDE_VI,
        ),
        (
            include_str!("../../../docs/install/systemd_vi.md"),
            "headers_vi.md",
            GUIDE_VI,
        ),
        (
            include_str!("../../../docs/releases/beta_vi.md"),
            "headers_vi.md",
            GUIDE_VI,
        ),
        (
            include_str!("../../../docs/install/systemd_ja.md"),
            "headers_ja.md",
            GUIDE_JA,
        ),
        (
            include_str!("../../../docs/releases/beta_ja.md"),
            "headers_ja.md",
            GUIDE_JA,
        ),
    ] {
        let link = format!("../security/{target}#");
        let after = guide.split(&link).nth(1).expect("a link to a section of the guide");
        let fragment = after.split(')').next().unwrap_or_default();
        assert!(
            headers
                .lines()
                .filter_map(|line| line.strip_prefix("## "))
                .any(|heading| anchor(heading) == fragment),
            "{target} has no heading for #{fragment}"
        );
    }
    assert!(ENV_EXAMPLE.contains("GP247_SECURITY_HEADERS"));
}

#[test]
fn the_proxy_examples_leave_the_security_headers_to_the_application() {
    let nosniff = NGINX
        .lines()
        .filter(|line| line.contains("X-Content-Type-Options"))
        .count();
    assert_eq!(nosniff, 1, "nginx adds nosniff once, for the files it serves itself");
    let build = NGINX.split("location /build/").nth(1).unwrap_or_default();
    let build = build.split('}').next().unwrap_or_default();
    assert!(build.contains("X-Content-Type-Options \"nosniff\" always"));
    for header in SECURITY_HEADERS.iter().filter(|h| **h != "X-Content-Type-Options") {
        assert!(!NGINX.contains(header), "nginx must not add {header}");
    }
    for header in SECURITY_HEADERS {
        assert!(!CADDY.contains(header), "Caddy must not add {header}");
    }
}

#[test]
fn the_admin_bundle_is_built_without_source_maps() {
    assert!(VITE.contains("sourcemap: false"));
    assert!(!VITE.contains("sourcemap: true") && !VITE.contains("sourcemap: 'inline'"));
}
