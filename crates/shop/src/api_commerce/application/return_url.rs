//! Where a payer may be sent after the gateway: only to addresses the owner of the site listed (`GP247_PAYMENT_RETURN_URLS`), so
//! nobody uses the shop to send people elsewhere.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-hosted-payment

/// Longest address.
const LONGEST: usize = 2048;
/// Schemes that run code or read files of the device when followed.
const FORBIDDEN: [&str; 5] = ["javascript", "data", "vbscript", "file", "blob"];

/// The parts of an address that are compared.
#[derive(Debug, PartialEq, Eq)]
struct Parts<'a> {
    scheme: String,
    /// Host and port; blank for an address of an application such as `app:/paid`.
    place: String,
    path: &'a str,
}

/// The parts of `address`; `None` for one no browser and no rule read alike.
fn parts(address: &str) -> Option<Parts<'_>> {
    // WHY refused outright: browsers repair spaces, control characters and backslashes each in their own way, which is how an
    // address that looks allowed leads elsewhere.
    if address.is_empty() || address.len() > LONGEST || !address.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return None;
    }
    let (scheme, rest) = address.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    let named = scheme.starts_with(|c: char| c.is_ascii_lowercase())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+-.".contains(&b));
    if !named || FORBIDDEN.contains(&scheme.as_str()) {
        return None;
    }
    let web = matches!(scheme.as_str(), "http" | "https");
    let (place, after) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len())),
        None => ("", rest),
    };
    // Only an address of an application may do without a host: `app:/paid`, `app:///paid`.
    if (web && place.is_empty()) || place.contains('@') {
        return None;
    }
    let path = after.split(['?', '#']).next().unwrap_or_default();
    let steps_back = |step: &str| matches!(step.to_ascii_lowercase().replace("%2e", ".").as_str(), "." | "..");
    if path.split('/').any(steps_back) {
        return None;
    }
    let place = place.to_ascii_lowercase();
    let usual = match scheme.as_str() {
        "https" => ":443",
        "http" => ":80",
        _ => "",
    };
    let place = place
        .strip_suffix(usual)
        .filter(|_| !usual.is_empty())
        .map(str::to_owned)
        .unwrap_or(place);
    Some(Parts { scheme, place, path })
}

/// Whether a payer may be sent to `address`: one of `listed` (separated by commas or spaces) has the same scheme, host and port, and
/// its path is the beginning of this one.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-hosted-payment
pub fn is_allowed(address: &str, listed: &str) -> bool {
    let Some(asked) = parts(address) else {
        return false;
    };
    listed
        .split([',', ' ', '\n', '\t'])
        .filter_map(|entry| parts(entry.trim()))
        .any(|entry| {
            let start = entry.path.trim_end_matches('/');
            if entry.place.is_empty() && start.is_empty() {
                // `app://` lists the whole application.
                return entry.scheme == asked.scheme;
            }
            entry.scheme == asked.scheme
                && entry.place == asked.place
                && asked
                    .path
                    .strip_prefix(start)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "https://app.example.com/paid, myshop://checkout";

    #[test]
    fn a_listed_address_and_what_is_below_it_are_allowed() {
        for address in [
            "https://app.example.com/paid",
            "https://APP.example.com:443/paid/42?order=1#top",
            "myshop://checkout/done?order=1",
            "myshop://checkout",
        ] {
            assert!(is_allowed(address, LISTED), "{address}");
        }
        for (address, listed) in [
            ("myshop:/paid/1", "myshop:/paid"),
            ("myshop:///paid", "myshop:///paid"),
            ("myshop://anything/at/all", "myshop://"),
        ] {
            assert!(is_allowed(address, listed), "{address}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for address in [
            "",
            "https://app.example.com/",
            "https://app.example.com/paidx",
            "https://app.example.com/paid/../other",
            "https://app.example.com/paid/%2E%2e/other",
            "http://app.example.com/paid",
            "https://app.example.com:8443/paid",
            "https://app.example.com.evil.test/paid",
            "https://app.example.com@evil.test/paid",
            "https://evil.test\\@app.example.com/paid",
            "https://app.example.com /paid",
            "//app.example.com/paid",
            "javascript://app.example.com/paid",
            "otherapp://checkout",
            "myshop:/checkout",
            "https:/app.example.com/paid",
            "https:///app.example.com/paid",
        ] {
            assert!(!is_allowed(address, LISTED), "{address}");
        }
        assert!(!is_allowed("https://app.example.com/paid", ""));
        assert!(!is_allowed("https://app.example.com/paid", "https://"));
        assert!(
            !is_allowed("javascript://x/y", "javascript://x/y"),
            "not even when listed"
        );
    }
}
