//! What an agent, and the company behind it, is told of how to reach a customer: enough to recognize one, not enough to write to
//! them — unless the owner decided otherwise.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-customer-read
// @aidlc-story US-plugin-mcp-server-audit-log

use std::sync::LazyLock;

use regex::{Captures, Regex};

const HIDDEN: &str = "***";

/// Hides contact details, or not when the owner lets agents have them.
#[derive(Debug, Clone, Copy)]
pub struct Mask {
    /// Nothing is hidden.
    pub reveal: bool,
}

impl Mask {
    /// `email` as `n***@g***.com`.
    pub fn email(self, email: Option<&str>) -> Option<String> {
        self.hide(email, hidden_email)
    }

    /// `phone` as `***789`.
    pub fn phone(self, phone: Option<&str>) -> Option<String> {
        self.hide(phone, |phone| {
            let digits: Vec<char> = phone.chars().filter(char::is_ascii_digit).collect();
            let last: String = digits[digits.len().saturating_sub(3)..].iter().collect();
            format!("{HIDDEN}{last}")
        })
    }

    /// A line of an address.
    pub fn address(self, line: Option<&str>) -> Option<String> {
        self.hide(line, |_| HIDDEN.to_owned())
    }

    /// `value` as `hide` shows it; nothing stays nothing.
    fn hide(self, value: Option<&str>, hide: impl FnOnce(&str) -> String) -> Option<String> {
        let value = value.filter(|value| !value.is_empty())?;
        Some(if self.reveal { value.to_owned() } else { hide(value) })
    }
}

/// `email` with its first letters and its ending only.
fn hidden_email(email: &str) -> String {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return HIDDEN.to_owned();
    };
    let first = |text: &str| text.chars().next().map(String::from).unwrap_or_default();
    let ending = domain.rfind('.').map_or("", |dot| &domain[dot..]);
    format!("{}{HIDDEN}@{}{HIDDEN}{ending}", first(local), first(domain))
}

/// A phone number as people write one: from `+` or `0` on, or in groups.
const PHONE: &str = r"(?:\+|\b0)[0-9](?:[ .()\-]{0,2}[0-9]){6,13}|\(?\b[0-9]{3}\)?[ .\-][0-9]{3}[ .\-][0-9]{4}\b";

/// `text` without e-mail addresses and phone numbers.
fn without_contacts(text: &str) -> String {
    static EMAIL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)[a-z0-9._%+\-]+@[a-z0-9.\-]+\.[a-z]{2,}").expect("a valid pattern"));
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(PHONE).expect("a valid pattern"));
    let text = EMAIL.replace_all(text, |found: &Captures<'_>| hidden_email(&found[0]));
    NUMBER.replace_all(&text, HIDDEN).into_owned()
}

/// `text` without e-mail addresses and long numbers, for the log: whatever an agent typed may be about a person.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-audit-log
pub fn scrubbed(text: &str) -> String {
    static LONG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]{6,}").expect("a valid pattern"));
    LONG.replace_all(&without_contacts(text), HIDDEN).into_owned()
}

/// `id` for the log: as it is while it looks like an id of the shop, which has letters, so the record can be found again.
pub fn logged_id(id: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    if id.contains(|c: char| c.is_ascii_alphabetic()) && id.chars().all(plain) {
        id.to_owned()
    } else {
        scrubbed(id)
    }
}

impl Mask {
    /// A text somebody wrote about an order, already without markup.
    pub fn text(self, text: String) -> String {
        if self.reveal { text } else { without_contacts(&text) }
    }

    /// The line `html` of the history of an order, `plain` being its text. A line that tells how a contact detail was changed holds
    /// the old one and the new one.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-customer-read
    pub fn history(self, html: &str, plain: String) -> String {
        static CHANGED: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)<b>\s*(email|phone|address[0-9]?|address_meta|postcode)\s*</b>").expect("a valid pattern")
        });
        match CHANGED.captures(html) {
            Some(field) if !self.reveal => format!("Change {} ({HIDDEN})", &field[1]),
            _ => self.text(plain),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_details_are_hidden_unless_the_owner_shows_them() {
        let (hidden, shown) = (Mask { reveal: false }, Mask { reveal: true });
        assert_eq!(hidden.email(Some("nam@gmail.com")).as_deref(), Some("n***@g***.com"));
        assert_eq!(hidden.email(Some("no address")).as_deref(), Some("***"));
        assert_eq!(hidden.phone(Some("+84 901 234 789")).as_deref(), Some("***789"));
        assert_eq!(hidden.phone(Some("12")).as_deref(), Some("***12"));
        assert_eq!(hidden.address(Some("3 Tran Phu")).as_deref(), Some("***"));
        assert_eq!((hidden.email(None), hidden.phone(Some(""))), (None, None));
        assert_eq!(shown.email(Some("nam@gmail.com")).as_deref(), Some("nam@gmail.com"));
    }

    #[test]
    fn a_log_line_names_nobody() {
        assert_eq!(
            scrubbed("find Nam@Gmail.com or 0901234567 (order 12)"),
            "find N***@G***.com or *** (order 12)"
        );
        for phone in [
            "+84 901 234 789",
            "0901.234.789",
            "(415) 555-2671",
            "415-555-2671",
            "901234567",
        ] {
            assert_eq!(scrubbed(&format!("call {phone} now")), "call *** now");
        }
        let days = "from 2026-12-31 to 2027-01-01";
        assert_eq!(scrubbed(days), days);
        assert_eq!(
            (logged_id("O-260101-77").as_str(), logged_id("0901234567").as_str()),
            ("O-260101-77", "***")
        );
    }

    #[test]
    fn the_history_of_an_order_tells_no_contact_detail() {
        let (hidden, shown) = (Mask { reveal: false }, Mask { reveal: true });
        let line = "Change <b>phone</b> from '0901234789' to '0912345678'";
        let plain = || "Change phone from '0901234789' to '0912345678'".to_owned();
        assert_eq!(hidden.history(line, plain()), "Change phone (***)");
        assert_eq!(shown.history(line, plain()), plain());
        assert_eq!(
            hidden.history("x", "Call Ann on 0901 234 789, paid 1500000.00".into()),
            "Call Ann on ***, paid 1500000.00"
        );
        assert_eq!(
            hidden.history("Change <b>status</b>", "Change status from '1' to '5'".into()),
            "Change status from '1' to '5'"
        );
    }
}
