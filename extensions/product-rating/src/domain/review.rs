//! A review's values: its scale, status, the closed list of rejection reasons, the logged actions and the text a
//! customer or the shop may write.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-scale
// @aidlc-story US-product-rating-moderation-accountability
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use thiserror::Error;

/// Longest review text, in characters (S-Cart PHP).
pub const CONTENT_MAX: usize = 2000;
/// Longest shop answer, in characters (S-Cart PHP).
pub const REPLY_MAX: usize = 1000;
/// Longest note of a rejection, in characters (column size).
pub const NOTE_MAX: usize = 255;

/// The highest rating of a store: 5 or 10 stars.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-scale
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatingScale(u8);

impl RatingScale {
    /// Five stars, the default.
    pub const FIVE: Self = Self(5);
    /// Ten stars.
    pub const TEN: Self = Self(10);

    /// The scale a setting names: `10` is ten stars, anything else five.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("10") => Self::TEN,
            _ => Self::FIVE,
        }
    }

    /// Highest rating.
    pub fn max(self) -> u8 {
        self.0
    }

    /// Whether `rating` is a whole number from 1 to the highest rating.
    pub fn accepts(self, rating: i64) -> bool {
        (1..=i64::from(self.0)).contains(&rating)
    }
}

/// Where a review stands.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewStatus {
    /// Waiting for the shop.
    Pending,
    /// Shown on the product.
    Approved,
    /// Hidden, with a reason.
    Rejected,
}

impl ReviewStatus {
    /// The stored number (0 / 1 / 2, as in S-Cart PHP).
    pub fn code(self) -> i16 {
        match self {
            Self::Pending => 0,
            Self::Approved => 1,
            Self::Rejected => 2,
        }
    }

    /// The status of a stored number; unknown numbers read as pending (never shown).
    pub fn from_code(code: i16) -> Self {
        match code {
            1 => Self::Approved,
            2 => Self::Rejected,
            _ => Self::Pending,
        }
    }

    /// The status of a new or edited review: approved at once only when the store says so.
    pub fn on_write(auto_approve: bool) -> Self {
        if auto_approve { Self::Approved } else { Self::Pending }
    }
}

/// Why the shop hid a review: a closed list applied to every review whatever its score (S-Cart PHP).
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderation-accountability
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    /// Advertising or repeated text.
    Spam,
    /// Insults or harassment.
    Abusive,
    /// Someone's personal data.
    PersonalData,
    /// Unlawful content.
    Illegal,
    /// Written by someone with a stake in the product.
    ConflictOfInterest,
    /// Not about the product.
    OffTopic,
}

impl RejectReason {
    /// Every reason, in display order.
    pub const ALL: [Self; 6] = [
        Self::Spam,
        Self::Abusive,
        Self::PersonalData,
        Self::Illegal,
        Self::ConflictOfInterest,
        Self::OffTopic,
    ];

    /// The stored code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Abusive => "abusive",
            Self::PersonalData => "personal_data",
            Self::Illegal => "illegal",
            Self::ConflictOfInterest => "conflict_of_interest",
            Self::OffTopic => "off_topic",
        }
    }

    /// The reason of a submitted code.
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.code() == code.trim())
    }
}

/// What the moderation log records (S-Cart PHP action names).
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderation-accountability
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogAction {
    /// The shop approved it.
    Approve,
    /// The shop rejected it.
    Reject,
    /// The shop answered.
    Reply,
    /// The customer changed it.
    CustomerEdit,
    /// The customer removed it.
    CustomerDelete,
    /// An administrator deleted it for good.
    Delete,
}

impl LogAction {
    /// The stored name.
    pub fn code(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
            Self::Reply => "reply",
            Self::CustomerEdit => "customer_edit",
            Self::CustomerDelete => "customer_delete",
            Self::Delete => "delete",
        }
    }
}

/// Why a text was refused.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TextError {
    /// Longer than allowed.
    #[error("the text is longer than {0} characters")]
    TooLong(usize),
    /// Empty where text is required.
    #[error("the text is empty")]
    Empty,
}

/// `text` trimmed, with control characters other than line breaks and tabs removed, when it has at most `max`
/// characters. Text stays plain: it is escaped wherever it is printed.
///
/// # Errors
///
/// [`TextError::TooLong`] past `max`; [`TextError::Empty`] when `required` and nothing is left.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
pub fn clean_text(text: &str, max: usize, required: bool) -> Result<String, TextError> {
    let cleaned: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    if cleaned.chars().count() > max {
        return Err(TextError::TooLong(max));
    }
    if required && cleaned.is_empty() {
        return Err(TextError::Empty);
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_five_unless_ten_and_accepts_whole_stars() {
        assert_eq!(RatingScale::from_setting(None), RatingScale::FIVE);
        assert_eq!(RatingScale::from_setting(Some(" 10 ")), RatingScale::TEN);
        assert_eq!(RatingScale::from_setting(Some("7")), RatingScale::FIVE);
        assert!(RatingScale::FIVE.accepts(1) && RatingScale::FIVE.accepts(5));
        assert!(!RatingScale::FIVE.accepts(0) && !RatingScale::FIVE.accepts(6) && !RatingScale::FIVE.accepts(-1));
        assert!(RatingScale::TEN.accepts(10));
        assert_eq!(RatingScale::TEN.max(), 10);
    }

    #[test]
    fn statuses_round_trip_and_unknown_codes_stay_hidden() {
        for status in [ReviewStatus::Pending, ReviewStatus::Approved, ReviewStatus::Rejected] {
            assert_eq!(ReviewStatus::from_code(status.code()), status);
        }
        assert_eq!(ReviewStatus::from_code(9), ReviewStatus::Pending);
        assert_eq!(ReviewStatus::on_write(true), ReviewStatus::Approved);
        assert_eq!(ReviewStatus::on_write(false), ReviewStatus::Pending);
    }

    #[test]
    fn only_the_six_php_reasons_are_accepted() {
        let codes: Vec<&str> = RejectReason::ALL.iter().map(|r| r.code()).collect();
        assert_eq!(
            codes,
            [
                "spam",
                "abusive",
                "personal_data",
                "illegal",
                "conflict_of_interest",
                "off_topic"
            ]
        );
        assert_eq!(RejectReason::parse(" spam "), Some(RejectReason::Spam));
        assert_eq!(RejectReason::parse("bad_score"), None);
        let actions: Vec<&str> = [
            LogAction::Approve,
            LogAction::Reject,
            LogAction::Reply,
            LogAction::CustomerEdit,
            LogAction::CustomerDelete,
            LogAction::Delete,
        ]
        .iter()
        .map(|a| a.code())
        .collect();
        assert_eq!(
            actions,
            [
                "approve",
                "reject",
                "reply",
                "customer_edit",
                "customer_delete",
                "delete"
            ]
        );
    }

    #[test]
    fn text_is_trimmed_stripped_of_control_characters_and_bounded() {
        assert_eq!(
            clean_text("  Good\u{0}\u{7} shirt\r\nfits\t", 20, false).unwrap(),
            "Good shirt\nfits"
        );
        assert_eq!(clean_text("", 10, false).unwrap(), "");
        assert_eq!(clean_text("   ", 10, true), Err(TextError::Empty));
        assert_eq!(clean_text("ééééé", 5, true).unwrap(), "ééééé");
        assert_eq!(clean_text("éééééé", 5, true), Err(TextError::TooLong(5)));
        assert_eq!(
            clean_text("<b>bold</b>", 20, true).unwrap(),
            "<b>bold</b>",
            "kept as text, escaped on output"
        );
    }
}
