//! Rules of the layout block form (ADR-front-admin-layout-block-pickers): the page-type tokens a block shows on
//! (`*` or a comma list stored in `page`), the closed list of layout positions the base layout prints, and the
//! three block kinds. The pickers offer only what the storefront renders.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-004
// @aidlc-adr ADR-front-admin-layout-block-pickers

use super::problems::FieldRule;

/// Every page.
pub const ALL_PAGES: &str = "*";
/// Longest stored page list (`page` column).
pub const PAGE_MAX: usize = 200;
/// Longest page-type token.
const TOKEN_MAX: usize = 100;

/// Layout positions of the base layout (`blocks.<position>`), with their label keys (S-Cart PHP
/// `gp247-config.front.layout_position`). A closed list: a block elsewhere would never render.
pub const POSITIONS: [(&str, &str); 7] = [
    ("header", "admin.layout_block_position.header"),
    ("top", "admin.layout_block_position.top"),
    ("left", "admin.layout_block_position.left"),
    ("center", "admin.layout_block_position.center"),
    ("right", "admin.layout_block_position.right"),
    ("bottom", "admin.layout_block_position.bottom"),
    ("footer", "admin.layout_block_position.footer"),
];

/// Page types of the front screens (`ScreenId::layout_page`), with their label keys (PHP `FrontLayoutPage`).
pub const FRONT_PAGES: [(&str, &str); 3] = [
    ("front_home", "admin.layout_block_page.home"),
    ("front_page_detail", "admin.layout_block_page.page_detail"),
    ("front_search", "admin.layout_block_page.search"),
];

/// Kinds of block.
pub const KINDS: [&str; 3] = ["html", "view", "page"];

/// Whether `token` is a page-type token a template or plugin may emit: lower-case letters, digits and `_`.
pub fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= TOKEN_MAX
        && token
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The `page` column of the chosen `tokens`: `*` when it is among them, else the tokens joined by commas, each
/// once, in the order chosen.
///
/// # Errors
///
/// [`FieldRule::Required`] for none, [`FieldRule::NotAllowed`] for a malformed token, [`FieldRule::TooLong`] when
/// the list exceeds the column.
pub fn page_scope(tokens: &[String]) -> Result<String, FieldRule> {
    let tokens: Vec<&str> = tokens
        .iter()
        .map(|token| token.trim())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Err(FieldRule::Required);
    }
    if tokens.contains(&ALL_PAGES) {
        return Ok(ALL_PAGES.to_string());
    }
    let mut unique: Vec<&str> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if !valid_token(token) {
            return Err(FieldRule::NotAllowed);
        }
        if !unique.contains(&token) {
            unique.push(token);
        }
    }
    let joined = unique.join(",");
    if joined.len() > PAGE_MAX {
        return Err(FieldRule::TooLong { max: PAGE_MAX });
    }
    Ok(joined)
}

/// The tokens of a stored `page` column (`*` → `["*"]`; empty entries dropped).
pub fn page_tokens(page: &str) -> Vec<String> {
    let page = page.trim();
    if page == ALL_PAGES {
        return vec![ALL_PAGES.to_string()];
    }
    page.split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

/// `raw` when it is a position of [`POSITIONS`].
///
/// # Errors
///
/// [`FieldRule::Required`] or [`FieldRule::NotAllowed`].
pub fn position(raw: &str) -> Result<&'static str, FieldRule> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(FieldRule::Required);
    }
    POSITIONS
        .iter()
        .map(|(key, _)| *key)
        .find(|key| *key == raw)
        .ok_or(FieldRule::NotAllowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(raw: &[&str]) -> Vec<String> {
        raw.iter().map(|t| (*t).to_string()).collect()
    }

    #[test]
    fn a_star_wins_and_lists_are_joined_once() {
        assert_eq!(page_scope(&tokens(&["front_home", "*"])).unwrap(), "*");
        assert_eq!(
            page_scope(&tokens(&[" shop_cart", "front_home", "shop_cart"])).unwrap(),
            "shop_cart,front_home"
        );
        assert_eq!(page_scope(&tokens(&["", " "])), Err(FieldRule::Required));
    }

    #[test]
    fn custom_tokens_must_be_well_formed_and_fit_the_column() {
        assert_eq!(page_scope(&tokens(&["news_detail"])).unwrap(), "news_detail");
        for bad in ["News", "a,b", "x-y", "<script>", "é"] {
            assert_eq!(page_scope(&tokens(&[bad])), Err(FieldRule::NotAllowed), "{bad}");
        }
        let many: Vec<String> = (0..30).map(|n| format!("page_type_{n:03}")).collect();
        assert_eq!(page_scope(&many), Err(FieldRule::TooLong { max: PAGE_MAX }));
    }

    #[test]
    fn stored_lists_read_back_as_tokens() {
        assert_eq!(page_tokens("*"), tokens(&["*"]));
        assert_eq!(
            page_tokens("front_home, ,shop_cart"),
            tokens(&["front_home", "shop_cart"])
        );
        assert!(page_tokens("").is_empty());
    }

    #[test]
    fn positions_are_a_closed_list() {
        assert_eq!(position(" top "), Ok("top"));
        assert_eq!(position("top_site"), Err(FieldRule::NotAllowed));
        assert_eq!(position(""), Err(FieldRule::Required));
    }
}
