//! The Vietnamese address provider: province (list) → ward (list under the province), options per level and
//! matching by code or name (S-Cart PHP `VietnamAddressProvider`).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-story US-shop-address-dependent-select
// @aidlc-adr ADR-shop-address-bundled-vn-catalog

use std::collections::BTreeMap;

use gp247_shop::address::{
    AddressComponent, AddressOption, AddressProvider, AddressSchema, ComponentInput, ComponentKind,
    ListsAddressOptions, MatchedComponent, NormalizedAddress, ProviderError, ProviderFuture, ProviderTranslation,
};

use crate::catalog::{Catalog, Unit};

/// Country served.
pub const COUNTRY: &str = "VN";

/// Translation keys of the provider.
pub mod keys {
    /// Label of the province level.
    pub const PROVINCE: &str = "plugin.address_vn.province";
    /// Label of the ward level.
    pub const WARD: &str = "plugin.address_vn.ward";
    /// The province is not in the list.
    pub const UNKNOWN_PROVINCE: &str = "plugin.address_vn.unknown_province";
    /// The ward does not belong to the province.
    pub const UNKNOWN_WARD: &str = "plugin.address_vn.unknown_ward";
}

/// Labels and messages in vi / en / ja (the texts of the S-Cart PHP plugin).
const TRANSLATIONS: [ProviderTranslation; 12] = [
    t(keys::PROVINCE, "Tỉnh/Thành phố", "vi"),
    t(keys::PROVINCE, "Province / City", "en"),
    t(keys::PROVINCE, "省・中央直轄市", "ja"),
    t(keys::WARD, "Phường/Xã", "vi"),
    t(keys::WARD, "Ward / Commune", "en"),
    t(keys::WARD, "坊・社", "ja"),
    t(keys::UNKNOWN_PROVINCE, "Tỉnh/thành phố không có trong danh mục.", "vi"),
    t(
        keys::UNKNOWN_PROVINCE,
        "This province or city is not in the list.",
        "en",
    ),
    t(keys::UNKNOWN_PROVINCE, "この省・中央直轄市は一覧にありません。", "ja"),
    t(
        keys::UNKNOWN_WARD,
        "Phường/xã không thuộc tỉnh/thành phố đã chọn.",
        "vi",
    ),
    t(
        keys::UNKNOWN_WARD,
        "This ward or commune does not belong to the selected province or city.",
        "en",
    ),
    t(
        keys::UNKNOWN_WARD,
        "この坊・社は選択した省・中央直轄市に属していません。",
        "ja",
    ),
];

const fn t(key: &'static str, text: &'static str, locale: &'static str) -> ProviderTranslation {
    ProviderTranslation { key, text, locale }
}

/// Provider over a catalog (the bundled one in the application, a fixture in tests).
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
pub struct VietnamAddressProvider {
    catalog: Result<&'static Catalog, String>,
}

impl VietnamAddressProvider {
    /// Provider over the bundled catalog.
    pub fn bundled() -> Self {
        Self {
            catalog: Catalog::bundled().map_err(|e| e.0),
        }
    }

    /// Provider over `catalog`.
    pub fn with(catalog: &'static Catalog) -> Self {
        Self { catalog: Ok(catalog) }
    }

    fn catalog(&self) -> Result<&'static Catalog, ProviderError> {
        self.catalog
            .clone()
            .map_err(|e| ProviderError(format!("AddressVN catalog unusable: {e}")))
    }

    fn schema_now(&self) -> Result<AddressSchema, ProviderError> {
        let catalog = self.catalog()?;
        Ok(AddressSchema {
            country: COUNTRY.to_string(),
            data_version: catalog.version().to_string(),
            components: vec![
                AddressComponent::new("province", keys::PROVINCE, ComponentKind::List),
                AddressComponent::new("ward", keys::WARD, ComponentKind::List).under("province"),
            ],
            default_mapping: BTreeMap::from([
                ("city".to_string(), "province".to_string()),
                ("ward".to_string(), "ward".to_string()),
            ]),
            default_editable: Vec::new(),
        })
    }

    fn normalize_now(&self, components: &BTreeMap<String, ComponentInput>) -> Result<NormalizedAddress, ProviderError> {
        let catalog = self.catalog()?;
        let mut out = NormalizedAddress::default();
        let province = components.get("province").and_then(|p| {
            let found = catalog.find_province(p.code.as_deref(), p.name.as_deref());
            if found.is_none() {
                out.errors.insert("province".into(), keys::UNKNOWN_PROVINCE.into());
            }
            found
        });
        if let Some(province) = province {
            out.components.insert("province".into(), matched(province));
        }
        if let Some(ward) = components.get("ward") {
            let found = province.and_then(|p| catalog.find_ward(&p.code, ward.code.as_deref(), ward.name.as_deref()));
            match found {
                Some(unit) => {
                    out.components.insert("ward".into(), matched(unit));
                }
                None => {
                    out.errors.insert("ward".into(), keys::UNKNOWN_WARD.into());
                }
            }
        }
        Ok(out)
    }

    fn options_now(&self, component: &str, parent: Option<&str>) -> Result<Vec<AddressOption>, ProviderError> {
        let catalog = self.catalog()?;
        let units = match (component, parent) {
            ("province", _) => catalog.provinces(),
            ("ward", Some(province)) => catalog.wards(province),
            _ => &[],
        };
        Ok(units
            .iter()
            .map(|u| AddressOption {
                code: u.code.clone(),
                name: u.name.clone(),
            })
            .collect())
    }
}

fn matched(unit: &Unit) -> MatchedComponent {
    MatchedComponent {
        code: unit.code.clone(),
        name: unit.name.clone(),
    }
}

impl AddressProvider for VietnamAddressProvider {
    fn countries(&self) -> &[&'static str] {
        &[COUNTRY]
    }

    fn schema<'a>(&'a self, _country: &'a str) -> ProviderFuture<'a, AddressSchema> {
        Box::pin(std::future::ready(self.schema_now()))
    }

    fn normalize<'a>(
        &'a self,
        _country: &'a str,
        components: &'a BTreeMap<String, ComponentInput>,
        _locale: &'a str,
    ) -> ProviderFuture<'a, NormalizedAddress> {
        Box::pin(std::future::ready(self.normalize_now(components)))
    }

    fn options(&self) -> Option<&dyn ListsAddressOptions> {
        Some(self)
    }

    fn translations(&self) -> &'static [ProviderTranslation] {
        &TRANSLATIONS
    }
}

impl ListsAddressOptions for VietnamAddressProvider {
    fn options<'a>(
        &'a self,
        _country: &'a str,
        component: &'a str,
        parent: Option<&'a str>,
        _locale: &'a str,
    ) -> ProviderFuture<'a, Vec<AddressOption>> {
        Box::pin(std::future::ready(self.options_now(component, parent)))
    }
}
