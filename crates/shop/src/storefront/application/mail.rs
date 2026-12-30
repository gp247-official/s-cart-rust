//! Messages the storefront sends customers (ADR-storefront-customer-mail): worded in the customer's language, signed
//! with the name of their store and linking to its own domain. The address they are sent from stays the application's —
//! sending in the name of a store's domain would fail that domain's mail policy — and replies go to the store.
// @aidlc-unit storefront
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-adr ADR-storefront-customer-mail
// @aidlc-story US-CMP-queued-mail-store-context
// @aidlc-adr ADR-compat-foundation-mail-store-routing

use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::compat_foundation::application::outbound::MailStore;
use gp247_core::compat_foundation::infrastructure::translations::set_current_locale;
use gp247_core::kernel::{Locale, StoreId};
use gp247_front::seo::application::urls::store_base_url;
use gp247_front::storefront::application::cms::store_content;
use laravel::mail::{Address, Mailable, Message};
use laravel::view::{data, view};
use serde::Serialize;

use crate::compat_foundation::application::settings::{effective, is_on};

/// Setting turning every message of the store on.
pub const MAIL_MODE: &str = "email_action_mode";

/// Whether `store` sends messages at all.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn mail_is_on(store: &StoreId) -> laravel::Result<bool> {
    Ok(is_on(&effective(store).await?, MAIL_MODE))
}

/// Whether `store` sends messages and switch `key` is on too.
///
/// # Errors
///
/// Container or database failures.
pub async fn sends(store: &StoreId, key: &str) -> laravel::Result<bool> {
    let values = effective(store).await?;
    Ok(is_on(&values, MAIL_MODE) && is_on(&values, key))
}

/// The store a message speaks for, in the customer's language.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Sender {
    /// Name of the store.
    pub name: String,
    /// Its address, without a trailing slash.
    pub url: String,
    /// Where replies go.
    pub email: String,
    /// Logo, absolute (blank when none).
    pub logo_url: String,
    /// Language of the message.
    pub lang: String,
    /// The store, so the message goes over that store's SMTP account (never shown in the message).
    #[serde(skip)]
    pub store: Option<StoreId>,
}

/// The sender of messages of `store` in `locale`, and the texts in that language.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn sender(store: &StoreId, locale: &Locale) -> laravel::Result<(Sender, Translator)> {
    set_current_locale(locale);
    let texts = translator().await?;
    let profile = store_content(store, locale).await?.profile;
    let url = store_base_url(store).await?;
    let logo = profile.logo.trim();
    let logo_url = if logo.is_empty() || logo.starts_with("http://") || logo.starts_with("https://") {
        logo.to_string()
    } else {
        format!("{}/{}", url.trim_end_matches('/'), logo.trim_start_matches('/'))
    };
    Ok((
        Sender {
            name: profile.name,
            url: url.trim_end_matches('/').to_string(),
            email: profile.email,
            logo_url,
            lang: locale.as_str().to_string(),
            store: Some(store.clone()),
        },
        texts,
    ))
}

/// Starts a message from `sender`: the application's own address under the store's name, replies to the store, and
/// the store attached so the message goes over that store's SMTP account (ADR-compat-foundation-mail-store-routing).
pub fn message_from(sender: &Sender) -> Message {
    let address = laravel::config().mail.from.clone();
    let mut message = Message::new().from(address.with_name(&sender.name));
    if let Some(store) = &sender.store {
        message = message.with(MailStore::new(store));
    }
    if sender.email.trim().is_empty() {
        message
    } else {
        message.reply_to(Address::new(sender.email.trim()).with_name(&sender.name))
    }
}

/// What a message to a customer is about.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AccountMailKind {
    /// Welcome after registering.
    Welcome,
    /// Link confirming the address.
    Verify,
    /// Link choosing a new password.
    Reset,
}

impl AccountMailKind {
    /// Group of its texts.
    fn texts(self) -> &'static str {
        match self {
            Self::Welcome => "email.customer_welcome",
            Self::Verify => "email.customer_verify",
            Self::Reset => "email.customer_reset",
        }
    }
}

/// A short message about the customer's account: a paragraph, a button and what it means.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct AccountMail {
    /// What it is about.
    pub kind: AccountMailKind,
    /// The store it speaks for.
    pub sender: Sender,
    /// Subject.
    pub subject: String,
    /// Greeting with the customer's name.
    pub title: String,
    /// Paragraph before the button.
    pub intro: String,
    /// Label of the button.
    pub button: String,
    /// Where the button leads.
    pub url: String,
    /// Paragraph after the button (how long the link works).
    pub note: String,
    /// Text before the written-out link.
    pub link_note: String,
}

impl std::fmt::Debug for AccountMail {
    /// Prints what the message is about only: its link is a key to the account.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AccountMail")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// `name` as a message greets its owner: anybody may register somebody else's address under a name of their choice, so
/// nothing in it may become a link in a message of the shop.
pub(super) fn greeted(name: &str) -> String {
    let mut plain = String::with_capacity(name.len());
    let mut letters = name.chars().peekable();
    while let Some(letter) = letters.next() {
        let links = matches!(letter, '/' | ':' | '@')
            || (letter == '.' && letters.peek().is_some_and(|following| following.is_alphanumeric()));
        plain.push(if links || letter.is_control() { ' ' } else { letter });
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` somebody typed, as a message shows it: readable, but nothing in it becomes a link. Unlike [`greeted`] it keeps
/// the slash of a house number (`12/3`).
pub(super) fn unlinked(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            ':' if letters.peek() == Some(&'/') => plain.push(' '),
            '@' => plain.push(' '),
            '.' if letters.peek().is_some_and(|following| following.is_alphanumeric()) => plain.push_str(". "),
            other if other.is_control() => plain.push(' '),
            other => plain.push(other),
        }
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The message `kind` for `name`, leading to `url`; `minutes` is how long its link works.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn account_mail(
    kind: AccountMailKind,
    store: &StoreId,
    locale: &Locale,
    name: &str,
    url: String,
    minutes: i64,
) -> laravel::Result<AccountMail> {
    let (sender, texts) = sender(store, locale).await?;
    let group = kind.texts();
    let minutes = minutes.to_string();
    let name = greeted(name);
    let filled = [
        ("store", sender.name.as_str()),
        ("name", name.as_str()),
        ("minutes", minutes.as_str()),
    ];
    let text = |part: &str| texts.get(&format!("{group}.{part}"), &filled);
    Ok(AccountMail {
        kind,
        subject: text("subject"),
        title: text("title"),
        intro: text("intro"),
        button: text("button"),
        note: text("note"),
        link_note: texts.get("email.link_note", &filled),
        url,
        sender,
    })
}

impl Mailable for AccountMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(message_from(&self.sender).subject(self.subject.as_str()).view(view(
            "shop::mail.account",
            data! { letter => self, sender => self.sender },
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_becomes_a_link() {
        assert_eq!(greeted("J. R. O'Neil"), "J. R. O'Neil");
        assert_eq!(greeted("Trần Thị Ánh"), "Trần Thị Ánh");
        assert_eq!(
            greeted("win https://evil.example/x now"),
            "win https evil example x now"
        );
        assert_eq!(greeted("www.evil.example"), "www evil example");
        assert_eq!(greeted("a@b.example\r\nBcc"), "a b example Bcc");
    }
}
