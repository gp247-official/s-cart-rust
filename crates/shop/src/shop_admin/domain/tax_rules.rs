//! Rules of the tax screen (US-SADM-005, ADR-shop-admin-customers-config-php-deviations C10): a name and a rate in
//! percent with up to four decimals (`numeric(8,4)`, 8.375 % allowed), never negative.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-adr ADR-shop-admin-customers-config-php-deviations

use gp247_core::kernel::round_half_away;
use laravel::numeric::Decimal;

use super::problems::{CatalogProblem, CatalogRule, Problems, required_text};

/// Longest tax name.
pub const NAME_MAX: usize = 255;
/// Highest rate `numeric(8,4)` holds.
pub const RATE_MAX: &str = "9999.9999";
/// Decimal places kept.
const RATE_PLACES: u32 = 4;

/// A tax as the form submits it.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaxInput {
    /// Name.
    pub name: String,
    /// Rate in percent.
    pub value: String,
}

/// A tax checked against the field rules.
#[derive(Debug, Clone, PartialEq)]
pub struct TaxFields {
    /// Name.
    pub name: String,
    /// Rate in percent, four places.
    pub value: Decimal,
}

/// Checks a tax.
///
/// # Errors
///
/// Every refused field.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub fn review(input: &TaxInput) -> Result<TaxFields, Vec<CatalogProblem>> {
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let value = problems.take("value", rate(&input.value));
    match (name, value) {
        (Some(name), Some(value)) if problems.is_empty() => Ok(TaxFields { name, value }),
        _ => Err(problems.into_vec()),
    }
}

/// A rate `0 ≤ v ≤ 9999.9999`, rounded to four places.
fn rate(raw: &str) -> Result<Decimal, CatalogRule> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(CatalogRule::Required);
    }
    let value = raw.parse::<Decimal>().map_err(|_| CatalogRule::NotNumber)?;
    if value < Decimal::from(0) {
        return Err(CatalogRule::BelowMinimum { min: "0".into() });
    }
    let value = round_half_away(&value, RATE_PLACES);
    if value > RATE_MAX.parse::<Decimal>().map_err(|_| CatalogRule::TooLarge)? {
        return Err(CatalogRule::TooLarge);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tax named VAT at `value`.
    fn input(value: &str) -> TaxInput {
        TaxInput {
            name: "VAT".into(),
            value: value.into(),
        }
    }

    #[test]
    fn fractional_rates_keep_four_places() {
        assert_eq!(
            review(&input("8.375")).expect("ok").value,
            "8.375".parse::<Decimal>().expect("d")
        );
        assert_eq!(
            review(&input("8.37555")).expect("ok").value,
            "8.3756".parse::<Decimal>().expect("d")
        );
        assert_eq!(review(&input("0")).expect("ok").value, Decimal::from(0));
    }

    #[test]
    fn rates_are_never_negative_nor_beyond_the_column() {
        for (raw, rule) in [
            ("-1", CatalogRule::BelowMinimum { min: "0".into() }),
            ("10000", CatalogRule::TooLarge),
            ("ten", CatalogRule::NotNumber),
            ("", CatalogRule::Required),
        ] {
            let problems = review(&input(raw)).expect_err("refused");
            assert_eq!(problems[0].rule, rule, "{raw}");
        }
        let unnamed = review(&TaxInput {
            name: " ".into(),
            value: "5".into(),
        });
        assert_eq!(unnamed.expect_err("refused")[0].field, "name");
    }
}
