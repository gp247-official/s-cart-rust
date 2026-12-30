//! What a product shows of its approved reviews: the average to one decimal (half away from zero, as PHP `round`),
//! the count and how many gave each number of stars.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-list-reviews
// @aidlc-story US-product-rating-seo-aggregate-rating
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use serde::Serialize;

use super::review::RatingScale;

/// Summary of the approved reviews of a product.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-list-reviews
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    /// Average in tenths (`45` = 4.5); 0 without reviews.
    pub average_tenths: u32,
    /// Average as shown (`4.5`).
    pub average: String,
    /// Number of approved reviews.
    pub count: u32,
    /// Highest rating of the store.
    pub max: u8,
    /// From the highest rating down: `(stars, reviews, percent of all)`.
    pub distribution: Vec<(u8, u32, u32)>,
}

/// Builds the summary from `(rating, count)` pairs. Every rating from 1 to 10 counts in the average and the count, as
/// S-Cart PHP does after a store changes its scale; the bars show the stars of the current scale.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-list-reviews
pub fn summarize(counts: &[(i16, u32)], scale: RatingScale) -> Summary {
    let max = scale.max();
    let kept: Vec<(u8, u32)> = counts
        .iter()
        .filter_map(|(rating, count)| {
            u8::try_from(*rating)
                .ok()
                .filter(|stars| (1..=RatingScale::TEN.max()).contains(stars))
                .map(|stars| (stars, *count))
        })
        .collect();
    let count: u32 = kept.iter().map(|(_, n)| n).sum();
    let total: u64 = kept.iter().map(|(stars, n)| u64::from(*stars) * u64::from(*n)).sum();
    // WHY integers: the average in tenths rounded half away from zero, as PHP round($avg, 1), without float drift.
    let average_tenths = if count == 0 {
        0
    } else {
        let count = u64::from(count);
        u32::try_from((total * 20 + count) / (count * 2)).unwrap_or(u32::MAX)
    };
    let distribution = (1..=max)
        .rev()
        .map(|stars| {
            let n = kept.iter().filter(|(s, _)| *s == stars).map(|(_, n)| n).sum::<u32>();
            let percent = (n * 100 + count / 2).checked_div(count).unwrap_or(0);
            (stars, n, percent)
        })
        .collect();
    Summary {
        average_tenths,
        average: format!("{}.{}", average_tenths / 10, average_tenths % 10),
        count,
        max,
        distribution,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_reviews_means_zero() {
        let summary = summarize(&[], RatingScale::FIVE);
        assert_eq!((summary.average.as_str(), summary.count), ("0.0", 0));
        assert_eq!(summary.distribution.len(), 5);
        assert!(summary.distribution.iter().all(|(_, n, p)| *n == 0 && *p == 0));
    }

    #[test]
    fn the_average_rounds_half_away_from_zero_to_one_decimal() {
        // 4,5 → 4.5
        assert_eq!(summarize(&[(4, 1), (5, 1)], RatingScale::FIVE).average, "4.5");
        // 5,5,4 → 4.666… → 4.7
        assert_eq!(summarize(&[(5, 2), (4, 1)], RatingScale::FIVE).average, "4.7");
        // 4.25 → 4.3 (half away from zero, not to even)
        assert_eq!(summarize(&[(5, 1), (4, 3)], RatingScale::FIVE).average, "4.3");
        // 1,2 → 1.5
        assert_eq!(summarize(&[(1, 1), (2, 1)], RatingScale::FIVE).average, "1.5");
    }

    #[test]
    fn the_distribution_goes_from_the_top_and_every_rating_from_one_to_ten_counts() {
        let summary = summarize(&[(5, 3), (1, 1), (0, 2), (11, 1)], RatingScale::FIVE);
        assert_eq!(summary.count, 4);
        assert_eq!(summary.distribution[0], (5, 3, 75));
        assert_eq!(summary.distribution[4], (1, 1, 25));
        let changed = summarize(&[(10, 1), (4, 1)], RatingScale::FIVE);
        assert_eq!(
            (changed.count, changed.average.as_str()),
            (2, "7.0"),
            "a rating kept from a 10-star scale still counts, as in S-Cart PHP"
        );
        let ten = summarize(&[(10, 1)], RatingScale::TEN);
        assert_eq!(
            (ten.max, ten.distribution.len(), ten.average.as_str()),
            (10, 10, "10.0")
        );
    }
}
