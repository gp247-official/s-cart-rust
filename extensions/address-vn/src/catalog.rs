//! The two-level Vietnamese administrative units (provinces → wards / communes / special zones) bundled into the
//! binary, with lookup by code and by name.
//!
//! Source: the commune-level list of the General Statistics Office of Viet Nam (Cục Thống kê,
//! <https://danhmuchanhchinh.nso.gov.vn/>) in force on 2026-11-24 — 34 provinces, 3,321 units. The file is the one
//! the S-Cart PHP plugin AddressVN ships, so both platforms store the same codes and data version.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-adr ADR-shop-address-bundled-vn-catalog

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The bundled catalog file.
pub const CATALOG_JSON: &[u8] = include_bytes!("../data/vn-admin-units.json");

/// Administrative prefixes dropped when names are compared without them (unaccented, lower case).
const NAME_PREFIXES: [&str; 7] = ["thanh pho", "tinh", "phuong", "xa", "thi tran", "dac khu", "tp"];

/// Key of the province index.
const PROVINCES: &str = "";

#[derive(Deserialize)]
struct RawUnit {
    code: String,
    name: String,
    #[serde(default)]
    wards: Vec<RawUnit>,
}

#[derive(Deserialize)]
struct RawCatalog {
    #[serde(default)]
    version: String,
    provinces: Vec<RawUnit>,
}

/// One administrative unit.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// Official code.
    pub code: String,
    /// Official name.
    pub name: String,
}

/// Name tiers, strict to loose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Accented,
    AccentedShort,
    Folded,
    FoldedShort,
}

type NameIndex = BTreeMap<(Tier, String), Vec<String>>;

/// The catalog with its indexes.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
#[derive(Debug, Clone)]
pub struct Catalog {
    version: String,
    provinces: Vec<Unit>,
    wards: BTreeMap<String, Vec<Unit>>,
    names: BTreeMap<String, NameIndex>,
}

/// Why the catalog file cannot be used.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogError(pub String);

impl Catalog {
    /// Parses a catalog file (`{version, provinces: [{code, name, wards: [{code, name}]}]}`).
    ///
    /// # Errors
    ///
    /// [`CatalogError`] when the file is not valid JSON or lists no province.
    pub fn parse(bytes: &[u8]) -> Result<Self, CatalogError> {
        let raw: RawCatalog = serde_json::from_slice(bytes).map_err(|e| CatalogError(e.to_string()))?;
        let mut provinces = Vec::new();
        let mut wards = BTreeMap::new();
        for province in raw.provinces {
            let code = province.code.trim().to_string();
            if code.is_empty() {
                continue;
            }
            let units: Vec<Unit> = province
                .wards
                .into_iter()
                .filter(|w| !w.code.trim().is_empty())
                .map(|w| Unit {
                    code: w.code.trim().to_string(),
                    name: w.name.trim().to_string(),
                })
                .collect();
            wards.insert(code.clone(), units);
            provinces.push(Unit {
                code,
                name: province.name.trim().to_string(),
            });
        }
        if provinces.is_empty() {
            return Err(CatalogError("the catalog lists no province".to_string()));
        }
        let mut names = BTreeMap::new();
        names.insert(PROVINCES.to_string(), index(&provinces));
        for (province, units) in &wards {
            names.insert(province.clone(), index(units));
        }
        Ok(Self {
            version: raw.version,
            provinces,
            wards,
            names,
        })
    }

    /// The bundled catalog, parsed on first use.
    ///
    /// # Errors
    ///
    /// [`CatalogError`] when the bundled file is broken (a release defect; the form then falls back to free text).
    pub fn bundled() -> Result<&'static Catalog, CatalogError> {
        static CATALOG: OnceLock<Result<Catalog, CatalogError>> = OnceLock::new();
        CATALOG
            .get_or_init(|| Catalog::parse(CATALOG_JSON))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Data version (the date the list was in force).
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Provinces in file order.
    pub fn provinces(&self) -> &[Unit] {
        &self.provinces
    }

    /// Wards of `province` in file order (empty for an unknown province).
    pub fn wards(&self, province: &str) -> &[Unit] {
        self.wards.get(province).map(Vec::as_slice).unwrap_or_default()
    }

    /// Number of wards of every province.
    pub fn unit_count(&self) -> usize {
        self.wards.values().map(Vec::len).sum()
    }

    /// The province with `code`, else the only one whose name matches `name`.
    pub fn find_province(&self, code: Option<&str>, name: Option<&str>) -> Option<&Unit> {
        self.find(&self.provinces, PROVINCES, code, name)
    }

    /// The ward of `province` with `code`, else the only one whose name matches `name`.
    pub fn find_ward(&self, province: &str, code: Option<&str>, name: Option<&str>) -> Option<&Unit> {
        let units = self.wards.get(province)?;
        self.find(units, province, code, name)
    }

    /// Code first; otherwise tiers from strict to loose, each answering only when exactly one unit has the key.
    /// A name typed without accents says nothing about them, so it skips the accented tiers.
    fn find<'a>(&self, units: &'a [Unit], index: &str, code: Option<&str>, name: Option<&str>) -> Option<&'a Unit> {
        let code = code.map(str::trim).unwrap_or_default();
        if !code.is_empty() {
            return units.iter().find(|u| u.code == code);
        }
        let name = name.unwrap_or_default();
        if fold(name, true).is_empty() {
            return None;
        }
        let keys = name_keys(name);
        let typed_without_accents = keys[0].1 == keys[2].1;
        let names = self.names.get(index)?;
        keys.into_iter()
            .filter(|(tier, _)| !(typed_without_accents && matches!(tier, Tier::Accented | Tier::AccentedShort)))
            .find_map(|key| match names.get(&key).map(Vec::as_slice) {
                Some([only]) => units.iter().find(|u| &u.code == only),
                _ => None,
            })
    }
}

/// Index of the name keys of `units`.
fn index(units: &[Unit]) -> NameIndex {
    let mut out: NameIndex = BTreeMap::new();
    for unit in units {
        for key in name_keys(&unit.name) {
            if !key.1.is_empty() {
                out.entry(key).or_default().push(unit.code.clone());
            }
        }
    }
    out
}

/// The four comparison keys of a name.
fn name_keys(name: &str) -> [(Tier, String); 4] {
    let accented = words(name);
    let folded = fold(name, false);
    let prefix_words = NAME_PREFIXES
        .iter()
        .find(|p| folded.starts_with(&format!("{p} ")))
        .map_or(0, |p| p.split(' ').count());
    let short = |text: &str| text.split(' ').skip(prefix_words).collect::<Vec<_>>().join(" ");
    [
        (Tier::Accented, accented.clone()),
        (Tier::AccentedShort, short(&accented)),
        (Tier::Folded, folded.clone()),
        (Tier::FoldedShort, short(&folded)),
    ]
}

/// Lower case, every run of characters other than letters and digits turned into one space (after composing
/// decomposed Vietnamese letters, as the S-Cart PHP plugin does with `Normalizer::FORM_C`).
fn words(name: &str) -> String {
    compose(name)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Decomposed (NFD) Vietnamese vowels and their precomposed (NFC) letter, generated with Python `unicodedata`.
const VIETNAMESE_NFC: [(&str, char); 132] = [
    ("\u{0041}\u{0300}", '\u{00c0}'),
    ("\u{0041}\u{0301}", '\u{00c1}'),
    ("\u{0041}\u{0302}", '\u{00c2}'),
    ("\u{0041}\u{0303}", '\u{00c3}'),
    ("\u{0045}\u{0300}", '\u{00c8}'),
    ("\u{0045}\u{0301}", '\u{00c9}'),
    ("\u{0045}\u{0302}", '\u{00ca}'),
    ("\u{0049}\u{0300}", '\u{00cc}'),
    ("\u{0049}\u{0301}", '\u{00cd}'),
    ("\u{004f}\u{0300}", '\u{00d2}'),
    ("\u{004f}\u{0301}", '\u{00d3}'),
    ("\u{004f}\u{0302}", '\u{00d4}'),
    ("\u{004f}\u{0303}", '\u{00d5}'),
    ("\u{0055}\u{0300}", '\u{00d9}'),
    ("\u{0055}\u{0301}", '\u{00da}'),
    ("\u{0059}\u{0301}", '\u{00dd}'),
    ("\u{0061}\u{0300}", '\u{00e0}'),
    ("\u{0061}\u{0301}", '\u{00e1}'),
    ("\u{0061}\u{0302}", '\u{00e2}'),
    ("\u{0061}\u{0303}", '\u{00e3}'),
    ("\u{0065}\u{0300}", '\u{00e8}'),
    ("\u{0065}\u{0301}", '\u{00e9}'),
    ("\u{0065}\u{0302}", '\u{00ea}'),
    ("\u{0069}\u{0300}", '\u{00ec}'),
    ("\u{0069}\u{0301}", '\u{00ed}'),
    ("\u{006f}\u{0300}", '\u{00f2}'),
    ("\u{006f}\u{0301}", '\u{00f3}'),
    ("\u{006f}\u{0302}", '\u{00f4}'),
    ("\u{006f}\u{0303}", '\u{00f5}'),
    ("\u{0075}\u{0300}", '\u{00f9}'),
    ("\u{0075}\u{0301}", '\u{00fa}'),
    ("\u{0079}\u{0301}", '\u{00fd}'),
    ("\u{0041}\u{0306}", '\u{0102}'),
    ("\u{0061}\u{0306}", '\u{0103}'),
    ("\u{0049}\u{0303}", '\u{0128}'),
    ("\u{0069}\u{0303}", '\u{0129}'),
    ("\u{0055}\u{0303}", '\u{0168}'),
    ("\u{0075}\u{0303}", '\u{0169}'),
    ("\u{004f}\u{031b}", '\u{01a0}'),
    ("\u{006f}\u{031b}", '\u{01a1}'),
    ("\u{0055}\u{031b}", '\u{01af}'),
    ("\u{0075}\u{031b}", '\u{01b0}'),
    ("\u{0041}\u{0323}", '\u{1ea0}'),
    ("\u{0061}\u{0323}", '\u{1ea1}'),
    ("\u{0041}\u{0309}", '\u{1ea2}'),
    ("\u{0061}\u{0309}", '\u{1ea3}'),
    ("\u{0041}\u{0302}\u{0301}", '\u{1ea4}'),
    ("\u{0061}\u{0302}\u{0301}", '\u{1ea5}'),
    ("\u{0041}\u{0302}\u{0300}", '\u{1ea6}'),
    ("\u{0061}\u{0302}\u{0300}", '\u{1ea7}'),
    ("\u{0041}\u{0302}\u{0309}", '\u{1ea8}'),
    ("\u{0061}\u{0302}\u{0309}", '\u{1ea9}'),
    ("\u{0041}\u{0302}\u{0303}", '\u{1eaa}'),
    ("\u{0061}\u{0302}\u{0303}", '\u{1eab}'),
    ("\u{0041}\u{0323}\u{0302}", '\u{1eac}'),
    ("\u{0061}\u{0323}\u{0302}", '\u{1ead}'),
    ("\u{0041}\u{0306}\u{0301}", '\u{1eae}'),
    ("\u{0061}\u{0306}\u{0301}", '\u{1eaf}'),
    ("\u{0041}\u{0306}\u{0300}", '\u{1eb0}'),
    ("\u{0061}\u{0306}\u{0300}", '\u{1eb1}'),
    ("\u{0041}\u{0306}\u{0309}", '\u{1eb2}'),
    ("\u{0061}\u{0306}\u{0309}", '\u{1eb3}'),
    ("\u{0041}\u{0306}\u{0303}", '\u{1eb4}'),
    ("\u{0061}\u{0306}\u{0303}", '\u{1eb5}'),
    ("\u{0041}\u{0323}\u{0306}", '\u{1eb6}'),
    ("\u{0061}\u{0323}\u{0306}", '\u{1eb7}'),
    ("\u{0045}\u{0323}", '\u{1eb8}'),
    ("\u{0065}\u{0323}", '\u{1eb9}'),
    ("\u{0045}\u{0309}", '\u{1eba}'),
    ("\u{0065}\u{0309}", '\u{1ebb}'),
    ("\u{0045}\u{0303}", '\u{1ebc}'),
    ("\u{0065}\u{0303}", '\u{1ebd}'),
    ("\u{0045}\u{0302}\u{0301}", '\u{1ebe}'),
    ("\u{0065}\u{0302}\u{0301}", '\u{1ebf}'),
    ("\u{0045}\u{0302}\u{0300}", '\u{1ec0}'),
    ("\u{0065}\u{0302}\u{0300}", '\u{1ec1}'),
    ("\u{0045}\u{0302}\u{0309}", '\u{1ec2}'),
    ("\u{0065}\u{0302}\u{0309}", '\u{1ec3}'),
    ("\u{0045}\u{0302}\u{0303}", '\u{1ec4}'),
    ("\u{0065}\u{0302}\u{0303}", '\u{1ec5}'),
    ("\u{0045}\u{0323}\u{0302}", '\u{1ec6}'),
    ("\u{0065}\u{0323}\u{0302}", '\u{1ec7}'),
    ("\u{0049}\u{0309}", '\u{1ec8}'),
    ("\u{0069}\u{0309}", '\u{1ec9}'),
    ("\u{0049}\u{0323}", '\u{1eca}'),
    ("\u{0069}\u{0323}", '\u{1ecb}'),
    ("\u{004f}\u{0323}", '\u{1ecc}'),
    ("\u{006f}\u{0323}", '\u{1ecd}'),
    ("\u{004f}\u{0309}", '\u{1ece}'),
    ("\u{006f}\u{0309}", '\u{1ecf}'),
    ("\u{004f}\u{0302}\u{0301}", '\u{1ed0}'),
    ("\u{006f}\u{0302}\u{0301}", '\u{1ed1}'),
    ("\u{004f}\u{0302}\u{0300}", '\u{1ed2}'),
    ("\u{006f}\u{0302}\u{0300}", '\u{1ed3}'),
    ("\u{004f}\u{0302}\u{0309}", '\u{1ed4}'),
    ("\u{006f}\u{0302}\u{0309}", '\u{1ed5}'),
    ("\u{004f}\u{0302}\u{0303}", '\u{1ed6}'),
    ("\u{006f}\u{0302}\u{0303}", '\u{1ed7}'),
    ("\u{004f}\u{0323}\u{0302}", '\u{1ed8}'),
    ("\u{006f}\u{0323}\u{0302}", '\u{1ed9}'),
    ("\u{004f}\u{031b}\u{0301}", '\u{1eda}'),
    ("\u{006f}\u{031b}\u{0301}", '\u{1edb}'),
    ("\u{004f}\u{031b}\u{0300}", '\u{1edc}'),
    ("\u{006f}\u{031b}\u{0300}", '\u{1edd}'),
    ("\u{004f}\u{031b}\u{0309}", '\u{1ede}'),
    ("\u{006f}\u{031b}\u{0309}", '\u{1edf}'),
    ("\u{004f}\u{031b}\u{0303}", '\u{1ee0}'),
    ("\u{006f}\u{031b}\u{0303}", '\u{1ee1}'),
    ("\u{004f}\u{031b}\u{0323}", '\u{1ee2}'),
    ("\u{006f}\u{031b}\u{0323}", '\u{1ee3}'),
    ("\u{0055}\u{0323}", '\u{1ee4}'),
    ("\u{0075}\u{0323}", '\u{1ee5}'),
    ("\u{0055}\u{0309}", '\u{1ee6}'),
    ("\u{0075}\u{0309}", '\u{1ee7}'),
    ("\u{0055}\u{031b}\u{0301}", '\u{1ee8}'),
    ("\u{0075}\u{031b}\u{0301}", '\u{1ee9}'),
    ("\u{0055}\u{031b}\u{0300}", '\u{1eea}'),
    ("\u{0075}\u{031b}\u{0300}", '\u{1eeb}'),
    ("\u{0055}\u{031b}\u{0309}", '\u{1eec}'),
    ("\u{0075}\u{031b}\u{0309}", '\u{1eed}'),
    ("\u{0055}\u{031b}\u{0303}", '\u{1eee}'),
    ("\u{0075}\u{031b}\u{0303}", '\u{1eef}'),
    ("\u{0055}\u{031b}\u{0323}", '\u{1ef0}'),
    ("\u{0075}\u{031b}\u{0323}", '\u{1ef1}'),
    ("\u{0059}\u{0300}", '\u{1ef2}'),
    ("\u{0079}\u{0300}", '\u{1ef3}'),
    ("\u{0059}\u{0323}", '\u{1ef4}'),
    ("\u{0079}\u{0323}", '\u{1ef5}'),
    ("\u{0059}\u{0309}", '\u{1ef6}'),
    ("\u{0079}\u{0309}", '\u{1ef7}'),
    ("\u{0059}\u{0303}", '\u{1ef8}'),
    ("\u{0079}\u{0303}", '\u{1ef9}'),
];

/// `name` with decomposed Vietnamese vowels (base letter + combining marks, as typed on some systems) composed.
fn compose(name: &str) -> String {
    static TABLE: OnceLock<BTreeMap<&'static str, char>> = OnceLock::new();
    let table = TABLE.get_or_init(|| VIETNAMESE_NFC.into_iter().collect());
    let combining = |c: char| ('\u{0300}'..='\u{036f}').contains(&c);
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len());
    let mut index = 0;
    while let Some(&first) = chars.get(index) {
        let end = chars[index + 1..]
            .iter()
            .position(|c| !combining(*c))
            .map_or(chars.len(), |offset| index + 1 + offset);
        let cluster: String = chars[index..end].iter().collect();
        match table.get(cluster.as_str()) {
            Some(composed) => out.push(*composed),
            None if end > index + 1 => out.push_str(&cluster),
            None => out.push(first),
        }
        index = end;
    }
    out
}

/// Lower case without Vietnamese diacritics, only `a-z0-9` words; `strip_prefix` drops an administrative prefix.
///
/// WHY a table and not a general transliteration: it must give exactly the keys of the S-Cart PHP plugin so the
/// same names match on both platforms (vectors `address-vn_match.json`).
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
pub fn fold(name: &str, strip_prefix: bool) -> String {
    let lowered = name.trim().to_lowercase();
    let mapped: String = lowered
        .chars()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .map(base_letter)
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                ' '
            }
        })
        .collect();
    let folded = mapped.split_whitespace().collect::<Vec<_>>().join(" ");
    if !strip_prefix {
        return folded;
    }
    for prefix in NAME_PREFIXES {
        if let Some(rest) = folded.strip_prefix(&format!("{prefix} ")) {
            return rest.to_string();
        }
    }
    folded
}

/// The base letter of a precomposed Vietnamese vowel or `đ`.
fn base_letter(c: char) -> char {
    const GROUPS: [(char, &str); 6] = [
        ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
        ('e', "èéẻẽẹêềếểễệ"),
        ('i', "ìíỉĩị"),
        ('o', "òóỏõọôồốổỗộơờớởỡợ"),
        ('u', "ùúủũụưừứửữự"),
        ('y', "ỳýỷỹỵ"),
    ];
    if c == 'đ' {
        return 'd';
    }
    GROUPS
        .iter()
        .find(|(_, letters)| letters.contains(c))
        .map_or(c, |(base, _)| *base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_drops_diacritics_punctuation_and_prefixes() {
        assert_eq!(fold("  Thành phố Hồ Chí Minh ", false), "thanh pho ho chi minh");
        assert_eq!(fold("Thành phố Hồ Chí Minh", true), "ho chi minh");
        assert_eq!(fold("Phường \nĐống Đa", true), "dong da");
        assert_eq!(fold("Xã Đắk Mil", false), "xa dak mil");
        assert_eq!(fold("Tỉnh", true), "tinh");
        assert_eq!(fold("Ha\u{0300}", false), "ha", "decomposed marks are dropped");
        assert_eq!(words("Phường  Ba-Đình"), "phường ba đình");
        assert_eq!(
            words("Xa\u{0303} Va\u{0306}n La\u{0306}ng"),
            "xã văn lăng",
            "decomposed input is composed first"
        );
        assert_eq!(compose("A\u{0302}\u{0300}"), "\u{1ea6}");
    }

    #[test]
    fn keys_come_in_tier_order_with_the_prefix_dropped() {
        let keys = name_keys("Thành phố Hà Nội");
        assert_eq!(keys[0], (Tier::Accented, "thành phố hà nội".to_string()));
        assert_eq!(keys[1], (Tier::AccentedShort, "hà nội".to_string()));
        assert_eq!(keys[2], (Tier::Folded, "thanh pho ha noi".to_string()));
        assert_eq!(keys[3], (Tier::FoldedShort, "ha noi".to_string()));
    }

    #[test]
    fn a_small_catalog_matches_by_code_then_unique_name() {
        let json = r#"{"version":"t","provinces":[{"code":"01","name":"Thành phố Hà Nội","wards":[
            {"code":"1","name":"Xã Văn Lang"},{"code":"2","name":"Xã Văn Lăng"},{"code":"3","name":"Phường Ba Đình"}]},
            {"code":" ","name":"skipped"}]}"#;
        let catalog = Catalog::parse(json.as_bytes()).expect("catalog");
        assert_eq!(catalog.provinces().len(), 1);
        assert_eq!(
            catalog.find_province(Some("01"), None).map(|u| u.code.as_str()),
            Some("01")
        );
        assert_eq!(
            catalog.find_province(Some("02"), Some("Hà Nội")),
            None,
            "a code decides"
        );
        assert_eq!(
            catalog.find_province(None, Some("ha noi")).map(|u| u.code.as_str()),
            Some("01")
        );
        assert_eq!(
            catalog
                .find_ward("01", None, Some("Xã Văn Lăng"))
                .map(|u| u.code.as_str()),
            Some("2")
        );
        assert_eq!(
            catalog.find_ward("01", None, Some("van lang")),
            None,
            "ambiguous without accents"
        );
        assert_eq!(
            catalog
                .find_ward("01", None, Some("Xa\u{0303} Va\u{0306}n La\u{0306}ng"))
                .map(|u| u.code.as_str()),
            Some("2"),
            "a decomposed name matches like the composed one"
        );
        assert_eq!(
            catalog.find_ward("01", None, Some("ba dinh")).map(|u| u.code.as_str()),
            Some("3")
        );
        assert_eq!(catalog.find_ward("99", Some("1"), None), None);
        assert_eq!(catalog.find_ward("01", None, Some("  ")), None);
        assert!(Catalog::parse(br#"{"provinces":[]}"#).is_err());
        assert!(Catalog::parse(b"nope").is_err());
    }
}
