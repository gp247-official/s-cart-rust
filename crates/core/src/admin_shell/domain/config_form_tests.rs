//! Unit tests of the configuration form spec.

use super::*;

/// A form with one field of every kind, the secret locked when `lock` is set.
fn spec() -> ConfigFormSpec {
    ConfigFormSpec::new("email", "admin.cfg_email", "email_action")
        .section(
            ConfigSection::new("mode", "admin.email.mode")
                .field(ConfigField::bool("smtp_mode", "m").global().code("env_mail"))
                .field(ConfigField::bool("email_action_mode", "a").default_value("1")),
        )
        .section(
            ConfigSection::new("smtp", "admin.email.smtp")
                .code("smtp_config")
                .field(ConfigField::text("smtp_host", "h").verbatim())
                .field(ConfigField::new(
                    "smtp_port",
                    "p",
                    FieldKind::Number { min: 1, max: 65535 },
                ))
                .field(ConfigField::new(
                    "smtp_security",
                    "s",
                    FieldKind::Select(vec![SelectOption::new("", "none"), SelectOption::new("tls", "tls")]),
                ))
                .field(ConfigField::new("smtp_from", "f", FieldKind::Email).verbatim())
                .field(ConfigField::text("smtp_name", "n"))
                .field(ConfigField::new("smtp_password", "pw", FieldKind::Secret)),
        )
}

/// Submitted values from pairs.
fn submit(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn a_well_formed_spec_has_no_problem() {
    assert!(spec().problems().is_empty(), "{:?}", spec().problems());
}

#[test]
fn duplicate_or_malformed_keys_and_impossible_fields_are_reported() {
    let broken = ConfigFormSpec::new("x", "t", "")
        .section(
            ConfigSection::new("Bad Id", "t")
                .field(ConfigField::text("dup", "a"))
                .field(ConfigField::text("dup", "b"))
                .field(ConfigField::text("has space", "c"))
                .field(ConfigField::new("n", "n", FieldKind::Number { min: 5, max: 1 }))
                .field(ConfigField::new("s", "s", FieldKind::Select(Vec::new())))
                .field(ConfigField::new("pw", "pw", FieldKind::Secret).default_value("x"))
                .field(ConfigField::bool("b", "b").default_value("maybe"))
                .field(ConfigField::bool("c", "c").code("")),
        )
        .section(ConfigSection::new("empty", "t").code(""))
        .lock(
            "ghost",
            ConfigLock {
                value: None,
                reason: "r".into(),
                url: None,
            },
        );
    let problems = broken.problems();
    for expected in [
        "section `Bad Id`",
        "section `empty` has no field",
        "section `empty`: code must be",
        "field `dup` appears twice",
        "`has space`",
        "min 5 above max 1",
        "`s` has no option",
        "`pw` cannot have a default",
        "`b` has a default",
        "lock on `ghost`",
        "field `c`: code must be",
        "code must be",
    ] {
        assert!(
            problems.iter().any(|p| p.contains(expected)),
            "{expected} in {problems:?}"
        );
    }
}

#[test]
fn values_are_kept_exactly_as_typed() {
    let changes = spec()
        .review(
            &submit(&[("smtp_host", "  mail.example.com "), ("smtp_password", "p&ss\"<word>")]),
            &[],
        )
        .unwrap();
    assert_eq!(
        changes,
        vec![
            Change {
                key: "smtp_host".into(),
                scope: FieldScope::Store,
                secret: false,
                value: NewValue::Set("  mail.example.com ".into()),
            },
            Change {
                key: "smtp_password".into(),
                scope: FieldScope::Store,
                secret: true,
                value: NewValue::Set("p&ss\"<word>".into()),
            },
        ]
    );
}

#[test]
fn a_blank_secret_keeps_the_stored_one_and_clearing_empties_it() {
    let keep = spec().review(&submit(&[("smtp_password", "")]), &[]).unwrap();
    assert!(keep.is_empty());
    let clear = spec()
        .review(&submit(&[("smtp_password", "ignored")]), &["smtp_password".into()])
        .unwrap();
    assert_eq!(clear[0].value, NewValue::Clear);
    let not_a_secret = spec().review(&submit(&[]), &["smtp_host".into()]).unwrap();
    assert!(not_a_secret.is_empty(), "only secrets can be cleared");
}

#[test]
fn switches_are_stored_as_one_or_zero_and_global_fields_say_so() {
    let changes = spec()
        .review(&submit(&[("smtp_mode", "on"), ("email_action_mode", "")]), &[])
        .unwrap();
    assert_eq!(changes[0].value, NewValue::Set("1".into()));
    assert_eq!(changes[0].scope, FieldScope::Global);
    assert_eq!(changes[1].value, NewValue::Set("0".into()));
}

#[test]
fn every_wrong_field_is_reported_and_nothing_is_accepted() {
    let problems = spec()
        .review(
            &submit(&[
                ("smtp_port", "70000"),
                ("smtp_security", "starttls"),
                ("smtp_from", "not mail"),
                ("smtp_mode", "maybe"),
                ("smtp_host", &"h".repeat(DEFAULT_TEXT_MAX + 1)),
            ]),
            &[],
        )
        .unwrap_err();
    let rules: Vec<_> = problems.iter().map(|p| (p.key.as_str(), p.rule)).collect();
    assert_eq!(
        rules,
        vec![
            ("smtp_mode", FieldRule::NotABool),
            ("smtp_host", FieldRule::TooLong { max: DEFAULT_TEXT_MAX }),
            ("smtp_port", FieldRule::OutOfRange { min: 1, max: 65535 }),
            ("smtp_security", FieldRule::NotAnOption),
            ("smtp_from", FieldRule::NotAnEmail),
        ]
    );
    let not_a_number = spec().review(&submit(&[("smtp_port", "25a")]), &[]).unwrap_err();
    assert_eq!(not_a_number[0].rule, FieldRule::NotANumber);
}

#[test]
fn line_breaks_are_refused_in_single_line_fields_but_kept_in_text_areas() {
    let problems = spec()
        .review(
            &submit(&[
                ("smtp_name", "Shop\r\nBcc: x@example.test"),
                ("smtp_host", "mail\n.example.com"),
                ("smtp_from", "a@example.test\r\n"),
            ]),
            &[],
        )
        .unwrap_err();
    assert!(
        problems.iter().all(|p| p.rule == FieldRule::ControlCharacter),
        "{problems:?}"
    );
    assert_eq!(problems.len(), 3);
    assert!(spec().review(&submit(&[("smtp_name", "Shop\tOne")]), &[]).is_ok());

    let notes = ConfigFormSpec::new("notes", "t", "code").section(
        ConfigSection::new("main", "t").field(ConfigField::new("note", "n", FieldKind::Textarea { max: 100 })),
    );
    let changes = notes.review(&submit(&[("note", "line one\r\nline two")]), &[]).unwrap();
    assert_eq!(changes[0].value, NewValue::Set("line one\r\nline two".into()));
}

#[test]
fn blank_numbers_and_addresses_are_allowed() {
    let changes = spec()
        .review(&submit(&[("smtp_port", ""), ("smtp_from", "")]), &[])
        .unwrap();
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().all(|c| c.value == NewValue::Set(String::new())));
}

#[test]
fn locked_and_unknown_keys_are_never_written() {
    let locked = spec().lock(
        "smtp_host",
        ConfigLock {
            value: Some("relay.internal".into()),
            reason: "admin.locked".into(),
            url: None,
        },
    );
    let changes = locked
        .review(&submit(&[("smtp_host", "evil"), ("ADMIN_NAME", "x")]), &[])
        .unwrap();
    assert!(changes.is_empty());
}

#[test]
fn config_keys_are_short_ascii_identifiers() {
    assert!(is_config_key("ADMIN_NAME"));
    assert!(is_config_key("smtp.port-2"));
    assert!(!is_config_key(""));
    assert!(!is_config_key("with space"));
    assert!(!is_config_key(&"k".repeat(51)));
    assert!(!is_config_key("khóa"));
}

#[test]
fn text_that_is_not_verbatim_is_normalised_like_stored_text() {
    let changes = spec()
        .review(&submit(&[("smtp_name", "  Shop\u{0}  <b>A</b> ")]), &[])
        .unwrap();
    assert_eq!(changes[0].value, NewValue::Set("Shop  <b>A</b>".into()));
}

#[test]
fn rows_take_the_code_of_their_block_or_the_form() {
    let form = spec();
    assert_eq!(form.code_of("smtp_host"), "smtp_config");
    assert_eq!(form.code_of("smtp_mode"), "env_mail");
    assert_eq!(form.code_of("email_action_mode"), "email_action");
    assert_eq!(form.code_of("missing"), "email_action");
}

/// A checklist of the pages a captcha guards.
fn checklist() -> ConfigField {
    ConfigField::new(
        "captcha_page",
        "p",
        FieldKind::Checklist(vec![
            SelectOption::new("register", "r"),
            SelectOption::new("checkout", "c"),
            SelectOption::new("contact", "t"),
        ]),
    )
    .default_value("[]")
}

/// A one-field form around `field`.
fn single(field: ConfigField) -> ConfigFormSpec {
    ConfigFormSpec::new("one", "t", "code").section(ConfigSection::new("main", "t").field(field))
}

#[test]
fn a_checklist_is_stored_as_a_json_list_in_option_order() {
    let form = single(checklist());
    let changes = form
        .review(&submit(&[("captcha_page", r#"["contact","register","contact"]"#)]), &[])
        .expect("known choices are accepted");
    assert_eq!(changes[0].value, NewValue::Set(r#"["register","contact"]"#.to_string()));
    let empty = form
        .review(&submit(&[("captcha_page", "")]), &[])
        .expect("nothing chosen");
    assert_eq!(empty[0].value, NewValue::Set("[]".to_string()));
}

#[test]
fn a_checklist_refuses_unknown_choices_and_malformed_lists() {
    let form = single(checklist());
    for raw in [r#"["admin"]"#, "register", r#"{"a":1}"#, "[1]"] {
        let problems = form
            .review(&submit(&[("captcha_page", raw)]), &[])
            .expect_err("refused");
        assert_eq!(problems[0].rule, FieldRule::NotAnOption, "{raw}");
    }
    let no_option = single(ConfigField::new("x", "x", FieldKind::Checklist(Vec::new())));
    assert!(!no_option.problems().is_empty());
}

#[test]
fn a_layered_field_reports_its_scope_and_cannot_be_a_secret() {
    let form = single(ConfigField::bool("customer_phone", "p").layered());
    assert!(form.problems().is_empty());
    let changes = form.review(&submit(&[("customer_phone", "1")]), &[]).expect("accepted");
    assert_eq!(changes[0].scope, FieldScope::Layered);
    let secret = single(ConfigField::new("k", "k", FieldKind::Secret).layered());
    assert!(!secret.problems().is_empty());
}
