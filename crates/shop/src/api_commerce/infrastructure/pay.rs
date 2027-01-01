//! How an application takes its shopper through paying an order: nothing to do, or a page of the gateway to open. The money is
//! recorded when the gateway confirms it, never by what an application sends.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-hosted-payment

use gp247_core::admin_shell::application::translator::translator;
use serde_json::{Value, json};

use crate::ShopConfig;
use crate::api_commerce::application::orders::ApiOrder;
use crate::api_commerce::application::return_url::is_allowed;
use crate::payment_request::application::gateway_flow::{issue_link, remember_return, return_of, start_collect};
use crate::payment_request::application::public_link::{LinkCipher, token_of};
use crate::payment_request::application::records::{RequestRow, find_request};
use crate::payment_request::application::service::PaymentContext;
use crate::payment_request::infrastructure::pay::{link_page_available, link_url};
use crate::shop_admin::application::order::place::request_again;
use crate::storefront::application::customer_orders::payability;
use crate::storefront::application::order_view::order_view;

/// Value of the query `back` that tells a payer coming back from the gateway from one who opens the payment page.
pub const FROM_GATEWAY: &str = "app";

/// Whether a payer can be given a page of the site to come back to.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-hosted-payment
pub async fn links_work() -> laravel::Result<bool> {
    let cipher = laravel::resolve::<LinkCipher>().await?;
    Ok(link_page_available() && cipher.0.encrypt("link").is_ok())
}

/// `address` when the owner of the site lets payers be sent there.
fn allowed(address: &str) -> Option<&str> {
    let config = laravel::config();
    let listed = &config.section::<ShopConfig>().payment_return_urls;
    Some(address).filter(|address| is_allowed(address, listed))
}

/// Where the payer of `row` goes when they come back from the gateway: the application, when it asked for it and still may.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-hosted-payment
pub fn application_of(row: &RequestRow) -> Option<String> {
    let asked = return_of(row.metadata.as_deref())?;
    allowed(&asked).map(str::to_owned)
}

/// The page of the gateway for what `order` still owes; `None` when it cannot be paid now.
async fn page_of(order: &ApiOrder, return_url: &str) -> laravel::Result<Option<String>> {
    let Some(view) = order_view(&order.id, &translator().await?).await? else {
        return Ok(None);
    };
    if !payability(&view).await?.can_pay {
        return Ok(None);
    }
    let context = PaymentContext::load().await?;
    let Ok(request) = request_again(&context, &order.store(), &view).await? else {
        return Ok(None);
    };
    if let Some(address) = allowed(return_url) {
        remember_return(request, address).await?;
    }
    let Some(row) = find_request(request, None).await? else {
        return Ok(None);
    };
    let cipher = laravel::resolve::<LinkCipher>().await?;
    let token = match token_of(&cipher, &row) {
        Some(token) => token,
        None => match issue_link(&context, &cipher, &row, "0").await? {
            Ok(token) => token,
            Err(_) => return Ok(None),
        },
    };
    let back = format!("{}?back={FROM_GATEWAY}", link_url(&token)?);
    let opened = start_collect(&context, &row, &view.payment_key, &back).await?;
    Ok(opened.ok().map(|session| session.redirect_url))
}

/// How `order` is paid: `{type: none}`, or `{type: hosted, url}`. A gateway that fails leaves the order as it is and the address
/// `null`: the application sends the same request again.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-hosted-payment
pub async fn how(order: &ApiOrder, return_url: &str) -> laravel::Result<Value> {
    if !order.is_hosted().await? {
        return Ok(json!({ "type": "none" }));
    }
    let url = match page_of(order, return_url).await {
        Ok(url) => url,
        Err(error) => {
            // WHY not failed: the order is made; an error here would have the shopper order again.
            laravel::report(error);
            None
        }
    };
    Ok(json!({ "type": "hosted", "url": url }))
}
