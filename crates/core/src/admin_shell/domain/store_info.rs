//! Rules of the "Website information" screen (ADR-admin-shell-website-info-screen): which texts, images and domain a
//! store may hold. Everything that needs the database (active languages, taken domains, choices other crates own) is
//! checked by the service.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-009
// @aidlc-adr ADR-admin-shell-website-info-screen

use std::collections::BTreeMap;

use serde::Serialize;

use super::admin_account::is_plausible_email;
use super::media_path::{MEDIA_ROOT, MediaPathError, check_owned};
use super::text::plain_text;
use crate::compat_foundation::domain::store_host::normalize_host;
use crate::kernel::StoreId;

/// Media category of the logo, the icon and the share image.
pub const MEDIA_CATEGORY: &str = "logo";
/// Longest domain (`gp247_admin_store.domain`).
pub const DOMAIN_MAX: usize = 100;
/// Longest maintenance page, in characters.
pub const MAINTAIN_CONTENT_MAX: usize = 65_535;

/// Longest value of every one-line text of a store, by form field.
pub const CONTACT_LIMITS: [(&str, usize); 7] = [
    ("phone", 20),
    ("long_phone", 100),
    ("email", 150),
    ("time_active", 200),
    ("address", 300),
    ("office", 300),
    ("warehouse", 300),
];

/// Longest value of every text a store has per language, by form field.
pub const DESCRIPTION_LIMITS: [(&str, usize); 5] = [
    ("name", 255),
    ("keyword", 200),
    ("description", 500),
    ("maintain_content", MAINTAIN_CONTENT_MAX),
    ("maintain_note", 300),
];

/// Contact details and images of a store: what the administrator typed, or what is stored.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StoreProfile {
    /// Logo path.
    pub logo: String,
    /// Icon path (browser tab).
    pub icon: String,
    /// Share image path.
    pub og_image: String,
    /// Phone number.
    pub phone: String,
    /// Phone number as displayed (several numbers, spaces).
    pub long_phone: String,
    /// Contact e-mail.
    pub email: String,
    /// Opening hours.
    pub time_active: String,
    /// Address.
    pub address: String,
    /// Office address.
    pub office: String,
    /// Warehouse address.
    pub warehouse: String,
}

/// Texts of a store in one language.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StoreTexts {
    /// Store name.
    pub name: String,
    /// Keywords.
    pub keyword: String,
    /// Description.
    pub description: String,
    /// What customers read while the store is in maintenance (HTML, cleaned when it is shown).
    pub maintain_content: String,
    /// Reminder administrators see on the storefront while the store is in maintenance.
    pub maintain_note: String,
}

impl StoreProfile {
    /// This profile with the fields named in `edits` replaced; an unknown name is ignored.
    ///
    /// AI-DLC: unit admin-shell · story US-UI-009
    #[must_use]
    pub fn with(mut self, edits: &BTreeMap<&'static str, String>) -> Self {
        for (field, value) in edits {
            let target = match *field {
                "logo" => &mut self.logo,
                "icon" => &mut self.icon,
                "og_image" => &mut self.og_image,
                "phone" => &mut self.phone,
                "long_phone" => &mut self.long_phone,
                "email" => &mut self.email,
                "time_active" => &mut self.time_active,
                "address" => &mut self.address,
                "office" => &mut self.office,
                "warehouse" => &mut self.warehouse,
                _ => continue,
            };
            target.clone_from(value);
        }
        self
    }
}

impl StoreTexts {
    /// These texts with the fields named in `edits` replaced; an unknown name is ignored.
    ///
    /// AI-DLC: unit admin-shell · story US-UI-009
    #[must_use]
    pub fn with(mut self, edits: &BTreeMap<&'static str, String>) -> Self {
        for (field, value) in edits {
            let target = match *field {
                "name" => &mut self.name,
                "keyword" => &mut self.keyword,
                "description" => &mut self.description,
                "maintain_content" => &mut self.maintain_content,
                "maintain_note" => &mut self.maintain_note,
                _ => continue,
            };
            target.clone_from(value);
        }
        self
    }
}

/// Why a field is refused.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreRule {
    /// Longer than the column.
    TooLong {
        /// Longest accepted value.
        max: usize,
    },
    /// Not an e-mail address.
    NotAnEmail,
    /// Not a path in the media folder.
    NotMediaPath,
    /// An image of another store.
    OtherStoreFile,
    /// Not one of the offered choices.
    NotOffered,
    /// Not a domain name.
    NotADomain,
    /// Another store answers on this domain.
    DomainTaken,
    /// Only a full administrator working on the root store changes it.
    AdministratorOnly,
}

/// A refused field, named as the form posts it (`phone`, `descriptions.vi.name`).
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreProblem {
    /// Form field.
    pub field: String,
    /// Broken rule.
    pub rule: StoreRule,
}

impl StoreProblem {
    /// `field` breaks `rule`.
    pub fn new(field: impl Into<String>, rule: StoreRule) -> Self {
        Self {
            field: field.into(),
            rule,
        }
    }
}

/// `raw` as it is stored, or the rule it breaks.
fn checked_text(raw: &str, max: usize) -> Result<String, StoreRule> {
    let text = plain_text(raw);
    if text.chars().count() > max {
        return Err(StoreRule::TooLong { max });
    }
    Ok(text)
}

/// The image `raw` of the store `owner` that holds `stored` now.
fn checked_image(raw: &str, owner: &StoreId, stored: &str) -> Result<String, StoreRule> {
    // WHY: the installer gives a new site images shipped with the release, outside the media folder; saving another
    // field must work, while an image chosen now stays under the media rule.
    if !stored.is_empty() && raw.trim() == stored {
        return Ok(stored.to_owned());
    }
    check_owned(raw, owner, MEDIA_ROOT).map_err(|error| match error {
        MediaPathError::TooLong => StoreRule::TooLong {
            max: super::media_path::MAX_PATH_LEN,
        },
        MediaPathError::NotMediaPath => StoreRule::NotMediaPath,
        MediaPathError::OtherStore => StoreRule::OtherStoreFile,
    })
}

/// Longest value of `field` in `limits` (every field has one).
fn limit_of(limits: &[(&str, usize)], field: &str) -> usize {
    limits.iter().find(|(key, _)| *key == field).map_or(0, |(_, max)| *max)
}

/// `result`'s value, or an empty one with the problem recorded under `field`.
fn collect(problems: &mut Vec<StoreProblem>, field: String, result: Result<String, StoreRule>) -> String {
    result.unwrap_or_else(|rule| {
        problems.push(StoreProblem::new(field, rule));
        String::new()
    })
}

/// The profile to store for `owner`, from what was typed and what is stored now.
///
/// # Errors
///
/// Every refused field.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub fn review_profile(
    typed: &StoreProfile,
    stored: &StoreProfile,
    owner: &StoreId,
) -> Result<StoreProfile, Vec<StoreProblem>> {
    let mut problems = Vec::new();
    let mut image = |field: &str, raw: &str, stored: &str| {
        collect(&mut problems, field.to_string(), checked_image(raw, owner, stored))
    };
    let logo = image("logo", &typed.logo, &stored.logo);
    let icon = image("icon", &typed.icon, &stored.icon);
    let og_image = image("og_image", &typed.og_image, &stored.og_image);
    let mut text = |field: &str, raw: &str| {
        collect(
            &mut problems,
            field.to_string(),
            checked_text(raw, limit_of(&CONTACT_LIMITS, field)),
        )
    };
    let profile = StoreProfile {
        logo,
        icon,
        og_image,
        phone: text("phone", &typed.phone),
        long_phone: text("long_phone", &typed.long_phone),
        email: text("email", &typed.email),
        time_active: text("time_active", &typed.time_active),
        address: text("address", &typed.address),
        office: text("office", &typed.office),
        warehouse: text("warehouse", &typed.warehouse),
    };
    if !profile.email.is_empty() && !is_plausible_email(&profile.email) {
        problems.push(StoreProblem::new("email", StoreRule::NotAnEmail));
    }
    if problems.is_empty() {
        Ok(profile)
    } else {
        Err(problems)
    }
}

/// The texts to store per language, from what was typed; languages outside `languages` are ignored.
///
/// # Errors
///
/// Every refused field, as `descriptions.<language>.<field>`.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub fn review_texts(
    typed: &BTreeMap<String, StoreTexts>,
    languages: &[String],
) -> Result<BTreeMap<String, StoreTexts>, Vec<StoreProblem>> {
    let mut problems = Vec::new();
    let mut reviewed = BTreeMap::new();
    for (lang, texts) in typed.iter().filter(|(lang, _)| languages.contains(lang)) {
        let mut text = |field: &str, raw: &str| {
            collect(
                &mut problems,
                format!("descriptions.{lang}.{field}"),
                checked_text(raw, limit_of(&DESCRIPTION_LIMITS, field)),
            )
        };
        let texts = StoreTexts {
            name: text("name", &texts.name),
            keyword: text("keyword", &texts.keyword),
            description: text("description", &texts.description),
            maintain_content: text("maintain_content", &texts.maintain_content),
            maintain_note: text("maintain_note", &texts.maintain_note),
        };
        reviewed.insert(lang.clone(), texts);
    }
    if problems.is_empty() {
        Ok(reviewed)
    } else {
        Err(problems)
    }
}

/// `raw` as a domain is stored: lower case, no `http://` or `https://`, no slash at the end
/// (S-Cart PHP `gp247_store_process_domain`).
pub fn clean_domain(raw: &str) -> String {
    let lower = plain_text(raw).to_lowercase();
    lower
        .replace("https://", "")
        .replace("http://", "")
        .trim_end_matches('/')
        .to_string()
}

/// The domain to store, from what was typed (`""`: the store answers on no domain of its own).
///
/// # Errors
///
/// [`StoreRule::TooLong`]; [`StoreRule::NotADomain`] for anything but a host with an optional port.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub fn checked_domain(raw: &str) -> Result<String, StoreRule> {
    let domain = clean_domain(raw);
    if domain.is_empty() {
        return Ok(domain);
    }
    if domain.chars().count() > DOMAIN_MAX {
        return Err(StoreRule::TooLong { max: DOMAIN_MAX });
    }
    // WHY not `normalize_host` alone: it reads what a browser sends, so it cuts a path off and lets odd ports through;
    // what is stored here also becomes the start of links in mails and in the sitemap.
    if !is_host_with_port(&domain) || normalize_host(&domain).is_none() {
        return Err(StoreRule::NotADomain);
    }
    Ok(domain)
}

/// Whether `domain` is `host`, `host:port`, `[ipv6]` or `[ipv6]:port`, and nothing more.
fn is_host_with_port(domain: &str) -> bool {
    let (host_is_valid, port) = match domain.strip_prefix('[').map(|rest| rest.split_once(']')) {
        Some(Some((address, rest))) => (address.parse::<std::net::Ipv6Addr>().is_ok(), rest),
        Some(None) => return false,
        None => {
            let (host, port) = domain.find(':').map_or((domain, ""), |colon| domain.split_at(colon));
            let labels_are_valid = host
                .split('.')
                .all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
            (labels_are_valid, port)
        }
    };
    let port_is_valid = port.is_empty()
        || port.strip_prefix(':').is_some_and(|digits| {
            digits.bytes().all(|b| b.is_ascii_digit()) && digits.parse::<u16>().is_ok_and(|port| port > 0)
        });
    host_is_valid && port_is_valid
}

/// Whether two stored domains answer the same requests.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub fn same_domain(a: &str, b: &str) -> bool {
    normalize_host(a).is_some_and(|host| normalize_host(b).as_ref() == Some(&host))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

    fn store(id: &str) -> StoreId {
        StoreId::parse(id).unwrap()
    }

    fn fields(problems: &[StoreProblem]) -> Vec<&str> {
        problems.iter().map(|problem| problem.field.as_str()).collect()
    }

    #[test]
    fn texts_are_kept_as_typed_within_the_length_of_their_column() {
        let typed = StoreProfile {
            phone: " 0900 <b>1</b> ".into(),
            address: "a".repeat(300),
            email: "shop@example.test".into(),
            ..StoreProfile::default()
        };
        let kept = review_profile(&typed, &StoreProfile::default(), &StoreId::root()).unwrap();
        assert_eq!(kept.phone, "0900 <b>1</b>");
        assert_eq!(kept.address.len(), 300);
    }

    #[test]
    fn every_refused_field_is_named() {
        let long = "é".repeat(301);
        let typed = StoreProfile {
            logo: "https://cdn.example/a.png".into(),
            icon: format!("/data/logo/{A}/a.png"),
            og_image: format!("/data/{}", "a".repeat(260)),
            phone: "1".repeat(21),
            long_phone: "1".repeat(101),
            email: "nobody".into(),
            time_active: long.clone(),
            address: long.clone(),
            office: long.clone(),
            warehouse: long,
        };
        let problems = review_profile(&typed, &StoreProfile::default(), &StoreId::root()).unwrap_err();
        assert_eq!(
            fields(&problems),
            [
                "logo",
                "icon",
                "og_image",
                "phone",
                "long_phone",
                "time_active",
                "address",
                "office",
                "warehouse",
                "email"
            ]
        );
        assert_eq!(problems[0].rule, StoreRule::NotMediaPath);
        assert_eq!(problems[1].rule, StoreRule::OtherStoreFile);
        assert_eq!(problems[3].rule, StoreRule::TooLong { max: 20 });
        assert_eq!(problems[9].rule, StoreRule::NotAnEmail);
    }

    #[test]
    fn an_unchanged_image_outside_the_media_folder_is_kept_and_a_new_one_is_not() {
        let stored = StoreProfile {
            logo: "/s-cart/logo.png".into(),
            ..StoreProfile::default()
        };
        let kept = review_profile(&stored, &stored, &store(A)).unwrap();
        assert_eq!(kept.logo, "/s-cart/logo.png");
        let typed = StoreProfile {
            logo: "/s-cart/other.png".into(),
            ..StoreProfile::default()
        };
        assert_eq!(
            fields(&review_profile(&typed, &stored, &store(A)).unwrap_err()),
            ["logo"]
        );
        let cleared = review_profile(&StoreProfile::default(), &stored, &store(A)).unwrap();
        assert_eq!(cleared.logo, "");
    }

    #[test]
    fn descriptions_are_reviewed_per_active_language() {
        let typed = BTreeMap::from([
            (
                "vi".to_string(),
                StoreTexts {
                    name: " Cửa hàng ".into(),
                    maintain_content: "<p>Đóng cửa</p>".into(),
                    ..StoreTexts::default()
                },
            ),
            (
                "xx".to_string(),
                StoreTexts {
                    name: "n".repeat(999),
                    ..StoreTexts::default()
                },
            ),
        ]);
        let languages = ["en".to_string(), "vi".to_string()];
        let kept = review_texts(&typed, &languages).unwrap();
        assert_eq!(kept.keys().collect::<Vec<_>>(), ["vi"]);
        assert_eq!(kept["vi"].name, "Cửa hàng");
        assert_eq!(kept["vi"].maintain_content, "<p>Đóng cửa</p>");

        let long = BTreeMap::from([(
            "en".to_string(),
            StoreTexts {
                name: "n".repeat(256),
                keyword: "k".repeat(201),
                description: "d".repeat(501),
                maintain_content: "c".repeat(MAINTAIN_CONTENT_MAX + 1),
                maintain_note: "m".repeat(301),
            },
        )]);
        assert_eq!(
            fields(&review_texts(&long, &languages).unwrap_err()),
            [
                "descriptions.en.name",
                "descriptions.en.keyword",
                "descriptions.en.description",
                "descriptions.en.maintain_content",
                "descriptions.en.maintain_note"
            ]
        );
    }

    #[test]
    fn domains_are_stored_as_s_cart_php_stores_them() {
        for (typed, stored) in [
            ("", ""),
            (" Shop.Example.TEST ", "shop.example.test"),
            ("https://shop.example.test/", "shop.example.test"),
            ("HTTP://shop.example.test//", "shop.example.test"),
            ("localhost:8000", "localhost:8000"),
            ("[::1]:8000", "[::1]:8000"),
        ] {
            assert_eq!(checked_domain(typed).as_deref(), Ok(stored), "{typed}");
        }
        for bad in [
            "shop example",
            "shop.test/path",
            "shop.test?x=1",
            "<b>",
            "ftp://shop.test",
            "a_b.test",
            "javascript:x",
            "shop.test:80a",
            "shop.test:0",
            "shop.test:99999",
            "shop..test",
            "[::1",
            "[::1]@evil.test",
            "[a]\"><img>",
        ] {
            assert_eq!(checked_domain(bad), Err(StoreRule::NotADomain), "{bad}");
        }
        assert_eq!(
            checked_domain(&format!("{}.test", "a".repeat(100))),
            Err(StoreRule::TooLong { max: DOMAIN_MAX })
        );
    }

    #[test]
    fn only_the_named_fields_are_replaced() {
        let stored = StoreProfile {
            phone: "1".into(),
            address: "Here".into(),
            ..StoreProfile::default()
        };
        let edits = BTreeMap::from([("phone", "2".to_string()), ("status", "0".to_string())]);
        let edited = stored.clone().with(&edits);
        assert_eq!((edited.phone.as_str(), edited.address.as_str()), ("2", "Here"));
        let all: BTreeMap<&'static str, String> = ["logo", "icon", "og_image"]
            .into_iter()
            .chain(CONTACT_LIMITS.map(|(field, _)| field))
            .map(|field| (field, field.to_string()))
            .collect();
        let edited = serde_json::to_value(StoreProfile::default().with(&all)).unwrap();
        assert!(edited.as_object().unwrap().iter().all(|(field, value)| value == field));
        let all: BTreeMap<&'static str, String> = DESCRIPTION_LIMITS
            .map(|(field, _)| (field, field.to_string()))
            .into_iter()
            .chain([("lang", "xx".to_string())])
            .collect();
        let edited = serde_json::to_value(StoreTexts::default().with(&all)).unwrap();
        assert!(edited.as_object().unwrap().iter().all(|(field, value)| value == field));
    }

    #[test]
    fn two_spellings_of_a_host_are_the_same_domain() {
        assert!(same_domain("Shop.test", "https://shop.test/"));
        assert!(same_domain("shop.test:8000", "shop.test"));
        assert!(!same_domain("shop.test", "www.shop.test"));
        assert!(!same_domain("", ""));
    }
}
