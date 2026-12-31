//! The shop's records as the API tells them: every field there is, who sees it, and what a list can be asked.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-story US-CMP-api-v2-query-parameters
// @aidlc-story US-CMP-api-include-relations
// @aidlc-story US-api-commerce-product-purchase-data
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use gp247_core::compat_foundation::application::api::resource::{
    Audience, Field, Filter, Include, Resource, Test, Texts,
};

/// A product.
pub static PRODUCT: Resource = Resource {
    kind: "product",
    table: "gp247_shop_product",
    texts: Some(Texts {
        table: "gp247_shop_product_description",
        key: "product_id",
    }),
    fields: &[
        Field::text("id"),
        Field::text("sku"),
        Field::text("alias"),
        Field::words("name"),
        Field::words("keyword"),
        Field::words("description"),
        Field::words("content").on_detail(),
        Field::text("image"),
        Field::made("images", &[]),
        Field::made("price", &["price"]),
        Field::made("price_final", &["price"]),
        Field::text("tax_id"),
        Field::integer("kind"),
        Field::text("product_type"),
        Field::text("brand_id"),
        Field::made("category_ids", &[]),
        Field::number("minimum"),
        Field::number("weight"),
        Field::text("weight_class"),
        Field::number("length"),
        Field::number("width"),
        Field::number("height"),
        Field::text("length_class"),
        Field::date("date_available"),
        Field::text("store_id"),
        Field::time("created_at"),
        Field::time("updated_at"),
        Field::made("image_sizes", &["image"]),
        Field::made("stock_status", &["stock"]),
        Field::made("attributes", &[]),
        Field::number("cost").for_admin(),
        Field::number("stock").for_admin(),
        Field::number("sold").for_admin(),
        Field::integer("status").for_admin(),
        Field::integer("approve").for_admin(),
        Field::text("supplier_id").for_admin(),
        Field::integer("view").for_admin(),
    ],
    includes: &[
        Include {
            name: "images",
            resource: None,
            columns: &[],
            audience: Audience::Everyone,
        },
        Include {
            name: "brand",
            resource: Some(&BRAND),
            columns: &["brand_id"],
            audience: Audience::Everyone,
        },
        Include {
            name: "categories",
            resource: Some(&CATEGORY),
            columns: &[],
            audience: Audience::Everyone,
        },
    ],
    filters: &[
        Filter::new("category_id", Test::Own),
        Filter::new("brand_id", Test::TextIs("brand_id")),
        Filter::new("kind", Test::IntegerIs("kind")),
        Filter::new("product_type", Test::TextIs("product_type")),
        Filter::new("price_min", Test::AtLeast("price")),
        Filter::new("price_max", Test::AtMost("price")),
        Filter::new("status", Test::IntegerIs("status")).only_for(Audience::Admin),
        Filter::new("approve", Test::IntegerIs("approve")).only_for(Audience::Admin),
        Filter::new("supplier_id", Test::TextIs("supplier_id")).only_for(Audience::Admin),
    ],
    sorts: &["price", "created_at", "sort", "sku"],
};

/// A category.
pub static CATEGORY: Resource = Resource {
    kind: "category",
    table: "gp247_shop_category",
    texts: Some(Texts {
        table: "gp247_shop_category_description",
        key: "category_id",
    }),
    fields: &[
        Field::text("id"),
        Field::text("alias"),
        Field::words("name"),
        Field::words("keyword"),
        Field::words("description"),
        Field::text("image"),
        Field::text("parent"),
        Field::integer("top"),
        Field::integer("sort"),
        Field::integer("status"),
        Field::text("store_id"),
        Field::time("created_at"),
        Field::time("updated_at"),
    ],
    includes: &[],
    filters: &[
        Filter::new("parent", Test::TextIs("parent")),
        Filter::new("top", Test::IntegerIs("top")).only_for(Audience::Public),
        Filter::new("status", Test::IntegerIs("status")).only_for(Audience::Admin),
    ],
    sorts: &["sort", "created_at"],
};

/// A brand.
pub static BRAND: Resource = Resource {
    kind: "brand",
    table: "gp247_shop_brand",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("name"),
        Field::text("alias"),
        Field::text("image"),
        Field::text("url"),
        Field::integer("sort"),
        Field::integer("status"),
        Field::text("store_id"),
        Field::time("created_at"),
        Field::time("updated_at"),
    ],
    includes: &[],
    filters: &[Filter::new("status", Test::IntegerIs("status")).only_for(Audience::Admin)],
    sorts: &["sort", "name"],
};

/// A supplier, for administrators.
pub static SUPPLIER: Resource = Resource {
    kind: "supplier",
    table: "gp247_shop_supplier",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("name"),
        Field::text("alias"),
        Field::text("email"),
        Field::text("phone"),
        Field::text("image"),
        Field::text("address"),
        Field::text("url"),
        Field::integer("sort"),
        Field::integer("status"),
        Field::text("store_id"),
        Field::time("created_at"),
        Field::time("updated_at"),
    ],
    includes: &[],
    filters: &[Filter::new("status", Test::IntegerIs("status"))],
    sorts: &["sort", "name"],
};

/// A customer.
pub static CUSTOMER: Resource = Resource {
    kind: "customer",
    table: "gp247_shop_customer",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("first_name"),
        Field::text("last_name"),
        Field::text("first_name_kana"),
        Field::text("last_name_kana"),
        Field::text("email"),
        Field::text("phone"),
        Field::optional_integer("sex"),
        Field::date("birthday"),
        Field::text("company"),
        Field::text("country"),
        Field::text("postcode"),
        Field::text("city"),
        Field::text("district"),
        Field::text("ward"),
        Field::text("address1"),
        Field::text("address2"),
        Field::text("address3"),
        Field::integer("status"),
        Field::integer("group"),
        Field::time("created_at"),
        Field::time("updated_at"),
        Field::text("store_id").for_admin(),
        Field::time("email_verified_at").for_admin(),
    ],
    includes: &[],
    filters: &[
        Filter::new("status", Test::IntegerIs("status")),
        Filter::new("group", Test::IntegerIs("group")),
    ],
    sorts: &["created_at", "email"],
};

/// An address of a customer.
pub static CUSTOMER_ADDRESS: Resource = Resource {
    kind: "address",
    table: "gp247_shop_customer_address",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("first_name"),
        Field::text("last_name"),
        Field::text("first_name_kana"),
        Field::text("last_name_kana"),
        Field::text("phone"),
        Field::text("country"),
        Field::text("postcode"),
        Field::text("city"),
        Field::text("district"),
        Field::text("ward"),
        Field::text("address1"),
        Field::text("address2"),
        Field::text("address3"),
        Field::made("is_default", &[]),
        Field::time("created_at"),
        Field::time("updated_at"),
    ],
    includes: &[],
    filters: &[],
    sorts: &[],
};

/// An order.
pub static ORDER: Resource = Resource {
    kind: "order",
    table: "gp247_shop_order",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("customer_id"),
        Field::integer("status"),
        Field::integer("payment_status"),
        Field::integer("shipping_status"),
        Field::text("currency"),
        Field::number("exchange_rate"),
        Field::number("subtotal"),
        Field::number("tax"),
        Field::number("shipping"),
        Field::number("discount"),
        Field::number("other_fee"),
        Field::number("total"),
        Field::number("received"),
        Field::number("balance"),
        Field::text("first_name"),
        Field::text("last_name"),
        Field::text("email"),
        Field::text("phone"),
        Field::text("company"),
        Field::text("country"),
        Field::text("postcode"),
        Field::text("city"),
        Field::text("district"),
        Field::text("ward"),
        Field::text("address1"),
        Field::text("address2"),
        Field::text("address3"),
        Field::text("comment"),
        Field::text("payment_method"),
        Field::text("shipping_method"),
        Field::text("store_id"),
        Field::made("details", &[]),
        Field::made("totals", &[]),
        Field::time("created_at"),
        Field::time("updated_at"),
        Field::text("ip").for_admin(),
        Field::text("user_agent").for_admin(),
        Field::text("device_type").for_admin(),
        Field::text("domain").for_admin(),
        Field::text("transaction").for_admin(),
    ],
    includes: &[
        Include {
            name: "transactions",
            resource: Some(&TRANSACTION),
            columns: &[],
            audience: Audience::Admin,
        },
        Include {
            name: "histories",
            resource: Some(&HISTORY),
            columns: &[],
            audience: Audience::Admin,
        },
    ],
    filters: &[
        Filter::new("status", Test::IntegerIs("status")),
        Filter::new("payment_status", Test::IntegerIs("payment_status")).only_for(Audience::Admin),
        Filter::new("shipping_status", Test::IntegerIs("shipping_status")).only_for(Audience::Admin),
        Filter::new("customer_id", Test::TextIs("customer_id")).only_for(Audience::Admin),
    ],
    sorts: &["created_at", "total"],
};

/// A line of an order.
pub static ORDER_LINE: Resource = Resource {
    kind: "detail",
    table: "gp247_shop_order_detail",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("product_id"),
        Field::text("sku"),
        Field::text("name"),
        Field::number("price"),
        Field::number("qty"),
        Field::number("discount"),
        Field::number("tax"),
        Field::number("tax_rate"),
        Field::number("total_price"),
        Field::text("attribute"),
    ],
    includes: &[],
    filters: &[],
    sorts: &[],
};

/// A row of the totals of an order.
pub static ORDER_TOTAL: Resource = Resource {
    kind: "total",
    table: "gp247_shop_order_total",
    texts: None,
    fields: &[
        Field::text("code"),
        Field::text("title"),
        Field::number("value"),
        Field::text("text"),
    ],
    includes: &[],
    filters: &[],
    sorts: &[],
};

/// Money received or paid back for an order.
pub static TRANSACTION: Resource = Resource {
    kind: "transaction",
    table: "gp247_shop_order_transaction",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("type"),
        Field::number("amount"),
        Field::text("currency"),
        Field::text("method"),
        Field::text("gateway_transaction_id"),
        Field::time("paid_at"),
        Field::time("created_at"),
    ],
    includes: &[],
    filters: &[],
    sorts: &[],
};

/// What happened to an order.
pub static HISTORY: Resource = Resource {
    kind: "history",
    table: "gp247_shop_order_history",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("content"),
        Field::integer("order_status_id"),
        Field::text("admin_id"),
        Field::text("customer_id"),
        Field::time_of("created_at", "add_date"),
    ],
    includes: &[],
    filters: &[],
    sorts: &[],
};
