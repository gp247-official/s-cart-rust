//! Serves the public files of an installed template package at `/theme-assets/<key>/<version>/<path>`, and those of a
//! declarative plugin at `/plugin-assets/<key>/<version>/<path>` while the plugin runs for the store. An address that
//! carries the mark of the contents (`?id=…`, as `asset()` prints it) is kept by browsers for a year; any other is
//! checked with the server at every use. The framework serves the files of crates by the same rule.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

use std::path::PathBuf;

use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use laravel::http::{IntoResponse, Request, Response, StatusCode};
use laravel::prelude::*;

use crate::frontend_template_dev::application::asset_marks::mark_of;
use crate::frontend_template_dev::application::render::ThemeEngine;
use crate::frontend_template_dev::application::theme_engine::public_file;
use crate::frontend_template_dev::domain::package_rules::asset_content_type;

/// For an address that names the contents: another file has another address, so browsers and proxies may keep it.
const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
/// For any other address: kept, but asked about before every use.
const CACHE_CHECKED: &str = "no-cache";
/// SVG may carry scripts; served sandboxed so opening one directly cannot run them.
const SVG_POLICY: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'";

/// What a browser says of the file it asks for.
struct Asked {
    /// The mark in the address.
    mark: Option<String>,
    /// The `If-None-Match` list: the tags of the copies it holds.
    held: Option<String>,
}

impl Asked {
    /// Reads `request`.
    fn by(request: &Request) -> Self {
        let query = request.uri().query().unwrap_or_default();
        Self {
            mark: query
                .split('&')
                .find_map(|pair| pair.strip_prefix("id="))
                .map(String::from),
            held: request.header("if-none-match").map(String::from),
        }
    }

    /// Whether the browser holds the copy with `tag`.
    fn holds(&self, tag: &str) -> bool {
        self.held
            .iter()
            .flat_map(|list| list.split(','))
            .map(str::trim)
            .any(|held| held == "*" || held.trim_start_matches("W/") == tag)
    }
}

/// One file under `public/` of the installed version `version` of template `key`.
///
/// # Errors
///
/// `404` when the template or that version is not the installed one, or the path is not an allowed file
/// inside the package; the engine cannot be resolved.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub async fn show(
    engine: Inject<ThemeEngine>,
    Params((key, version, path)): Params<(String, String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let index = engine.installed().await;
    let Some(package) = index.get(&key).filter(|package| package.version.as_str() == version) else {
        return Err(laravel::abort(404));
    };
    serve(&key, package.root.clone(), path, Asked::by(&request)).await
}

/// One file under `public/` of the running version `version` of declarative plugin `key`.
///
/// # Errors
///
/// `404` when the plugin does not run for the store of the request or runs another version, or the path is not an
/// allowed file inside the package.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn show_plugin(
    Params((key, version, path)): Params<(String, String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    // WHY not injected: an application without the plugin manager has no plugins, which is a 404 and not an error.
    let (Some(store), Ok(active)) = (current_store(), laravel::resolve::<ActiveExtensions>().await) else {
        return Err(laravel::abort(404));
    };
    let snapshot = active.current().await;
    let Some(plugin) = snapshot
        .plugin(&key, &store)
        .filter(|plugin| plugin.version.as_str() == version)
    else {
        return Err(laravel::abort(404));
    };
    serve(&key, plugin.path.clone(), path, Asked::by(&request)).await
}

/// File `path` under `public/` of the package `key` whose version is in `root`.
async fn serve(key: &str, root: PathBuf, path: String, asked: Asked) -> laravel::Result<Response> {
    let Some(content_type) = asset_content_type(&path) else {
        return Err(laravel::abort(404));
    };
    // WHY the blocking pool: resolving the file canonicalizes paths and reads metadata; the mark hashes the contents.
    let read = tokio::task::spawn_blocking(move || {
        let file = public_file(&root, &path)?;
        let bytes = std::fs::read(&file).map_err(|error| (error, path));
        Some(bytes.map(|bytes| (mark_of(&bytes), bytes)))
    })
    .await;
    let (mark, bytes) = match read {
        Ok(Some(Ok(marked))) => marked,
        Ok(Some(Err((error, path)))) => {
            tracing::warn!(%error, package = %key, path, "asset of a package unreadable");
            return Err(laravel::abort(404));
        }
        Ok(None) | Err(_) => return Err(laravel::abort(404)),
    };
    // WHY compared with the contents just read: an address of an earlier file must never be kept with the new one.
    let cache = if asked.mark.as_deref() == Some(mark.as_str()) {
        CACHE_IMMUTABLE
    } else {
        CACHE_CHECKED
    };
    let tag = format!("\"{mark}\"");
    let caching = [("etag", tag.as_str()), ("cache-control", cache)];
    if asked.holds(&tag) {
        return Ok(StatusCode::NOT_MODIFIED.with_headers(caching));
    }
    let response = bytes
        .with_headers(caching)
        .with_headers([("content-type", content_type), ("x-content-type-options", "nosniff")]);
    Ok(if content_type.starts_with("image/svg") {
        response.with_header("content-security-policy", SVG_POLICY)
    } else {
        response
    })
}
