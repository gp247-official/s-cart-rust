//! The SEO check of a store (PHP `SeoAudit`): a fixed catalogue of finding codes, each "to fix" or "to review",
//! the result kept for the screen, the admin alert and the doctor, and the pure parts of the checks (redirect
//! loops, off-site canonical URLs).
// @aidlc-unit seo
// @aidlc-story US-SEO-audit
// @aidlc-story US-SEO-health-alert
// @aidlc-adr ADR-seo-audit-and-health

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::url_scheme::split_origin;

/// Most examples kept per finding.
pub const MAX_EXAMPLES: usize = 20;
/// Seconds one run may take before it stops and reports itself incomplete.
pub const TIME_BUDGET_SECONDS: u64 = 20;
/// Days a result is kept.
pub const KEEP_DAYS: u64 = 7;
/// Hops followed when looking for a redirect loop.
pub const MAX_HOPS: usize = 10;
/// Days a logged 404 counts as recent for `redirect_to_missing`.
pub const RECENT_404_DAYS: i32 = 7;

/// How serious a finding is.
///
/// AI-DLC: unit seo · story US-SEO-audit
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Must be fixed.
    Fix,
    /// Worth a look.
    Review,
}

/// A finding code; the order is the order checks run and results show.
///
/// AI-DLC: unit seo · story US-SEO-audit
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// robots.txt keeps every crawler out of the whole site.
    RobotsBlocksSite,
    /// Active content marked noindex.
    ContentNoindex,
    /// Redirects forming a loop.
    RedirectLoop,
    /// A redirect whose target recently answered 404.
    RedirectToMissing,
    /// A canonical URL on another site.
    CanonicalOffsite,
    /// Content without any description.
    MissingDescription,
    /// Several contents with the same title.
    DuplicateTitle,
    /// A redirect leading to another redirect.
    RedirectChain,
    /// Every catalog source switched off in the sitemap.
    SitemapAllOff,
    /// The store has no description.
    StoreMissingDescription,
    /// The store has no share image.
    StoreMissingOgImage,
    /// No Google verification code.
    NoSearchVerification,
    /// SEO rows whose content no longer exists.
    OrphanSeoRows,
}

impl Code {
    /// Every code, in run order.
    pub const ALL: [Self; 13] = [
        Self::RobotsBlocksSite,
        Self::ContentNoindex,
        Self::RedirectLoop,
        Self::RedirectToMissing,
        Self::CanonicalOffsite,
        Self::MissingDescription,
        Self::DuplicateTitle,
        Self::RedirectChain,
        Self::SitemapAllOff,
        Self::StoreMissingDescription,
        Self::StoreMissingOgImage,
        Self::NoSearchVerification,
        Self::OrphanSeoRows,
    ];

    /// Level of the finding.
    pub const fn level(self) -> Level {
        match self {
            Self::RobotsBlocksSite
            | Self::ContentNoindex
            | Self::RedirectLoop
            | Self::RedirectToMissing
            | Self::CanonicalOffsite => Level::Fix,
            _ => Level::Review,
        }
    }

    /// Code as stored and shown in test ids (`content_noindex`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RobotsBlocksSite => "robots_blocks_site",
            Self::ContentNoindex => "content_noindex",
            Self::RedirectLoop => "redirect_loop",
            Self::RedirectToMissing => "redirect_to_missing",
            Self::CanonicalOffsite => "canonical_offsite",
            Self::MissingDescription => "missing_description",
            Self::DuplicateTitle => "duplicate_title",
            Self::RedirectChain => "redirect_chain",
            Self::SitemapAllOff => "sitemap_all_off",
            Self::StoreMissingDescription => "store_missing_description",
            Self::StoreMissingOgImage => "store_missing_og_image",
            Self::NoSearchVerification => "no_search_verification",
            Self::OrphanSeoRows => "orphan_seo_rows",
        }
    }

    /// Translation key of the finding's title (PHP labels).
    pub fn label_key(self) -> String {
        match self {
            Self::RedirectToMissing => "admin.seo_audit.code_redirect_to_recent_404".to_string(),
            other => format!("admin.seo_audit.code_{}", other.as_str()),
        }
    }
}

/// One example of a finding.
///
/// AI-DLC: unit seo · story US-SEO-audit
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Example {
    /// Content type or `redirect`.
    pub kind: String,
    /// Id of the content or redirect.
    pub id: String,
    /// Name shown.
    pub label: String,
    /// Admin path of the edit screen (empty when none).
    pub url: String,
    /// Extra fact (time of the last 404).
    pub note: Option<String>,
}

/// One finding of a run.
///
/// AI-DLC: unit seo · story US-SEO-audit
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Code.
    pub code: Code,
    /// Level.
    pub level: Level,
    /// How many.
    pub count: u64,
    /// Up to [`MAX_EXAMPLES`] examples.
    pub examples: Vec<Example>,
}

/// The result of one run for one store.
///
/// AI-DLC: unit seo · story US-SEO-audit
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRun {
    /// Store id.
    pub store_id: String,
    /// When it ran (ISO 8601).
    pub checked_at: String,
    /// Whether every check ran within the time budget.
    pub complete: bool,
    /// Findings with at least one occurrence.
    pub findings: Vec<Finding>,
}

impl AuditRun {
    /// Findings that must be fixed.
    pub fn to_fix(&self) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(|finding| finding.level == Level::Fix)
    }
}

/// Host of `url` in lower case without a leading `www.` (empty when it has none).
///
/// AI-DLC: unit seo · story US-SEO-audit
pub fn bare_host(url: &str) -> String {
    let host = split_origin(url.trim())
        .0
        .split_once("://")
        .map(|(_, authority)| authority)
        .unwrap_or_default();
    let host = host
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default();
    host.to_ascii_lowercase().trim_start_matches("www.").to_string()
}

/// Redirect loops among active redirects (`from → to`): each loop once, as its sorted member addresses; a start
/// address is followed for at most [`MAX_HOPS`] hops.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub fn redirect_loops(redirects: &HashMap<String, String>) -> Vec<Vec<String>> {
    let mut seen: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut starts: Vec<&String> = redirects.keys().collect();
    starts.sort();
    for start in starts {
        let mut visited = vec![start.clone()];
        let mut current = start;
        for _ in 0..MAX_HOPS {
            let Some(next) = redirects.get(current) else {
                break;
            };
            if next == start {
                let mut members = visited.clone();
                members.sort();
                seen.insert(members);
                break;
            }
            if visited.contains(next) {
                break;
            }
            visited.push(next.clone());
            current = next;
        }
    }
    seen.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_codes_must_be_fixed_and_eight_reviewed() {
        let fix = Code::ALL.iter().filter(|code| code.level() == Level::Fix).count();
        assert_eq!((fix, Code::ALL.len() - fix), (5, 8));
        assert_eq!(
            Code::RedirectToMissing.label_key(),
            "admin.seo_audit.code_redirect_to_recent_404"
        );
        assert_eq!(Code::ContentNoindex.label_key(), "admin.seo_audit.code_content_noindex");
        assert_eq!(
            serde_json::to_string(&Code::OrphanSeoRows).unwrap(),
            "\"orphan_seo_rows\""
        );
    }

    #[test]
    fn hosts_compare_without_www_and_case() {
        assert_eq!(bare_host("https://WWW.Shop.test/a"), "shop.test");
        assert_eq!(bare_host("https://shop.test:8443/b"), "shop.test");
        assert_eq!(bare_host("/relative"), "");
    }

    #[test]
    fn each_redirect_loop_is_found_once() {
        let map: HashMap<String, String> = [
            ("/x", "/y"),
            ("/y", "/x"),
            ("/a", "/b"),
            ("/b", "/c"),
            ("/s", "/s2"),
            ("/s2", "/s3"),
            ("/s3", "/s"),
        ]
        .into_iter()
        .map(|(from, to)| (from.to_string(), to.to_string()))
        .collect();
        assert_eq!(
            redirect_loops(&map),
            vec![
                vec!["/s".to_string(), "/s2".to_string(), "/s3".to_string()],
                vec!["/x".to_string(), "/y".to_string()]
            ]
        );
    }
}
