//! Unit tests of the slot registry (kept apart so `registry.rs` stays under the file size limit).
use super::*;

fn builder() -> RegistryBuilder {
    let mut builder = RegistryBuilder::default();
    builder
        .routes(["", "config", "config/*", "server-info"])
        .public_routes(["auth/*"]);
    builder
}

fn errors(builder: RegistryBuilder) -> Vec<RegistryError> {
    builder.lock().unwrap_err()
}

#[test]
fn gp247_crates_are_kept_in_server_info_order_and_bad_or_repeated_ones_are_refused() {
    let mut ok = builder();
    ok.package(Gp247Package::new("gp247-shop", "1.1.0"))
        .package(Gp247Package::new("gp247-core", "1.2.0"));
    let registry = ok.lock().unwrap();
    let names: Vec<&str> = registry.packages().iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["gp247-core", "gp247-shop"]);

    let mut bad = builder();
    bad.package(Gp247Package::new("gp247-core", "1.2.0"))
        .package(Gp247Package::new("gp247-core", "1.2.0"))
        .package(Gp247Package::new("s-cart", "1.0.0"));
    assert_eq!(
        errors(bad),
        vec![
            RegistryError::Duplicate {
                kind: SlotKind::Package,
                key: "gp247-core".into()
            },
            RegistryError::InvalidPackage {
                name: "s-cart".into(),
                version: "1.0.0".into()
            },
        ]
    );
}

#[test]
fn entries_are_sorted_by_order_then_key() {
    let mut builder = builder();
    builder
        .menu(MenuItem::group("system", "admin.menu.system").order(90))
        .menu(
            MenuItem::link("config", "admin.menu.config", "/config/")
                .parent("system")
                .order(1),
        )
        .menu(
            MenuItem::link("info", "admin.menu.info", "server-info")
                .parent("system")
                .order(1),
        )
        .menu(MenuItem::link("dashboard", "admin.menu.dashboard", "").icon("home"));
    let registry = builder.lock().unwrap();
    let keys: Vec<&str> = registry.menu().iter().map(|m| m.key.as_str()).collect();
    assert_eq!(keys, ["dashboard", "config", "info", "system"]);
    assert_eq!(registry.menu()[1].path.as_deref(), Some("config"));
}

#[test]
fn duplicated_keys_stop_the_lock() {
    let mut builder = builder();
    builder
        .config_tab(ConfigTab::new("general", "admin.config.general", "config/general"))
        .config_tab(ConfigTab::new("general", "admin.config.other", "config/other"));
    assert_eq!(
        errors(builder),
        [RegistryError::Duplicate {
            kind: SlotKind::ConfigTab,
            key: "general".into()
        }]
    );
}

#[test]
fn entries_pointing_at_undeclared_paths_stop_the_lock() {
    let mut builder = builder();
    builder.menu(MenuItem::link("orders", "shop.menu.orders", "orders"));
    assert_eq!(
        errors(builder),
        [RegistryError::UndeclaredPath {
            kind: SlotKind::Menu,
            key: "orders".into(),
            path: "orders".into()
        }]
    );
}

#[test]
fn menus_have_two_levels_with_existing_groups() {
    let mut builder = builder();
    builder
        .menu(MenuItem::group("system", "x"))
        .menu(MenuItem::group("inner", "x").parent("system"))
        .menu(MenuItem::link("a", "x", "config").parent("missing"))
        .menu(MenuItem::link("b", "x", "server-info").parent("a"));
    let found = errors(builder);
    assert!(found.contains(&RegistryError::NestedGroup("inner".into())));
    assert!(found.contains(&RegistryError::InvalidParent {
        key: "a".into(),
        parent: "missing".into()
    }));
    assert!(found.contains(&RegistryError::InvalidParent {
        key: "b".into(),
        parent: "a".into()
    }));
}

#[test]
fn widgets_need_a_crate_component_and_a_grid_width() {
    let mut builder = builder();
    builder
        .dashboard_widget(Widget::new("orders", "OrdersWidget", "config").width(4))
        .dashboard_widget(Widget::new("wide", "core::Wide", "config").width(13))
        .header_widget(Widget::new("bell", "core::Bell", "config"));
    assert_eq!(
        errors(builder),
        [
            RegistryError::InvalidComponent {
                kind: SlotKind::DashboardWidget,
                key: "orders".into(),
                name: "OrdersWidget".into()
            },
            RegistryError::InvalidWidth {
                key: "wide".into(),
                width: 13
            }
        ]
    );
}

#[test]
fn malformed_keys_and_route_patterns_are_reported_together() {
    let mut builder = builder();
    builder.routes(["*"]).menu(MenuItem::link("Bad Key", "x", "config"));
    let found = errors(builder);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(matches!(
        found[0],
        RegistryError::InvalidPath {
            kind: SlotKind::Route,
            ..
        }
    ));
    assert!(matches!(
        found[1],
        RegistryError::InvalidKey {
            kind: SlotKind::Menu,
            ..
        }
    ));
    assert!(found[1].to_string().contains("Bad Key"));
}

#[test]
fn declared_and_public_paths_are_answered_by_the_locked_registry() {
    let registry = builder().lock().unwrap();
    let path = |raw| AdminPath::parse(raw).unwrap();
    assert!(registry.declares(&path("config/general")));
    assert!(registry.declares(&path("")));
    assert!(!registry.declares(&path("orders")));
    assert!(registry.is_public(&path("auth/login")));
    assert!(!registry.is_public(&path("config")));
}

#[test]
fn password_audiences_are_found_by_key() {
    let mut builder = builder();
    builder.password_audience(PasswordAudience {
        key: "admin".into(),
        label: "admin.password_policy.admin".into(),
        defaults: PasswordPolicy::new(12, 64).unwrap(),
        order: 0,
    });
    let registry = builder.lock().unwrap();
    assert_eq!(registry.password_audience("admin").unwrap().defaults.min(), 12);
    assert!(registry.password_audience("customer").is_none());
    assert_eq!(registry.password_audiences().len(), 1);
}

#[test]
fn component_names_name_a_crate_and_a_component() {
    assert!(is_component_name("core::Dashboard"));
    assert!(is_component_name("shop::widgets/Orders"));
    for bad in [
        "Dashboard",
        "::Dashboard",
        "core::",
        "core::../x",
        "co re::X",
        "core::a//b",
    ] {
        assert!(!is_component_name(bad), "{bad}");
    }
}

#[test]
fn configuration_forms_are_checked_when_locking() {
    use crate::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection};
    let form = |key: &str, field: &str| {
        ConfigFormSpec::new(key, "t", "code")
            .section(ConfigSection::new("main", "t").field(ConfigField::text(field, "l")))
    };
    let mut builder = RegistryBuilder::default();
    builder.config_form(form("general", "ADMIN_NAME"));
    builder.config_form(form("email", "smtp_host"));
    let registry = builder.lock().expect("valid forms");
    let keys: Vec<_> = registry.config_forms().iter().map(|f| f.key.as_str()).collect();
    assert_eq!(keys, ["email", "general"]);
    assert!(registry.config_form("general").is_some());
    assert!(registry.config_form("missing").is_none());

    let mut builder = RegistryBuilder::default();
    builder.config_form(form("general", "ADMIN_NAME"));
    builder.config_form(form("general", "bad key"));
    let errors = builder.lock().unwrap_err();
    assert!(errors.contains(&RegistryError::Duplicate {
        kind: SlotKind::ConfigForm,
        key: "general".into(),
    }));
    assert!(errors
        .iter()
        .any(|e| matches!(e, RegistryError::InvalidConfigForm { key, problem } if key == "general" && problem.contains("bad key"))));
}

#[test]
fn the_custom_form_key_is_reserved_for_the_custom_config_screen() {
    use crate::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection};
    let mut builder = RegistryBuilder::default();
    builder.config_form(
        ConfigFormSpec::new("custom", "t", "code")
            .section(ConfigSection::new("main", "t").field(ConfigField::text("ADMIN_NAME", "l"))),
    );
    let errors = builder.lock().unwrap_err();
    assert!(errors
        .iter()
        .any(|e| matches!(e, RegistryError::InvalidConfigForm { key, problem } if key == "custom" && problem.contains("reserved"))));
}

#[test]
fn declared_routes_carry_their_permission_flags() {
    use super::super::route_rule::{PickerDisplay, RouteRule};
    let mut flagged = builder();
    flagged
        .route(RouteRule::new("system_alerts").administrator_only())
        .route(RouteRule::new("auth/logout").always_allow())
        .route(RouteRule::new("media/*").picker(PickerDisplay::WildcardOnly));
    let registry = flagged.lock().unwrap();
    let flags = |path: &str| registry.route_flags(&AdminPath::parse(path).unwrap());
    assert!(flags("system_alerts").unwrap().administrator_only);
    assert!(flags("auth/logout").unwrap().always_allow);
    assert_eq!(flags("media/upload").unwrap().picker, PickerDisplay::WildcardOnly);
    assert_eq!(flags("config/general"), Some(RouteFlags::default()));
    assert_eq!(flags("nowhere"), None);
    assert_eq!(registry.declared_routes().len(), 7);
}

#[test]
fn overlapping_routes_with_different_flags_and_contradictory_flags_are_refused() {
    use super::super::route_rule::RouteRule;
    let mut bad = builder();
    bad.route(RouteRule::new("config/open").always_allow())
        .route(RouteRule::new("x").always_allow().administrator_only())
        .route(RouteRule::new("server-info"));
    assert_eq!(
        errors(bad),
        vec![
            RegistryError::ContradictoryRouteFlags("x".into()),
            RegistryError::ConflictingRouteFlags {
                first: "config/*".into(),
                second: "config/open".into(),
            },
        ]
    );
}

#[test]
fn a_screen_inside_an_open_group_may_be_closed_to_all_but_administrators() {
    use super::super::route_rule::RouteRule;
    let mut closed = builder();
    closed
        .route(RouteRule::new("config/secret").administrator_only())
        .route(RouteRule::new("config/secret/*").administrator_only());
    let registry = closed.lock().unwrap();
    let only = |path: &str| {
        registry
            .route_flags(&AdminPath::parse(path).unwrap())
            .unwrap()
            .administrator_only
    };
    assert!(only("config/secret") && only("config/secret/test"));
    assert!(!only("config/general") && !only("config/secrets"));

    let mut opened = builder();
    opened
        .route(RouteRule::new("vault/*").administrator_only())
        .route(RouteRule::new("vault/door"));
    assert_eq!(
        errors(opened),
        vec![RegistryError::ConflictingRouteFlags {
            first: "vault/*".into(),
            second: "vault/door".into(),
        }],
        "a closed group has no open door"
    );
}

#[test]
fn label_groups_are_kept_once_and_malformed_ones_stop_the_lock() {
    let mut ok = builder();
    ok.translation_prefix("product.")
        .translation_prefix("plugin.")
        .translation_prefix("product.")
        .translation_prefix("admin.");
    let registry = ok.lock().unwrap();
    assert_eq!(registry.translation_prefixes(), ["plugin.", "product."]);

    let mut bad = builder();
    bad.translation_prefix("product")
        .translation_prefix("")
        .translation_prefix("plugin.manager.")
        .translation_prefix("Cart.");
    assert_eq!(
        errors(bad),
        ["product", "", "plugin.manager.", "Cart."]
            .into_iter()
            .map(|key| RegistryError::InvalidKey {
                kind: SlotKind::TranslationPrefix,
                key: key.into()
            })
            .collect::<Vec<_>>()
    );
}

#[test]
fn media_categories_are_sorted_and_need_a_folder_name_of_their_own() {
    let mut builder = RegistryBuilder::default();
    builder
        .media_category(MediaCategory::images("page", "admin.media.category.page").order(20))
        .media_category(MediaCategory::documents("file", "admin.media.category.file").order(10));
    let registry = builder.lock().expect("valid categories");
    let keys: Vec<_> = registry.media_categories().iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, ["file", "page"]);
    assert!(registry.media_category("page").is_some() && registry.media_category("nope").is_none());

    let mut broken = RegistryBuilder::default();
    for key in ["../etc", "page", "page"] {
        broken.media_category(MediaCategory::images(key, "x"));
    }
    let errors = broken.lock().unwrap_err();
    assert!(
        errors.contains(&RegistryError::InvalidMediaCategory("../etc".into())),
        "{errors:?}"
    );
    assert!(
        errors.contains(&RegistryError::Duplicate {
            kind: SlotKind::MediaCategory,
            key: "page".into()
        }),
        "{errors:?}"
    );
}
