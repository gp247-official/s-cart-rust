//! Feature-Test: hostile text reaching the admin lists of the shop — typed in a search box or a sort choice, or kept in a
//! record — stays text in the page and in the query.
// @aidlc-unit shop-admin
// @aidlc-story US-CMP-xss-sqli-payload-regression

mod support;

use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{create, owner};

const LISTS: [&str; 5] = ["brand", "supplier", "product", "order", "customer"];

/// A search for a piece of SQL finds nothing and breaks nothing, and an unknown sort is ignored.
#[laravel::test(app = create)]
async fn a_hostile_search_or_sort_of_a_list_changes_nothing(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post("/gp247_admin/brand")
        .acting_as(&owner)
        .json(json!({ "name": "Zq Plain", "alias": "zq-plain", "image": "/data/brand/a.png" }))
        .await
        .assert_redirect();
    for list in LISTS {
        let path = format!("/gp247_admin/{list}");
        for typed in [
            "%27%20OR%201%3D1%20--",
            "%22%20OR%20%22%22%3D%22",
            "x%3B%20DROP%20TABLE%20y",
            "%5C%27%20OR%201%3D1",
        ] {
            let page = app
                .get(format!("{path}?q={typed}"))
                .acting_as(&owner)
                .await
                .assert_ok()
                .assert_inertia();
            let found = page.page().props["rows"]["data"].as_array().map(Vec::len);
            assert_eq!(found, Some(0), "{list}?q={typed}");
            for choice in ["sort", "sort_by", "order", "direction"] {
                app.get(format!("{path}?{choice}={typed}"))
                    .acting_as(&owner)
                    .await
                    .assert_ok();
            }
        }
    }
}

/// The page carries its records as data inside a script element; a name holding `</script>` does not end it.
#[laravel::test(app = create)]
async fn a_hostile_name_does_not_leave_the_data_of_the_page(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    for (index, name) in ["</script><img src=x onerror=alert(1)>", "'\"><svg onload=alert(1)>"]
        .iter()
        .enumerate()
    {
        app.post("/gp247_admin/brand")
            .acting_as(&owner)
            .json(json!({ "name": format!("Zq {name}"), "alias": format!("zq-hostile-{index}"), "image": "/data/brand/a.png" }))
            .await
            .assert_redirect();
    }
    let page = app.get("/gp247_admin/brand?q=Zq").acting_as(&owner).await;
    let html = page.assert_ok().text();
    assert!(html.contains("zq-hostile-0"), "the records are listed");
    for alive in ["<img src=x", "<svg onload"] {
        assert!(!html.contains(alive), "{alive}");
    }
}
