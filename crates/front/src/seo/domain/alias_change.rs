//! What the redirect table must become when a content's public path changes (PHP `SeoUrlLifecycle::writeRedirect`):
//! the content wins its new address (redirects starting there are switched off, never deleted), redirects that
//! pointed at the old address point straight at the new one (no chains), and the old address redirects to the new.
//! Never a redirect to itself, never a loop.
// @aidlc-unit seo
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-adr ADR-seo-url-lifecycle-events

use super::path::{is_local_target, lookup_candidates, normalize_path};

/// A redirect row of the store.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingRedirect {
    /// Row id.
    pub id: i64,
    /// Source path.
    pub from: String,
    /// Target.
    pub to: String,
    /// Whether it is switched on.
    pub active: bool,
}

/// The changes to make, in order.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedirectPlan {
    /// Rows to switch off: they start at the new address, which now belongs to the content.
    pub release: Vec<i64>,
    /// Rows to point at the new address: they pointed at the old one.
    pub repoint: Vec<i64>,
    /// Source of the redirect to write (normalised old address).
    pub from: String,
    /// Target of the redirect to write (new address).
    pub to: String,
    /// Row to update instead of inserting, when the source already has one.
    pub existing: Option<i64>,
}

/// The plan for a move from `old_path` to `new_path`; `None` when nothing must be written (same address, or an
/// address that is not a local path).
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub fn plan(old_path: &str, new_path: &str, rows: &[ExistingRedirect]) -> Option<RedirectPlan> {
    if !is_local_target(old_path) || !is_local_target(new_path) {
        return None;
    }
    let from = normalize_path(old_path);
    if from == normalize_path(new_path) {
        return None;
    }
    let release = released_by(new_path, rows);
    let repoint = rows
        .iter()
        .filter(|row| row.active && !release.contains(&row.id) && normalize_path(&row.to) == from)
        // WHY: a row starting at the new address would become a redirect to itself; it was released above, and a
        // row whose source normalises to the new address is skipped for the same reason.
        .filter(|row| normalize_path(&row.from) != normalize_path(new_path))
        .map(|row| row.id)
        .collect();
    let existing = rows.iter().find(|row| row.from == from).map(|row| row.id);
    Some(RedirectPlan {
        release,
        repoint,
        from,
        to: new_path.to_string(),
        existing,
    })
}

/// Active rows starting at `path` (as written, normalised, or with a trailing `/`): a content now lives there.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub fn released_by(path: &str, rows: &[ExistingRedirect]) -> Vec<i64> {
    let candidates = lookup_candidates(path);
    rows.iter()
        .filter(|row| row.active && candidates.contains(&row.from))
        .map(|row| row.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, from: &str, to: &str, active: bool) -> ExistingRedirect {
        ExistingRedirect {
            id,
            from: from.into(),
            to: to.into(),
            active,
        }
    }

    #[test]
    fn a_renamed_content_redirects_its_old_address() {
        let plan = plan("/product/a.html", "/product/b.html", &[]).unwrap();
        assert_eq!(
            (plan.from.as_str(), plan.to.as_str()),
            ("/product/a.html", "/product/b.html")
        );
        assert!(plan.release.is_empty() && plan.repoint.is_empty() && plan.existing.is_none());
    }

    #[test]
    fn a_second_rename_points_older_redirects_straight_at_the_newest_address() {
        let rows = [row(1, "/product/a.html", "/product/b.html", true)];
        let plan = plan("/product/b.html", "/product/c.html", &rows).unwrap();
        assert_eq!(plan.repoint, [1]);
        assert_eq!(plan.from, "/product/b.html");
        assert_eq!(plan.existing, None);
    }

    #[test]
    fn going_back_to_an_old_address_switches_off_the_redirect_that_hides_it() {
        // a → b happened: row 1 is a → b. Now b → a.
        let rows = [row(1, "/product/a.html", "/product/b.html", true)];
        let plan = plan("/product/b.html", "/product/a.html", &rows).unwrap();
        assert_eq!(plan.release, [1]);
        assert!(plan.repoint.is_empty(), "a released row is not pointed at itself");
        assert_eq!(
            (plan.from.as_str(), plan.to.as_str()),
            ("/product/b.html", "/product/a.html")
        );
    }

    #[test]
    fn nothing_is_written_for_the_same_or_a_foreign_address() {
        assert_eq!(plan("/a", "/a/", &[]), None);
        assert_eq!(plan("/a", "//evil.example/a", &[]), None);
        assert_eq!(plan("a", "/b", &[]), None);
    }

    #[test]
    fn the_existing_row_of_the_old_address_is_reused_and_variants_are_released() {
        let rows = [
            row(7, "/old", "/elsewhere", false),
            row(8, "/new/", "/x", true),
            row(9, "/y", "/old/", true),
        ];
        let plan = plan("/old", "/new", &rows).unwrap();
        assert_eq!(plan.existing, Some(7));
        assert_eq!(plan.release, [8]);
        assert_eq!(plan.repoint, [9]);
    }
}
