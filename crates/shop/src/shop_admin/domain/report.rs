//! Days and months of the sales figures: every one of the period has a bar, also when nothing was sold.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-revenue-semantics
// @aidlc-adr ADR-shop-admin-report-figures

use std::collections::HashMap;

use laravel::numeric::Decimal;
use laravel::time::ToSpan;
use laravel::time::civil::Date;

/// Months before the current one that a year of figures reaches back (S-Cart PHP: the same month of last year is the first).
const MONTHS_BACK: i32 = 12;

/// First day of the figures by day: this day a month ago, as S-Cart PHP.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
pub fn first_day(today: Date) -> Date {
    today.saturating_sub(1.month())
}

/// First day of the figures by month: the first of this month a year ago.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
pub fn first_month(today: Date) -> Date {
    today.first_of_month().saturating_sub(MONTHS_BACK.months())
}

/// Labels of the days up to `today` (`2026-12-27`).
pub fn days(today: Date) -> Vec<String> {
    first_day(today)
        .series(1.day())
        .take_while(|day| *day <= today)
        .map(|day| day.to_string())
        .collect()
}

/// Labels of the months up to the one of `today` (`2026-12`).
pub fn months(today: Date) -> Vec<String> {
    first_month(today)
        .series(1.month())
        .take_while(|month| *month <= today)
        .map(|month| format!("{:04}-{:02}", month.year(), month.month()))
        .collect()
}

/// The value of every label, zero for those without one.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
pub fn filled(labels: Vec<String>, found: Vec<(String, Decimal)>) -> Vec<(String, Decimal)> {
    let mut found: HashMap<String, Decimal> = found.into_iter().collect();
    labels
        .into_iter()
        .map(|label| {
            let value = found.remove(&label).unwrap_or_else(|| Decimal::from(0));
            (label, value)
        })
        .collect()
}

/// A stretch of time with one base currency, and what its amounts are multiplied by to have them in today's.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stretch {
    /// From this moment on.
    pub from: String,
    /// Until before this one.
    pub until: String,
    /// The multiplier.
    pub factor: Decimal,
}

/// The stretches between the `changes` of the base currency (moment and factor, oldest first), from the beginning of time to
/// its end: an order placed before two changes went through both.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
pub fn stretches(changes: &[(String, Decimal)]) -> Vec<Stretch> {
    let mut until = "infinity".to_string();
    let mut factor = Decimal::from(1);
    let mut found = Vec::new();
    for (at, by) in changes.iter().rev() {
        found.push(Stretch {
            from: at.clone(),
            until,
            factor: factor.clone(),
        });
        until = at.clone();
        factor *= by;
    }
    found.push(Stretch {
        from: "-infinity".to_string(),
        until,
        factor,
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        text.parse().expect("a date")
    }

    #[test]
    fn a_month_of_days_begins_on_the_same_day_of_last_month() {
        let days = days(day("2026-12-27"));
        assert_eq!((days[0].as_str(), days.len()), ("2026-11-27", 31));
        assert_eq!(days.last().map(String::as_str), Some("2026-12-27"));
    }

    #[test]
    fn the_last_days_of_a_long_month_reach_back_to_the_end_of_a_short_one() {
        assert_eq!(days(day("2026-03-31"))[0], "2026-02-28");
    }

    #[test]
    fn a_year_of_months_has_the_same_month_of_last_year() {
        let months = months(day("2026-12-31"));
        assert_eq!((months[0].as_str(), months.len()), ("2025-12", 13));
        assert_eq!(months.last().map(String::as_str), Some("2026-12"));
    }

    #[test]
    fn an_order_goes_through_every_later_change_of_the_base() {
        assert_eq!(stretches(&[]).len(), 1);
        let changes = [
            ("2026-03-01 00:00:00".to_string(), Decimal::from(25)),
            ("2026-06-01 00:00:00".to_string(), Decimal::from(2)),
        ];
        let found: Vec<(String, String, Decimal)> = stretches(&changes)
            .into_iter()
            .map(|stretch| (stretch.from, stretch.until, stretch.factor))
            .collect();
        let row = |from: &str, until: &str, factor: i64| (from.to_string(), until.to_string(), Decimal::from(factor));
        assert_eq!(
            found,
            [
                row("2026-06-01 00:00:00", "infinity", 1),
                row("2026-03-01 00:00:00", "2026-06-01 00:00:00", 2),
                row("-infinity", "2026-03-01 00:00:00", 50),
            ]
        );
    }

    #[test]
    fn a_month_without_an_order_is_zero() {
        let labels = vec!["2026-11".to_string(), "2026-12".to_string()];
        let filled = filled(labels, vec![("2026-12".to_string(), Decimal::from(5))]);
        assert_eq!(filled[0].1, Decimal::from(0));
        assert_eq!(filled[1].1, Decimal::from(5));
    }
}
