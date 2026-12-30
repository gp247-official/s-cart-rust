//! Feature-Test: files belong to a store, and the server alone decides which one a request works in.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-lfm-working-dir
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager
// @aidlc-adr ADR-front-admin-store-partitioned-media-paths

mod support;

use gp247_core::admin_shell::application::media_library::target_store;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::infrastructure::handlers::media;
use gp247_core::admin_shell::infrastructure::routes::mount_admin;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::{Next, Request, Response, middleware};
use laravel::testing::prelude::*;
use serde_json::json;
use support::media::{STORE_A, STORE_B, UPLOADS, change, listing, manager, names, png, uploaded};

/// A site running several stores, whose administrators each work in one: here, everybody below `uploads/scoped` works in
/// store A.
struct ScopedMedia;

/// Binds the request to store A, as a multi-store plugin does for an administrator of that store.
#[middleware]
async fn work_in_store_a(mut request: Request, next: Next) -> Response {
    let store = StoreId::parse(STORE_A).expect("store id");
    request.extensions_mut().insert(AdminStore::of_many(store));
    next.run(request).await
}

impl ServiceProvider for ScopedMedia {
    fn config(&self, _config: &mut Config, _env: &Env) {}

    /// The media requests once more, for that administrator.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |_| {},
            |route| {
                route.middleware(work_in_store_a).group(|route| {
                    route.get("/uploads/scoped/list", media::list);
                    route.post("/uploads/scoped/file", media::store);
                    route.post("/uploads/scoped/file/rename", media::rename);
                    route.post("/uploads/scoped/file/delete", media::destroy);
                });
            },
        );
    }
}

/// Test application of such a site.
fn with_scoped_media() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ScopedMedia);
        })
        .create()
}

/// An administrator of one store neither sees nor changes the files of another one, whatever store the request names.
#[laravel::test(app = with_scoped_media)]
async fn an_administrator_of_one_store_never_reaches_another_store(app: Application) {
    let (admin, disk) = manager().await;
    support::insert_store(STORE_A, "store-a", "a.example.test").await;
    support::insert_store(STORE_B, "store-b", "b.example.test").await;
    let foreign = format!("content/{STORE_B}/private.png");
    disk.put(&foreign, png()).await.unwrap();
    disk.put("content/shared.png", png()).await.unwrap();
    disk.put(&format!("content/{STORE_A}/own.png"), png()).await.unwrap();

    for asked in [STORE_B, "1", ""] {
        let shown = app
            .get(format!("{UPLOADS}/scoped/list?category=content&store={asked}"))
            .acting_as(&admin)
            .header("accept", "application/json")
            .await;
        shown.assert_ok();
        assert_eq!(
            names(&serde_json::from_str(&shown.text()).unwrap()),
            ["own.png"],
            "{asked}"
        );
        for name in ["private.png", "shared.png"] {
            let fields = json!({ "category": "content", "store": asked, "name": name, "new_name": "mine" });
            for action in ["scoped/file/delete", "scoped/file/rename"] {
                change(&app, &admin, action, fields.clone()).await.assert_not_found();
            }
        }
    }
    disk.assert_exists(&foreign).await;
    disk.assert_exists("content/shared.png").await;
}

/// Which folder a request works in, as S-Cart PHP decides it.
#[laravel::test(app = support::create)]
async fn the_store_of_a_request_is_settled_by_the_server(_app: Application) {
    assert_test_database().await;
    support::insert_store(STORE_A, "store-a", "a.example.test").await;
    support::insert_store(STORE_B, "store-b", "b.example.test").await;
    let id = |text: &str| StoreId::parse(text).unwrap();
    let root = AdminStore::root();
    let of_a = AdminStore::of_many(id(STORE_A));

    let settled = async |scope: &AdminStore, asked: Option<&str>| target_store(scope, asked).await.unwrap();
    // An administrator of one store always works in that store.
    for asked in [None, Some(""), Some(STORE_B), Some("1"), Some("../../etc")] {
        assert_eq!(settled(&of_a, asked).await, Some(id(STORE_A)), "{asked:?}");
    }
    // One of the root store works in the store of the record, or in the shared part.
    assert_eq!(settled(&root, Some(STORE_B)).await, Some(id(STORE_B)));
    for asked in [None, Some(" "), Some("1"), Some("0")] {
        assert_eq!(settled(&root, asked).await, Some(StoreId::root()), "{asked:?}");
    }
    // A store that does not exist is refused, not replaced by another folder.
    for asked in ["STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0X", "STO-DOES-NOT-EXIST", "../../etc"] {
        assert_eq!(settled(&root, Some(asked)).await, None, "{asked}");
    }
}

/// An upload for a record of a store goes into that store's folder.
#[laravel::test(app = support::create)]
async fn an_upload_goes_into_the_folder_of_the_records_store(app: Application) {
    let (admin, _disk) = manager().await;
    support::insert_store(STORE_A, "store-a", "a.example.test").await;
    let own = uploaded(&app, &admin, &[("category", "content"), ("store", STORE_A)], "a.png").await;
    assert!(
        own["url"]
            .as_str()
            .unwrap()
            .starts_with(&format!("/data/content/{STORE_A}/a-"))
    );
    let shared = uploaded(&app, &admin, &[("category", "content")], "b.png").await;
    assert!(shared["url"].as_str().unwrap().starts_with("/data/content/b-"));

    let of_store = listing(&app, &admin, &format!("category=content&store={STORE_A}")).await;
    assert_eq!(names(&of_store), [own["name"].as_str().unwrap()]);
    let of_root = listing(&app, &admin, "category=content").await;
    assert_eq!(names(&of_root), [shared["name"].as_str().unwrap()]);
    assert_eq!(
        of_root["listing"]["folders"],
        json!([]),
        "store folders are not shown in the shared part"
    );
}

/// Naming another store's folder as a folder, a file or an unknown store reaches nothing.
#[laravel::test(app = support::create)]
async fn another_stores_files_cannot_be_reached_through_a_path(app: Application) {
    let (admin, disk) = manager().await;
    support::insert_store(STORE_A, "store-a", "a.example.test").await;
    support::insert_store(STORE_B, "store-b", "b.example.test").await;
    let foreign = format!("content/{STORE_B}/private.png");
    disk.put(&foreign, png()).await.unwrap();
    for (store, folder) in [
        ("", STORE_B.to_string()),
        (STORE_A, format!("../{STORE_B}")),
        (STORE_A, STORE_B.to_string()),
        ("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0X", String::new()),
        ("../../etc", String::new()),
    ] {
        let query = support::media::escaped(&folder);
        let asked = support::media::escaped(store);
        app.get(format!("{UPLOADS}/list?category=content&store={asked}&folder={query}"))
            .acting_as(&admin)
            .header("accept", "application/json")
            .await
            .assert_not_found();
        let fields = json!({
            "category": "content", "store": store, "folder": folder, "name": "private.png", "new_name": "mine"
        });
        for action in ["file/delete", "file/rename"] {
            change(&app, &admin, action, fields.clone()).await.assert_not_found();
        }
    }
    // Not even a folder that only differs in case, which some disks take for the same one.
    change(
        &app,
        &admin,
        "folder",
        json!({ "category": "content", "name": STORE_B }),
    )
    .await
    .assert_invalid(&["name"]);
    disk.assert_exists(&foreign).await;
}
