//! Feature-Test: what agents may change in the shop: nothing until the owner lets them, nothing the account could not change on the
//! screens, and nothing of weight before the user agreed to exactly that.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-order-status-write
// @aidlc-story US-plugin-mcp-server-shipping-status-write
// @aidlc-story US-plugin-mcp-server-order-note-write
// @aidlc-story US-plugin-mcp-server-stock-adjust-write
// @aidlc-story US-plugin-mcp-server-seo-write
// @aidlc-story US-plugin-mcp-server-rbac-tools

mod support;

use std::time::Duration;

use gp247_mcp::plugin_mcp_server::application::catalog::Level;
use gp247_shop::shop_admin::infrastructure::seed_order::seed_orders;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::{Agent, admin, create, give, grant, log, setting, token_for, token_of};

/// The tools that change something.
const CHANGING: [&str; 5] = [
    "update_order_status",
    "update_shipping_status",
    "add_order_note",
    "adjust_stock",
    "update_seo",
];

/// Runs `sql`, which changes the data of the test.
macro_rules! given {
    ($($sql:tt)+) => {
        db::query!($($sql)+).update().await.expect("prepare the data")
    };
}

/// The one value `sql` finds.
macro_rules! now {
    ($kind:ty, $($sql:tt)+) => {
        db::query!($($sql)+).scalar::<$kind>().await.expect("read the data")
    };
}

/// A shop with an order of two green mugs, of which three are left, and a set that is put together from others.
async fn shop() {
    seed_orders().await.expect("seed statuses");
    given!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, status, price, stock, sold, minimum, weight)
         VALUES ('P-1', 'MUG-1', 'green-mug', 0, 1, 12.50, 3, 7, 1, 0), ('P-2', 'SET-1', 'tea-set', 1, 1, 30, 5, 0, 1, 0)"
    );
    given!(
        "INSERT INTO gp247_shop_product_description (product_id, lang, name, description) VALUES ('P-1', 'en', '<b>Green</b> mug', 'A mug')"
    );
    given!(
        "INSERT INTO gp247_shop_order (id, customer_id, first_name, email, currency, exchange_rate, subtotal, total, received, balance,
                                       status, payment_status, shipping_status)
         VALUES ('O-1', '0', 'Ann', 'ann@shop.example', 'USD', 1, 25, 25, 0, 25, 1, 1, 1)"
    );
    given!(
        "INSERT INTO gp247_shop_order_detail (id, order_id, product_id, name, sku, price, qty, total_price, tax, currency, attribute)
         VALUES ('L-1', 'O-1', 'P-1', 'Green mug', 'MUG-1', 12.50, 2, 25, 0, 'USD', '[]')"
    );
}

/// An agent of an administrator who may do everything, with every tool on and a token that writes.
async fn writer(app: &Application) -> Agent<'_> {
    setting("endpoint_enabled", "1").await;
    for tool in CHANGING {
        setting(&format!("tool_{tool}"), "1").await;
    }
    let owner = admin("owner", Some("administrator")).await;
    Agent {
        app,
        token: token_of(&owner, Level::Write, &[], 30).await,
    }
}

/// `sent` with the code of `preview`.
fn with_code(mut sent: Value, preview: &Value) -> Value {
    assert_eq!(preview["applied"], false, "{preview}");
    sent["confirm_code"] = preview["confirm_code"].clone();
    assert!(
        sent["confirm_code"].as_str().is_some_and(|code| code.len() >= 16),
        "{preview}"
    );
    sent
}

/// The stock of product `P-1`.
async fn stock() -> Option<String> {
    now!(
        String,
        "SELECT trim_scale(stock)::text FROM gp247_shop_product WHERE id = 'P-1'"
    )
}

/// The lines in the history of order `O-1`.
async fn history() -> Vec<(String, String)> {
    db::query!("SELECT admin_id, content FROM gp247_shop_order_history WHERE order_id = 'O-1' ORDER BY add_date, id")
        .select_as()
        .await
        .expect("read the history")
}

#[laravel::test(app = create)]
async fn nothing_changes_until_the_owner_lets_it(app: Application) {
    shop().await;
    setting("endpoint_enabled", "1").await;
    let owner = admin("owner", Some("administrator")).await;
    let agent = Agent {
        app: &app,
        token: token_of(&owner, Level::Write, &[], 30).await,
    };
    assert!(
        agent
            .tools()
            .await
            .iter()
            .all(|name| !CHANGING.contains(&name.as_str())),
        "off at first"
    );
    let sent = json!({ "name": "add_order_note", "arguments": { "order_id": "O-1", "note": "x" } });
    assert!(agent.ask("tools/call", sent.clone()).await.text().contains("error"));

    setting("tool_add_order_note", "1").await;
    assert!(agent.tools().await.contains(&"add_order_note".to_owned()));
    let reader = Agent {
        app: &app,
        token: token_for(&owner, &[], 30).await,
    };
    assert!(
        !reader.tools().await.contains(&"add_order_note".to_owned()),
        "a token that reads"
    );
    assert!(reader.ask("tools/call", sent).await.text().contains("error"));
    assert!(history().await.is_empty());
}

#[laravel::test(app = create)]
async fn an_agent_changes_what_its_account_may_change(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let clerk = admin("clerk", None).await;
    give(&clerk, "mcp.use").await;
    grant(
        &clerk,
        "GET::gp247_admin/order*,GET::gp247_admin/product*,ANY::gp247_admin/seo_audit*",
    )
    .await;
    let limited = Agent {
        app: &app,
        token: token_of(&clerk, Level::Write, &[], 30).await,
    };
    let tools = limited.tools().await;
    assert!(
        tools.contains(&"get_order".to_owned()) && tools.contains(&"update_seo".to_owned()),
        "{tools:?}"
    );
    for name in ["update_order_status", "add_order_note", "adjust_stock"] {
        assert!(
            !tools.contains(&name.to_owned()),
            "looking is no right to change: {name}"
        );
    }
    let seo = json!({ "type": "product", "id": "P-1", "title": "New" });
    assert_eq!(limited.refused("update_seo", seo.clone()).await, "Not allowed.");
    agent.found("update_seo", seo).await;
}

#[laravel::test(app = create)]
async fn an_order_changes_after_the_user_agreed(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let cancel = json!({ "order_id": "O-1", "status": 4, "note": "asked by <i>Ann</i>" });
    let told = agent.found("update_order_status", cancel.clone()).await;
    assert_eq!(
        (&told["applied"], &told["expires_in_seconds"]),
        (&json!(false), &json!(300))
    );
    let preview = &told["preview"];
    assert_eq!((&preview["from"]["id"], &preview["to"]["id"]), (&json!(1), &json!(4)));
    assert_eq!(
        (&preview["restock"], &preview["takes_stock_back"], &preview["locked"]),
        (&json!(true), &json!(false), &json!(false))
    );
    assert_eq!(
        now!(i32, "SELECT status::int4 FROM gp247_shop_order WHERE id = 'O-1'"),
        Some(1)
    );
    assert!(history().await.is_empty(), "a preview writes nothing");

    assert_eq!(preview["note"], "asked by <i>Ann</i>");
    let mut changed = with_code(cancel.clone(), &told);
    changed["note"] = json!("something else");
    assert!(
        agent
            .refused("update_order_status", changed)
            .await
            .contains("another change"),
        "the note is agreed to as well"
    );
    let sent = with_code(
        cancel.clone(),
        &agent.found("update_order_status", cancel.clone()).await,
    );
    let done = agent.found("update_order_status", sent.clone()).await;
    assert_eq!((&done["applied"], &done["status"]["id"]), (&json!(true), &json!(4)));
    assert_eq!(stock().await.as_deref(), Some("5"), "the mugs are back");
    let lines = history().await;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].0, "AU-owner");
    assert!(
        lines[0].1.contains("(MCP)") && lines[0].1.contains("&lt;i&gt;Ann"),
        "{lines:?}"
    );
    let again = agent.found("update_order_status", sent).await;
    assert_eq!(again["changed"], false, "sent again, it has happened already");
    assert_eq!((stock().await.as_deref(), history().await.len()), (Some("5"), 1));

    // Taking it up again needs two mugs; there is one.
    given!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, detail)
           VALUES ('', 'product_config', 'product_stock', '1', 0, '1', 0, ''), ('', 'product_config', 'product_buy_out_of_stock', '0', 0, '1', 0, '')
           ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value"#
    );
    given!("UPDATE gp247_shop_product SET stock = 1 WHERE id = 'P-1'");
    let reopen = json!({ "order_id": "O-1", "status": 1 });
    let told = agent.found("update_order_status", reopen.clone()).await;
    assert_eq!(
        (&told["preview"]["takes_stock_back"], &told["preview"]["locked"]),
        (&json!(true), &json!(true))
    );
    let why = agent.refused("update_order_status", with_code(reopen, &told)).await;
    assert!(why.contains("not enough stock"), "{why}");
    assert_eq!((stock().await.as_deref(), history().await.len()), (Some("1"), 1));
    let same = agent.found("update_order_status", cancel).await;
    assert_eq!((&same["changed"], &same["confirm_code"]), (&json!(false), &Value::Null));
}

#[laravel::test(app = create)]
async fn a_code_stands_for_one_change_by_one_token(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let other = {
        let owner = admin("second", Some("administrator")).await;
        Agent {
            app: &app,
            token: token_of(&owner, Level::Write, &[], 30).await,
        }
    };
    let (tool, take) = ("adjust_stock", json!({ "product_id": "P-1", "delta": -1 }));
    let wrong = "belongs to another change";

    let sent = with_code(take.clone(), &agent.found(tool, take.clone()).await);
    assert!(other.refused(tool, sent.clone()).await.contains(wrong), "another token");
    assert!(agent.refused(tool, sent).await.contains(wrong), "and trying burns it");

    let mut sent = with_code(take.clone(), &agent.found(tool, take.clone()).await);
    sent["delta"] = json!(-2);
    assert!(agent.refused(tool, sent).await.contains(wrong), "another amount");

    let mut sent = take.clone();
    sent["confirm_code"] = json!("aaaaaaaaaaaaaaaaaaaaaaaa");
    assert!(agent.refused(tool, sent).await.contains(wrong), "a guess");

    let sent = with_code(take.clone(), &agent.found(tool, take.clone()).await);
    app.travel(Duration::from_secs(301));
    assert!(agent.refused(tool, sent).await.contains(wrong), "too late");
    assert_eq!(stock().await.as_deref(), Some("3"), "nothing was changed");

    // The user agreed to finishing a new order; it was canceled on the screen meanwhile, and finishing it would take goods again.
    let done = json!({ "order_id": "O-1", "status": 5 });
    let sent = with_code(done.clone(), &agent.found("update_order_status", done).await);
    given!("UPDATE gp247_shop_order SET status = 4 WHERE id = 'O-1'");
    assert!(agent.refused("update_order_status", sent).await.contains(wrong));
}

#[laravel::test(app = create)]
async fn one_code_changes_the_stock_once(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let take = json!({ "product_id": "P-1", "delta": -1 });
    let sent = with_code(take.clone(), &agent.found("adjust_stock", take).await);
    let mut results = Vec::new();
    for _ in 0..4 {
        results.push(agent.result("adjust_stock", sent.clone()).await);
    }
    assert_eq!(
        results.iter().filter(|result| result["isError"] == false).count(),
        1,
        "{results:?}"
    );
    assert_eq!(stock().await.as_deref(), Some("2"));
}

#[laravel::test(app = create)]
async fn an_order_is_sent_after_the_user_agreed(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let (tool, send) = (
        "update_shipping_status",
        json!({ "order_id": "O-1", "shipping_status": "2" }),
    );
    let told = agent.found(tool, send.clone()).await;
    assert_eq!(
        (&told["preview"]["from"]["id"], &told["preview"]["to"]["id"]),
        (&json!(1), &json!(2))
    );
    let done = agent.found(tool, with_code(send.clone(), &told)).await;
    assert_eq!(
        (&done["applied"], &done["shipping_status"]["id"]),
        (&json!(true), &json!(2))
    );
    assert!(history().await[0].1.contains("shipping_status"));
    let again = agent.found(tool, send).await;
    assert_eq!(
        (&again["changed"], &again["confirm_code"]),
        (&json!(false), &Value::Null)
    );
    assert_eq!(history().await.len(), 1);
    for (sent, why) in [
        (
            json!({ "order_id": "O-1", "shipping_status": 99 }),
            "Status 99 does not exist",
        ),
        (json!({ "order_id": "O-1" }), "shipping_status is required"),
        (json!({ "order_id": "O-9", "shipping_status": 3 }), "Not found."),
    ] {
        assert!(agent.refused(tool, sent).await.contains(why), "{why}");
    }
}

#[laravel::test(app = create)]
async fn a_note_is_added_at_once_and_shown_as_typed(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let note = "Ann <script>alert(1)</script> at 0901234789\u{7}";
    let told = agent
        .found("add_order_note", json!({ "order_id": "O-1", "note": note }))
        .await;
    assert_eq!((&told["applied"], &told["note_length"]), (&json!(true), &json!(43)));
    let lines = history().await;
    assert!(
        lines[0].1.starts_with("[MCP] Ann &lt;script&gt;") && lines[0].0 == "AU-owner",
        "{lines:?}"
    );
    for (sent, why) in [
        (json!({ "order_id": "O-1", "note": " \u{7} " }), "note is required"),
        (json!({ "order_id": "O-1", "note": "x".repeat(1001) }), "at most 1000"),
        (json!({ "order_id": "O-9", "note": "x" }), "Not found."),
    ] {
        assert!(agent.refused("add_order_note", sent).await.contains(why), "{why}");
    }
    assert_eq!(history().await.len(), 1);
    let logged = log().await;
    let first = logged.first().expect("a line").2.to_string();
    assert!(
        first.contains("characters]") && !first.contains("script"),
        "only how long it is: {first}"
    );
}

#[laravel::test(app = create)]
async fn stock_is_received_and_issued_never_below_zero(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let (tool, add) = (
        "adjust_stock",
        json!({ "product_id": "P-1", "delta": 20, "reason": "delivery 12" }),
    );
    let told = agent.found(tool, add.clone()).await;
    let preview = &told["preview"];
    assert_eq!(
        (&preview["sku"], &preview["name"]),
        (&json!("MUG-1"), &json!("Green mug"))
    );
    assert_eq!(
        (&preview["stock_before"], &preview["stock_after"]),
        (&json!(3), &json!(23))
    );
    // Two were sold since: what comes in is the same.
    given!("UPDATE gp247_shop_product SET stock = 1 WHERE id = 'P-1'");
    let done = agent.found(tool, with_code(add, &told)).await;
    assert_eq!((&done["applied"], &done["stock"]), (&json!(true), &json!(21)));
    assert_eq!(
        now!(i64, "SELECT sold::int8 FROM gp247_shop_product WHERE id = 'P-1'"),
        Some(7),
        "no sale"
    );

    let take = json!({ "product_id": "P-1", "delta": "-21" });
    let sent = with_code(take.clone(), &agent.found(tool, take).await);
    given!("UPDATE gp247_shop_product SET stock = 20 WHERE id = 'P-1'");
    assert!(
        agent.refused(tool, sent).await.contains("below zero"),
        "sold in between"
    );
    for (sent, why) in [
        (json!({ "product_id": "P-1", "delta": -21 }), "There are 20 in stock"),
        (json!({ "product_id": "P-1", "delta": 0 }), "cannot be zero"),
        (json!({ "product_id": "P-1", "delta": 1.5 }), "decimal places"),
        (
            json!({ "product_id": "P-1", "delta": 1_000_001 }),
            "-1000000 to 1000000",
        ),
        (json!({ "product_id": "P-2", "delta": 1 }), "comes from its components"),
        (json!({ "product_id": "P-9", "delta": 1 }), "Not found."),
    ] {
        let told = agent.refused(tool, sent).await;
        assert!(told.contains(why), "{why}: {told}");
    }
    assert_eq!(stock().await.as_deref(), Some("20"));
}

#[laravel::test(app = create)]
async fn seo_texts_are_written_at_once_and_visibility_after_the_user_agreed(app: Application) {
    shop().await;
    let agent = writer(&app).await;
    let of = |more: Value| {
        let mut sent = json!({ "type": "product", "id": "P-1", "lang": "en" });
        for (name, value) in more.as_object().expect("fields") {
            sent[name] = value.clone();
        }
        sent
    };
    let own = async || agent.found("get_seo", json!({ "type": "product", "id": "P-1" })).await["own"].clone();
    let done = agent
        .found(
            "update_seo",
            of(json!({ "title": "Mug", "description": "A green mug", "noindex": null })),
        )
        .await;
    assert_eq!(done["applied"], true);

    let hide = of(json!({ "noindex": true, "canonical": "https://shop.example/mug" }));
    let told = agent.found("update_seo", hide.clone()).await;
    assert_eq!(
        (
            &told["preview"]["before"]["noindex"],
            &told["preview"]["after"]["noindex"]
        ),
        (&json!(false), &json!(true))
    );
    assert_eq!(own().await["noindex"], false, "a preview writes nothing");
    agent.found("update_seo", with_code(hide, &told)).await;
    agent.found("update_seo", of(json!({ "description": "" }))).await;
    let now = own().await;
    assert_eq!((&now["noindex"], &now["nofollow"]), (&json!(true), &json!(false)));
    let text = &now["desc"]["en"];
    assert_eq!(
        (&text["title"], &text["description"]),
        (&json!("Mug"), &json!("")),
        "what is not sent stays, a blank clears"
    );
    assert_eq!(text["canonical"], "https://shop.example/mug");

    // Shown with what goes with it, and void once somebody else decided about the page.
    let show = of(json!({ "noindex": false, "title": "Cup" }));
    let told = agent.found("update_seo", show.clone()).await;
    assert_eq!(
        (&told["preview"]["before"]["title"], &told["preview"]["after"]["title"]),
        (&json!("Mug"), &json!("Cup"))
    );
    given!("UPDATE gp247_front_seo_meta SET nofollow = 1 WHERE content_id = 'P-1'");
    assert!(
        agent
            .refused("update_seo", with_code(show, &told))
            .await
            .contains("another change")
    );
    assert_eq!(own().await["noindex"], true);

    for (sent, why) in [
        (of(json!({ "canonical": "javascript:alert(1)" })), "http or https"),
        (of(json!({ "title": "x".repeat(256) })), "at most 255"),
        (of(json!({})), "at least one of"),
        (of(json!({ "title": "x", "lang": "xx" })), "lang must be one of"),
        (json!({ "type": "product", "id": "P-9", "title": "x" }), "Not found."),
        (
            json!({ "type": "order", "id": "O-1", "title": "x" }),
            "type must be one of",
        ),
    ] {
        let told = agent.refused("update_seo", sent).await;
        assert!(told.contains(why), "{why}: {told}");
    }
}
