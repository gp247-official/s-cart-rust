//! Whether a redirect may be written from an old address (another platform's URL, a plugin's source) to a content,
//! and why not (PHP `SeoUrlLifecycle::inspectLegacyPath`). An existing redirect is never overwritten.
// @aidlc-unit seo
// @aidlc-story US-SEO-legacy-path-redirect
// @aidlc-story US-SEO-plugin-redirect-source
// @aidlc-adr ADR-seo-url-lifecycle-events

use super::path::{is_safe_local_path, normalize_path};

/// Outcome of the check, with the codes plugins read.
///
/// AI-DLC: unit seo · story US-SEO-legacy-path-redirect
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The redirect may be written.
    Ok,
    /// The same redirect is already there.
    AlreadyRedirected,
    /// The address is not a safe path of this site.
    NotLocal,
    /// The address is the content's own address.
    SameAsTarget,
    /// The address is the address of a content.
    OwnedByContent,
    /// The address is a fixed page of the site (cart, admin…).
    ReservedRoute,
    /// Another redirect already starts at the address.
    RedirectExists,
    /// The content type has no public address.
    UnsupportedType,
    /// The redirect source is not registered.
    UnknownSource,
}

impl Reason {
    /// Code of the reason.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::AlreadyRedirected => "already_redirected",
            Self::NotLocal => "not_local",
            Self::SameAsTarget => "same_as_target",
            Self::OwnedByContent => "owned_by_content",
            Self::ReservedRoute => "reserved_route",
            Self::RedirectExists => "redirect_exists",
            Self::UnsupportedType => "unsupported_type",
            Self::UnknownSource => "unknown_source",
        }
    }
}

/// Who answers at an address today.
///
/// AI-DLC: unit seo · story US-SEO-legacy-path-redirect
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Nobody.
    Free,
    /// A content of the store.
    Content,
    /// A fixed page.
    Reserved,
}

/// The redirect already starting at the address, when any: `(active, code, to)`.
pub type ExistingRow<'a> = Option<(bool, u16, &'a str)>;

/// The check; `owner` and `existing` are asked only when the earlier rules pass. Returns the reason with the
/// normalised source.
///
/// AI-DLC: unit seo · story US-SEO-legacy-path-redirect
pub fn inspect(legacy: &str, target: Option<&str>, owner: Owner, existing: ExistingRow<'_>) -> (Reason, String) {
    if !is_safe_local_path(legacy) {
        return (Reason::NotLocal, legacy.to_string());
    }
    let from = normalize_path(legacy);
    let Some(target) = target else {
        return (Reason::UnsupportedType, from);
    };
    if from == normalize_path(target) {
        return (Reason::SameAsTarget, from);
    }
    match owner {
        Owner::Content => return (Reason::OwnedByContent, from),
        Owner::Reserved => return (Reason::ReservedRoute, from),
        Owner::Free => {}
    }
    let reason = match existing {
        None => Reason::Ok,
        Some((true, 301, to)) if to == target => Reason::AlreadyRedirected,
        Some(_) => Reason::RedirectExists,
    };
    (reason, from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_apply_in_the_php_order() {
        let target = Some("/product/new.html");
        assert_eq!(
            inspect("//evil.example/x", target, Owner::Free, None).0,
            Reason::NotLocal
        );
        assert_eq!(
            inspect("/index.php?product_id=42", target, Owner::Free, None).0,
            Reason::NotLocal
        );
        assert_eq!(inspect("/old", None, Owner::Free, None).0, Reason::UnsupportedType);
        assert_eq!(
            inspect("/product/new.html/", target, Owner::Free, None).0,
            Reason::SameAsTarget
        );
        assert_eq!(inspect("/old", target, Owner::Content, None).0, Reason::OwnedByContent);
        assert_eq!(
            inspect("/cart.html", target, Owner::Reserved, None).0,
            Reason::ReservedRoute
        );
        assert_eq!(
            inspect("/old//path/", target, Owner::Free, None),
            (Reason::Ok, "/old/path".to_string())
        );
    }

    #[test]
    fn an_existing_redirect_is_never_overwritten() {
        let target = Some("/product/new.html");
        let same = Some((true, 301, "/product/new.html"));
        assert_eq!(inspect("/old", target, Owner::Free, same).0, Reason::AlreadyRedirected);
        for other in [
            Some((false, 301, "/product/new.html")),
            Some((true, 302, "/product/new.html")),
            Some((true, 301, "/x")),
        ] {
            assert_eq!(inspect("/old", target, Owner::Free, other).0, Reason::RedirectExists);
        }
        assert_eq!(Reason::RedirectExists.code(), "redirect_exists");
    }
}
