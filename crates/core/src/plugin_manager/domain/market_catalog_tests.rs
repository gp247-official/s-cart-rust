use serde_json::json;

use super::*;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn raw(key: &str) -> Value {
    json!({
        "key": key, "name": "Banner", "description": "Shows\na banner", "sku": "gp247-banner", "version": "1.2",
        "gp247_version": "1.0, 1.x", "is_free": "1", "price": "19.9000", "platforms": ["rust"],
        "code": "Content", "username": "gp247", "link": "https://api.example/process/link?key=x",
        "rated": "4.5000", "times": "3", "download": "--",
        "checksum_sha256": "AB".repeat(32), "signer_key_id": "0123456789abcdef"
    })
}

fn one(value: Value) -> Option<MarketItem> {
    parse_page(&json!({ "data": [value] }))
        .unwrap()
        .items
        .into_iter()
        .next()
}

fn offered(change: impl FnOnce(&mut Value)) -> MarketItem {
    let mut value = raw("Banner");
    change(&mut value);
    one(value).unwrap()
}

fn running(version: &str) -> LocalState {
    LocalState {
        presence: Some(Presence::Installed),
        active: Some(v(version)),
        ..LocalState::default()
    }
}

#[test]
fn an_item_is_read_with_numbers_sent_as_text() {
    let item = one(raw("Banner")).unwrap();
    assert_eq!(item.description, "Shows a banner");
    assert_eq!(item.cores, ["1.0", "1.x"]);
    assert_eq!(item.price.as_deref(), Some("19.90"));
    assert_eq!((item.rated, item.reviews, item.downloads), (4.5, 3, None));
    assert!(item.free && item.compatible && item.on_platform);
    assert_eq!(item.checksum.as_deref(), Some("ab".repeat(32).as_str()));
    assert_eq!(item.signer.as_deref(), Some("0123456789abcdef"));
}

#[test]
fn items_that_cannot_be_identified_are_dropped_and_the_rest_stay() {
    let answer = json!({ "data": [raw("../etc"), raw("Good"), 7, { "key": "NoVersion" }, raw("a b")] });
    let page = parse_page(&answer).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].key, "Good");
    assert!(parse_page(&json!({ "error": 1 })).is_none());
    assert!(parse_page(&json!([])).is_none());
}

#[test]
fn hostile_fields_are_bounded_or_ignored() {
    let item = offered(|raw| {
        raw["name"] = json!("x".repeat(5000));
        raw["link"] = json!("javascript:alert(1)");
        raw["price"] = json!("<b>1</b>");
        raw["checksum_sha256"] = json!("zz");
        raw["signer_key_id"] = json!(12);
        raw["rated"] = json!("1e400");
        raw["sku"] = json!("s".repeat(101));
        raw["is_free"] = json!("yes");
    });
    assert_eq!(item.name.chars().count(), MAX_NAME);
    assert_eq!(
        (item.link, item.price, item.checksum, item.signer),
        (None, None, None, None)
    );
    assert_eq!(item.rated, 0.0);
    assert!(item.sku.is_empty() && !item.free);
    assert_eq!(offered(|raw| raw["name"] = json!("")).name, "Banner");
}

#[test]
fn page_numbers_and_category_counts_are_whole_numbers() {
    let page = parse_page(&json!({
        "data": [], "current_page": "9", "last_page": 3, "total": "61",
        "meta": { "code_counts": { "Payment": 2, "": "5", "Bad": "x" } }
    }))
    .unwrap();
    assert_eq!((page.page, page.last_page, page.total), (3, 3, 61));
    let counts = page.code_counts.unwrap();
    assert_eq!((counts["Payment"], counts[""], counts.len()), (2, 5, 2));
    let bare = parse_page(&json!({ "data": [], "current_page": 0, "last_page": -4 })).unwrap();
    assert_eq!((bare.page, bare.last_page, bare.code_counts), (1, 1, None));
}

#[test]
fn the_needed_core_is_the_lowest_line_above_the_running_one() {
    let lines = |list: &[&str]| list.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    assert_eq!(
        needed_core(&lines(&["1.5", "1.2", "0.9"]), &v("1.0.0")).as_deref(),
        Some("1.2")
    );
    assert_eq!(needed_core(&lines(&["2.x"]), &v("1.4.0")).as_deref(), Some("2.0"));
    assert_eq!(needed_core(&lines(&["1.0", "odd", ""]), &v("1.4.0")), None);
}

#[test]
fn an_item_not_installed_here_can_be_installed_or_says_why_not() {
    let core = v("1.0.0");
    let none = LocalState::default();
    assert_eq!(
        row_state(&offered(|_| {}), &none, &core),
        RowState::Install { license_needed: false }
    );
    let paid = offered(|raw| raw["is_free"] = json!(0));
    assert_eq!(
        row_state(&paid, &none, &core),
        RowState::Install { license_needed: true }
    );
    let licensed = LocalState {
        licensed: true,
        ..LocalState::default()
    };
    assert_eq!(
        row_state(&paid, &licensed, &core),
        RowState::Install { license_needed: false }
    );
    let newer = offered(|raw| {
        raw["compatible"] = json!(false);
        raw["gp247_version"] = json!("1.5,2.0");
    });
    assert_eq!(
        row_state(&newer, &none, &core),
        RowState::NeedsCore { needed: "1.5".into() }
    );
    let older = offered(|raw| {
        raw["compatible"] = json!(false);
        raw["gp247_version"] = json!("0.9");
    });
    assert_eq!(row_state(&older, &none, &core), RowState::CoreNotSupported);
    let php = offered(|raw| raw["platforms"] = json!(["php"]));
    assert_eq!(row_state(&php, &none, &core), RowState::CoreNotSupported);
}

#[test]
fn what_is_here_already_keeps_its_own_label() {
    let core = v("1.0.0");
    let item = offered(|_| {});
    assert_eq!(
        row_state(&item, &running("1.0"), &core),
        RowState::Update {
            current: "1.0".into(),
            license_needed: false
        }
    );
    assert_eq!(
        row_state(&item, &running("1.2.0"), &core),
        RowState::Installed {
            current: "1.2.0".into()
        }
    );
    let unfit = offered(|raw| raw["compatible"] = json!(false));
    assert_eq!(
        row_state(&unfit, &running("1.0"), &core),
        RowState::Installed { current: "1.0".into() }
    );
    let state = |presence, bundled| LocalState {
        bundled,
        presence,
        ..LocalState::default()
    };
    assert_eq!(
        row_state(&unfit, &state(Some(Presence::Orphan), false), &core),
        RowState::Orphan { data_version: None }
    );
    assert_eq!(
        row_state(&item, &state(Some(Presence::LocalOnly), false), &core),
        RowState::OnDisk
    );
    assert_eq!(row_state(&item, &state(None, true), &core), RowState::BuiltIn);
}

#[test]
fn a_version_waiting_for_approval_is_reviewed_unless_a_newer_one_is_offered() {
    let core = v("1.0.0");
    let waiting = |pending: &str| LocalState {
        pending: Some(v(pending)),
        ..running("1.0")
    };
    let item = offered(|_| {});
    assert_eq!(
        row_state(&item, &waiting("1.2"), &core),
        RowState::Pending { waiting: "1.2".into() }
    );
    assert!(matches!(
        row_state(&item, &waiting("1.1"), &core),
        RowState::Update { .. }
    ));
}

#[test]
fn each_group_has_its_listing() {
    assert_eq!(listing_path(ExtensionGroup::Plugins), "/plugins");
    assert_eq!(listing_path(ExtensionGroup::Templates), "/templates");
}
