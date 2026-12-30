//! Unit tests of the custom field rules.

use super::*;

/// A definition of `option` with the choices `a`, `b`, `c`.
fn definition(option: FieldOption, required: bool) -> Definition {
    Definition {
        id: "CF-1".into(),
        entity: "gp247_shop_product".into(),
        code: "extra".into(),
        name: "Extra".into(),
        required,
        option,
        choices: parse_choices(r#"{"a":"A","b":"B","c":"C"}"#).expect("choices"),
    }
}

/// One submitted text.
fn one(value: &str) -> Submitted {
    Submitted::One(value.into())
}

#[test]
fn every_kind_has_a_stored_name_and_a_blank_kind_is_text() {
    for option in FieldOption::ALL {
        assert_eq!(FieldOption::parse(option.as_str()), Some(option));
    }
    assert_eq!(FieldOption::parse(""), Some(FieldOption::Text));
    assert_eq!(FieldOption::parse("html"), None);
    assert!(FieldOption::Radio.has_choices() && !FieldOption::Url.has_choices());
}

#[test]
fn choices_keep_the_typed_order_and_refuse_blank_or_repeated_values() {
    let choices = parse_choices(r#"{"z":"Zed","a":"Ay"}"#).expect("choices");
    assert_eq!(choices[0].value, "z");
    assert_eq!(choices[1].label, "Ay");
    assert_eq!(parse_choices("{}"), Err(ChoiceProblem::Empty));
    assert_eq!(parse_choices(r#"{" ":"x"}"#), Err(ChoiceProblem::BlankValue));
    assert_eq!(parse_choices(r#"{"a":"x","a":"y"}"#), Err(ChoiceProblem::Duplicate));
    assert_eq!(parse_choices("[1,2]"), Err(ChoiceProblem::NotAList));
}

#[test]
fn codes_are_slugged_and_cut() {
    assert_eq!(normalize_code("  Ghi chú thêm "), "ghi-chu-them");
    assert_eq!(normalize_code(&"x".repeat(120)).len(), CODE_MAX);
}

#[test]
fn a_blank_value_passes_unless_required() {
    assert_eq!(check(&definition(FieldOption::Text, false), None), Ok(String::new()));
    assert_eq!(
        check(&definition(FieldOption::Text, true), Some(&one("  "))),
        Err(ValueRule::Required)
    );
    assert_eq!(
        check(&definition(FieldOption::Checkbox, true), None),
        Err(ValueRule::Required)
    );
}

#[test]
fn text_is_stored_as_typed() {
    let stored = check(&definition(FieldOption::Textarea, false), Some(&one(" a<b & c ")));
    assert_eq!(stored, Ok("a<b & c".to_string()));
}

#[test]
fn values_are_checked_by_kind() {
    let cases = [
        (FieldOption::Number, "12.5", true),
        (FieldOption::Number, "twelve", false),
        (FieldOption::Date, "2026-02-28", true),
        (FieldOption::Date, "2026-02-30", false),
        (FieldOption::Month, "2026-12", true),
        (FieldOption::Month, "2026-13", false),
        (FieldOption::Week, "2026-W05", true),
        (FieldOption::Week, "2026-W60", false),
        (FieldOption::Time, "09:30", true),
        (FieldOption::Time, "23:59:59", true),
        (FieldOption::Time, "24:00", false),
        (FieldOption::Email, "owner@example.test", true),
        (FieldOption::Email, "owner", false),
        (FieldOption::Url, "https://example.test/a?b", true),
        (FieldOption::Url, "javascript:alert(1)", false),
        (FieldOption::Color, "#a1B2c3", true),
        (FieldOption::Color, "red", false),
        (FieldOption::Select, "b", true),
        (FieldOption::Radio, "d", false),
    ];
    for (option, raw, accepted) in cases {
        let result = check(&definition(option, false), Some(&one(raw)));
        assert_eq!(result.is_ok(), accepted, "{option:?} {raw}: {result:?}");
    }
}

#[test]
fn checkboxes_store_known_choices_joined_in_choice_order() {
    let field = definition(FieldOption::Checkbox, false);
    let ticked = Submitted::Many(vec!["c".into(), "a".into(), "c".into()]);
    assert_eq!(check(&field, Some(&ticked)), Ok("a,c".to_string()));
    let flood = Submitted::Many(vec!["a".to_string(); field.choices.len() + 1]);
    assert_eq!(
        check(&field, Some(&flood)),
        Err(ValueRule::NotAChoice),
        "more ticks than choices"
    );
    let unknown = Submitted::Many(vec!["a,b".into()]);
    assert_eq!(check(&field, Some(&unknown)), Err(ValueRule::NotAChoice));
    assert_eq!(check(&field, Some(&one("a"))), Err(ValueRule::NotAChoice));
    assert_eq!(check(&field, Some(&one(""))), Ok(String::new()));
}

#[test]
fn a_definition_names_a_registered_entity_and_a_valid_choice_list() {
    let input = DefinitionInput {
        entity: "gp247_shop_product".into(),
        code: "Màu Sắc".into(),
        name: "Colour".into(),
        option: "radio".into(),
        default: r#"{"red":"Red","blue":"Blue"}"#.into(),
        required: true,
        status: true,
    };
    let draft = review_definition(&input, &["gp247_shop_product"]).expect("accepted");
    assert_eq!(draft.code, "mau-sac");
    assert_eq!(draft.option, FieldOption::Radio);

    let plain = DefinitionInput {
        option: "text".into(),
        default: "unused".into(),
        ..input.clone()
    };
    assert_eq!(
        review_definition(&plain, &["gp247_shop_product"])
            .expect("accepted")
            .default,
        ""
    );

    let comma = DefinitionInput {
        default: r#"{"a,b":"Both"}"#.into(),
        ..input.clone()
    };
    assert!(
        review_definition(&comma, &["gp247_shop_product"]).is_ok(),
        "one choice: nothing is joined"
    );
    let ticked = DefinitionInput {
        option: "checkbox".into(),
        ..comma
    };
    assert_eq!(
        review_definition(&ticked, &["gp247_shop_product"]).expect_err("refused"),
        [("default", "admin.custom_field.rule_choice_comma")],
        "ticked values are stored joined by commas"
    );

    let broken = DefinitionInput {
        entity: "gp247_admin_user".into(),
        code: "  ".into(),
        name: String::new(),
        option: "html".into(),
        ..input
    };
    let problems = review_definition(&broken, &["gp247_shop_product"]).expect_err("refused");
    let fields: Vec<&str> = problems.iter().map(|(field, _)| *field).collect();
    assert_eq!(fields, ["type", "code", "name", "option"]);
}
