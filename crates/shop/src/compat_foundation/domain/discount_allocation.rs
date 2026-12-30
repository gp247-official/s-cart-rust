//! Split of an order-level discount across its lines (PHP `gp247_allocate_discount` and
//! `gp247_allocate_discount_bound_last`).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-domain-port-verified
// @aidlc-story US-LW-order-money-currency-precision

use gp247_core::kernel::round_half_away;
use laravel::numeric::Decimal;

use super::line_tax::MONEY_PLACES;

/// Shares of `discount` for each line, in proportion to the line totals and in the same order.
///
/// Each share is rounded to 2 places; the last line takes whatever is left, so the shares always add up to
/// the (capped) discount. A discount larger than the lines is capped at their total. Every share stays within
/// `[0, its line]`: when rounding leaves the last line a remainder outside that range (lines `[1, 1, 1, 0.01]`
/// sharing `0.50` would give it `-0.01`), it is clamped and the difference moved back to the earlier lines,
/// next-to-last first, giving `[0.17, 0.17, 0.16, 0.00]`. No lines, a discount `<= 0` or a subtotal `<= 0`
/// give zero shares. A pure function of its inputs: it never reads shares stored before, so re-running it on
/// every edit cannot drift.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
pub fn allocate_discount(line_totals: &[Decimal], discount: &Decimal) -> Vec<Decimal> {
    allocate_discount_at(line_totals, discount, MONEY_PLACES)
}

/// [`allocate_discount`] with shares rounded to `places`, the decimals of the document's currency.
///
/// AI-DLC: unit compat-foundation · story US-LW-order-money-currency-precision
pub fn allocate_discount_at(line_totals: &[Decimal], discount: &Decimal, places: u32) -> Vec<Decimal> {
    let zero = Decimal::from(0);
    let subtotal: Decimal = line_totals.iter().sum();
    if line_totals.is_empty() || *discount <= zero || subtotal <= zero {
        return vec![zero.with_scale(i64::from(places)); line_totals.len()];
    }
    let discount = if *discount > subtotal {
        subtotal.clone()
    } else {
        discount.clone()
    };
    let last = line_totals.len() - 1;
    let mut allocated = zero;
    let mut shares = Vec::with_capacity(line_totals.len());
    for (index, amount) in line_totals.iter().enumerate() {
        if index == last {
            shares.push(round_half_away(&(&discount - &allocated), places));
        } else {
            let share = round_half_away(&(&discount * amount / &subtotal), places);
            allocated += &share;
            shares.push(share);
        }
    }
    bound_last(line_totals, shares, places)
}

/// Keeps the last share within `[0, last line]` and moves the excess back to the earlier lines, from the
/// next-to-last upwards, each kept within `[0, its line]` (PHP `gp247_allocate_discount_bound_last`). A
/// remainder already inside the range leaves the shares untouched.
fn bound_last(line_totals: &[Decimal], mut shares: Vec<Decimal>, places: u32) -> Vec<Decimal> {
    let zero = Decimal::from(0);
    let round = |value: &Decimal| round_half_away(value, places);
    let last = shares.len() - 1;
    let room = larger(&round(&line_totals[last]), &zero);
    let remainder = shares[last].clone();
    let bounded = round(&smaller(&larger(&remainder, &zero), &room));
    let mut pending = round(&(&remainder - &bounded));
    if pending == zero {
        return shares;
    }
    shares[last] = bounded;
    for index in (0..last).rev() {
        if pending == zero {
            break;
        }
        // WHY both directions: a negative pending means the earlier lines took too much and give some back; a
        // positive one means they took too little and fill the room they have left.
        let moved = if pending < zero {
            -smaller(&shares[index], &-&pending)
        } else {
            let left = larger(&(round(&line_totals[index]) - &shares[index]), &zero);
            smaller(&left, &pending)
        };
        shares[index] = round(&(&shares[index] + &moved));
        pending = round(&(&pending - &moved));
    }
    shares
}

/// The larger of two amounts.
fn larger(a: &Decimal, b: &Decimal) -> Decimal {
    if a >= b { a.clone() } else { b.clone() }
}

/// The smaller of two amounts.
fn smaller(a: &Decimal, b: &Decimal) -> Decimal {
    if a <= b { a.clone() } else { b.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn shares_always_add_up_to_the_capped_discount() {
        let lines = [d("10"), d("10"), d("10")];
        let shares = allocate_discount(&lines, &d("10"));
        assert_eq!(shares, [d("3.33"), d("3.33"), d("3.34")]);
        assert_eq!(shares.iter().sum::<Decimal>(), d("10"));
        assert_eq!(allocate_discount(&[d("5")], &d("9")), [d("5.00")]);
        assert!(allocate_discount(&[], &d("1")).is_empty());
    }

    #[test]
    fn shares_have_the_decimals_of_the_currency() {
        let shares = allocate_discount_at(&[d("1000"), d("1000"), d("1000")], &d("1000"), 0);
        assert_eq!(shares, [d("333"), d("333"), d("334")]);
    }

    #[test]
    fn a_tiny_last_line_never_goes_negative_and_the_line_before_gives_the_cent_back() {
        let shares = allocate_discount(&[d("1"), d("1"), d("1"), d("0.01")], &d("0.50"));
        assert_eq!(shares, [d("0.17"), d("0.17"), d("0.16"), d("0.00")]);
        assert_eq!(shares.iter().sum::<Decimal>(), d("0.50"));
    }

    #[test]
    fn a_last_share_above_its_line_is_capped_and_the_earlier_lines_take_the_rest() {
        let lines = [d("0.04"), d("0.04"), d("0.04"), d("0.01")];
        let shares = allocate_discount(&lines, &d("0.11"));
        assert_eq!(shares.iter().sum::<Decimal>(), d("0.11"));
        for (share, line) in shares.iter().zip(&lines) {
            assert!(
                *share >= Decimal::from(0) && share <= line,
                "{share} outside [0, {line}]"
            );
        }
        assert_eq!(shares[3], d("0.01"));
    }
}
