//! The sandboxed Jinja engine of storefront themes: an empty MiniJinja environment with a closed allowlist,
//! a loader locked to the theme sources, and limits on work, output and time.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-theme-sandbox-engine

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gp247_core::kernel::{Currency, Locale};
use laravel::numeric::Decimal;
use minijinja::value::{Enumerator, Kwargs, Object, Rest, Value, ValueKind};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Output, State, UndefinedBehavior};
use serde::{Deserialize, Serialize};

use super::asset_marks::marked;
use super::plugin_context::PluginPackage;
use super::routes::RouteArgs;
use super::sandbox_filters::{add_builtins, check_printable};
use super::theme_host::DRY_RUN_URL;
use crate::frontend_template_dev::domain::escape::escape_html;
use crate::frontend_template_dev::domain::manifest::TemplateManifest;
use crate::frontend_template_dev::domain::package_rules::{MAX_FILE_BYTES, asset_content_type, plain_path, view_name};
use crate::frontend_template_dev::domain::version::TemplateVersion;

pub use super::theme_host::{EngineServices, ThemeHost};
pub use crate::frontend_template_dev::domain::data_map::STATE_KEY;

/// Builtin filters of MiniJinja 2.24 kept in the sandbox (`safe`, `pprint` and `debug` are left out on purpose).
const BUILTIN_FILTERS: [&str; 44] = [
    "abs",
    "attr",
    "batch",
    "bool",
    "chain",
    "count",
    "d",
    "default",
    "dictsort",
    "first",
    "float",
    "format",
    "groupby",
    "indent",
    "int",
    "items",
    "join",
    "last",
    "length",
    "lines",
    "list",
    "lower",
    "map",
    "max",
    "min",
    "reject",
    "replace",
    "reverse",
    "round",
    "select",
    "slice",
    "sort",
    "split",
    "string",
    "sum",
    "title",
    "tojson",
    "trim",
    "unique",
    "upper",
    "urlencode",
    "zip",
    "e",
    "escape",
];

/// Functions templates may call.
pub const ALLOWED_FUNCTIONS: [&str; 7] = ["t", "route", "asset", "csrf_field", "range", "dict", "namespace"];

/// Filters templates may use (builtins plus `money`).
pub fn allowed_filters() -> impl Iterator<Item = &'static str> {
    BUILTIN_FILTERS.into_iter().chain(["money"])
}

/// Tests templates may use.
pub const ALLOWED_TESTS: [&str; 29] = [
    "boolean", "defined", "eq", "equalto", "escaped", "even", "false", "filter", "float", "ge", "gt", "in", "integer",
    "iterable", "le", "lower", "lt", "mapping", "ne", "none", "number", "odd", "safe", "sameas", "sequence", "string",
    "test", "true", "upper",
];

/// Limits of one render.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineLimits {
    /// Instructions one render may run before it stops.
    pub fuel: u64,
    /// Deepest nesting of includes, macros and blocks.
    pub recursion_limit: usize,
    /// Largest output, in bytes.
    pub max_output_bytes: usize,
    /// Longest time the caller waits for a render.
    pub timeout: Duration,
}

/// Default fuel: about 20 times what the heaviest platform base screen uses (2 392 measured with a busy store);
/// `GP247_THEME_FUEL` raises it for heavier templates.
pub const DEFAULT_FUEL: u64 = 50_000;
/// Default recursion limit.
pub const DEFAULT_RECURSION_LIMIT: usize = 64;
/// Default output cap (5 MB).
pub const DEFAULT_MAX_OUTPUT: usize = 5 * 1024 * 1024;
/// Default timeout in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 2000;

impl Default for EngineLimits {
    fn default() -> Self {
        Self {
            fuel: DEFAULT_FUEL,
            recursion_limit: DEFAULT_RECURSION_LIMIT,
            max_output_bytes: DEFAULT_MAX_OUTPUT,
            timeout: Duration::from_millis(DEFAULT_TIMEOUT_MS),
        }
    }
}

/// Where a package comes from, which decides where it renders.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PackageOrigin {
    /// Installed by the site owner; its views compile and render only in a sandbox process.
    Installed,
    /// Compiled into the binary by the product.
    Shipped,
}

/// An installed template package: `<storage>/<key>/<version>/` with `gp247.json`, `views/`, `public/`.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPackage {
    /// Template key.
    pub key: String,
    /// Installed version.
    pub version: TemplateVersion,
    /// Directory of this version.
    pub root: PathBuf,
    /// Default values of the package options (`theme.options`).
    pub options: BTreeMap<String, serde_json::Value>,
    /// Where it comes from.
    pub origin: PackageOrigin,
}

impl InstalledPackage {
    /// The package described by `manifest` with its files in `root`; `None` when the version is invalid. Its origin is
    /// [`PackageOrigin::Installed`] until [`Self::shipped`] says otherwise, so nothing is trusted by omission.
    pub fn from_manifest(manifest: &TemplateManifest, root: PathBuf) -> Option<Self> {
        Some(Self {
            key: manifest.config_key.clone(),
            version: manifest.template_version()?,
            root,
            options: manifest
                .jinja
                .iter()
                .flat_map(|jinja| &jinja.options)
                .map(|option| (option.key.clone(), option.default.clone()))
                .collect(),
            origin: PackageOrigin::Installed,
        })
    }

    /// The same package marked as compiled into the binary.
    #[must_use]
    pub fn shipped(self) -> Self {
        Self {
            origin: PackageOrigin::Shipped,
            ..self
        }
    }

    /// Source of view `name` (`screen/home.html`) when the package has a readable copy of its own; a copy that cannot
    /// be read is logged. Blocking I/O.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
    pub fn view_source(&self, name: &str) -> Option<String> {
        self.read_view(name).unwrap_or_else(|error| {
            tracing::warn!(template = self.key, %error, "a view of the template could not be read");
            None
        })
    }

    /// Reads view `name` (already checked by [`view_name`]) from `views/`, refusing anything that resolves outside
    /// it (a symbolic link) or exceeds the file size limit.
    fn read_view(&self, name: &str) -> Result<Option<String>, Error> {
        let Some(path) = contained_file(&self.root.join("views"), name) else {
            return Ok(None);
        };
        std::fs::read_to_string(&path).map(Some).map_err(|error| {
            Error::new(
                ErrorKind::InvalidOperation,
                format!("view `{name}` cannot be read: {error}"),
            )
        })
    }

    /// The file of asset `path` under `public/`, when it exists, has an allowed extension and stays inside.
    pub fn asset_file(&self, path: &str) -> Option<PathBuf> {
        public_file(&self.root, path)
    }
}

/// The file of asset `path` under `public/` of the package in `root`, when it exists, has an allowed extension and
/// stays inside. Blocking I/O.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn public_file(root: &Path, path: &str) -> Option<PathBuf> {
    let path = plain_path(path)?;
    asset_content_type(path)?;
    contained_file(&root.join("public"), path)
}

/// `root/relative` when it is a regular file no larger than the file limit whose canonical path stays under the
/// canonical `root` (so a symbolic link cannot point outside).
fn contained_file(root: &Path, relative: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let file = root.join(relative).canonicalize().ok()?;
    let metadata = std::fs::metadata(&file).ok()?;
    (file.starts_with(&root) && metadata.is_file() && metadata.len() <= MAX_FILE_BYTES).then_some(file)
}

/// One place views are looked up in: an installed package, or the platform base screens.
#[derive(Debug, Clone)]
pub enum ThemeSource {
    /// An installed package.
    Package(InstalledPackage),
    /// The base screens, read through the host.
    Base,
}

impl ThemeSource {
    /// Reads view `name` from this source.
    fn read(&self, host: &dyn ThemeHost, name: &str) -> Result<Option<String>, Error> {
        match self {
            Self::Package(package) => package.read_view(name),
            Self::Base => host.base_view(name).map_err(invalid),
        }
    }
}

/// Per-render state, passed to functions through the hidden context key [`STATE_KEY`].
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Clone, Serialize, Deserialize)]
pub struct RenderState {
    /// Language of the page.
    pub locale: Locale,
    /// CSRF token of the session, for `csrf_field()`.
    pub csrf_token: Option<String>,
    /// Display currency, for `|money`.
    pub currency: Option<Currency>,
    /// Package being rendered, for `asset()`.
    pub package: Option<InstalledPackage>,
    /// Declarative plugin whose part is being rendered: `asset()` then finds its files, not those of the package.
    pub plugin: Option<PluginPackage>,
    /// Validation dry run: URL helpers check their input and print `#` without needing a request.
    pub dry_run: bool,
}

impl fmt::Debug for RenderState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // WHY: never print the CSRF token.
        f.debug_struct("RenderState")
            .field("locale", &self.locale.as_str())
            .field("package", &self.package.as_ref().map(|p| (&p.key, p.version.as_str())))
            .finish_non_exhaustive()
    }
}

impl Object for RenderState {
    fn get_value(self: &Arc<Self>, _key: &Value) -> Option<Value> {
        None
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::NonEnumerable
    }

    fn render(self: &Arc<Self>, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

/// Pre-rendered markup by name (`blocks.top`, `hooks.shop_product_detail_bottom`); a name with nothing prints an
/// empty string instead of failing.
#[derive(Debug, Default)]
pub struct RenderedSlots(pub BTreeMap<String, String>);

impl Object for RenderedSlots {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let name = key.as_str()?;
        Some(Value::from_safe_string(self.0.get(name).cloned().unwrap_or_default()))
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Values(self.0.keys().map(|key| Value::from(key.as_str())).collect())
    }
}

/// Builds the sandboxed environment of a source chain: views come from the first source that has them.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn build_environment(
    sources: Arc<[ThemeSource]>,
    limits: &EngineLimits,
    host: Arc<dyn ThemeHost>,
) -> Environment<'static> {
    let mut env = Environment::empty();
    let views = host.clone();
    env.set_loader(move |name| {
        let Some(name) = view_name(name) else {
            return Ok(None);
        };
        for source in sources.iter() {
            if let Some(text) = source.read(views.as_ref(), name)? {
                return Ok(Some(text));
            }
        }
        Ok(None)
    });
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    env.set_undefined_behavior(UndefinedBehavior::SemiStrict);
    env.set_debug(host.debug());
    env.set_formatter(format_value);
    env.set_fuel(Some(limits.fuel));
    env.set_recursion_limit(limits.recursion_limit);
    add_builtins(&mut env);
    env.add_filter("e", escape_filter);
    env.add_filter("escape", escape_filter);
    add_platform_functions(&mut env, &host);
    env
}

/// Registers the platform functions (`t`, `route`, `asset`, `csrf_field`) and the `|money` filter.
fn add_platform_functions(env: &mut Environment<'static>, host: &Arc<dyn ThemeHost>) {
    add_translation_function(env, host.clone());
    add_route_function(env, host.clone());
    add_asset_functions(env, host.clone());
    add_money_filter(env);
}

/// `t(key, **params)`: the translation of `key` in the page language (the key itself without translations).
fn add_translation_function(env: &mut Environment<'static>, host: Arc<dyn ThemeHost>) {
    env.add_function(
        "t",
        move |state: &State, key: String, kwargs: Kwargs| -> Result<String, Error> {
            let render = render_state(state)?;
            let mut params = Vec::new();
            for name in kwargs.args() {
                params.push((name.to_string(), kwargs.get::<Value>(name)?.to_string()));
            }
            kwargs.assert_all_used()?;
            let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
            Ok(host.translate(&render.locale, &key, &borrowed))
        },
    );
}

/// `route(name, *args, **params)`: URL of a published storefront route. Outside debug the error leaves the
/// arguments out, since they may hold customer data and errors are logged.
fn add_route_function(env: &mut Environment<'static>, host: Arc<dyn ThemeHost>) {
    env.add_function(
        "route",
        move |state: &State, name: String, args: Rest<Value>, kwargs: Kwargs| -> Result<String, Error> {
            let render = render_state(state)?;
            let mut named = Vec::new();
            for key in kwargs.args() {
                named.push((key.to_string(), kwargs.get::<Value>(key)?.to_string()));
            }
            kwargs.assert_all_used()?;
            let args = RouteArgs {
                positional: args.iter().map(ToString::to_string).collect(),
                named,
            };
            host.route(&name, &args, render.dry_run).map_err(invalid)
        },
    );
}

/// `asset(path)` and `csrf_field()`.
fn add_asset_functions(env: &mut Environment<'static>, host: Arc<dyn ThemeHost>) {
    env.add_function("asset", move |state: &State, path: String| -> Result<String, Error> {
        let render = render_state(state)?;
        asset_url(host.as_ref(), &render, &path)
    });
    env.add_function("csrf_field", |state: &State| -> Result<Value, Error> {
        let render = render_state(state)?;
        let token = render
            .csrf_token
            .as_deref()
            .ok_or_else(|| invalid("csrf_field() needs a session: this page has no CSRF token".to_string()))?;
        Ok(Value::from_safe_string(format!(
            r#"<input type="hidden" name="_token" value="{}" autocomplete="off">"#,
            escape_html(token)
        )))
    });
}

/// `|money(space=false)`: an amount already in the display currency, formatted like the rest of the platform.
fn add_money_filter(env: &mut Environment<'static>) {
    env.add_filter(
        "money",
        |state: &State, value: Value, kwargs: Kwargs| -> Result<String, Error> {
            let render = render_state(state)?;
            let space = kwargs.get::<Option<bool>>("space")?.unwrap_or(false);
            kwargs.assert_all_used()?;
            // A shop that hides its prices leaves them blank.
            if value.as_str().is_some_and(|text| text.trim().is_empty()) {
                return Ok(String::new());
            }
            let currency = render
                .currency
                .as_ref()
                .ok_or_else(|| invalid("|money needs a display currency".to_string()))?;
            Ok(currency.format_converted(&decimal_of(&value)?, space))
        },
    );
}

/// URL of a theme asset: the package's own file, else the base screens' file, else an empty string. In a part of a
/// declarative plugin the plugin stands for the package.
fn asset_url(host: &dyn ThemeHost, render: &RenderState, path: &str) -> Result<String, Error> {
    let Some(path) = plain_path(path.trim_start_matches('/')) else {
        tracing::debug!(path, "theme asset path refused");
        return Ok(String::new());
    };
    // WHY never the template's file in a plugin's part: the part would look different with every template, and a file
    // of the same name would be taken for the plugin's.
    let own = match (&render.plugin, &render.package) {
        (Some(plugin), _) => plugin.asset_file(path),
        (None, Some(package)) => package.asset_file(path),
        (None, None) => None,
    };
    let url = match (own, &render.plugin, &render.package) {
        (Some(file), Some(plugin), _) => host
            .plugin_asset(&plugin.key, &plugin.version, path)
            .map(|url| marked(&url, &file)),
        (Some(_), None, Some(_)) if render.dry_run => Ok(DRY_RUN_URL.to_string()),
        (Some(file), None, Some(package)) => host
            .package_asset(&package.key, package.version.as_str(), path)
            .map(|url| marked(&url, &file)),
        _ => host.base_asset(path, render.dry_run),
    };
    url.map_err(invalid)
}

/// The hidden per-render state.
fn render_state(state: &State) -> Result<Arc<RenderState>, Error> {
    state
        .lookup(STATE_KEY)
        .and_then(|value| value.downcast_object::<RenderState>())
        .ok_or_else(|| invalid("this function is only available while a theme renders".to_string()))
}

/// An `InvalidOperation` engine error with `message`.
fn invalid(message: String) -> Error {
    Error::new(ErrorKind::InvalidOperation, message)
}

/// Prints values with the framework's rules: `none` prints nothing, booleans print `true`/`false`, strings are
/// escaped with [`escape_html`] unless marked safe. Escaping does not depend on `{% autoescape %}`: a template
/// cannot turn it off to print visitor text raw. Lists and maps must pass [`check_printable`].
fn format_value(output: &mut Output<'_>, state: &State<'_, '_>, value: &Value) -> Result<(), Error> {
    if value.is_none() {
        return Ok(());
    }
    if value.kind() == ValueKind::Bool {
        return Ok(output.write_str(if value.is_true() { "true" } else { "false" })?);
    }
    check_printable(value)?;
    if value.is_safe() {
        return minijinja::escape_formatter(output, state, value);
    }
    match value.as_str() {
        Some(text) => Ok(output.write_str(&escape_html(text))?),
        None => Ok(output.write_str(&escape_html(&value.to_string()))?),
    }
}

/// `|e` / `|escape` with the framework's rules.
fn escape_filter(value: &Value) -> Result<Value, Error> {
    if value.is_safe() {
        return Ok(value.clone());
    }
    if value.is_undefined() {
        return Err(Error::from(ErrorKind::UndefinedError));
    }
    check_printable(value)?;
    let text = if value.is_none() {
        String::new()
    } else {
        value.to_string()
    };
    Ok(Value::from_safe_string(escape_html(&text)))
}

/// A decimal amount from a string or number value.
fn decimal_of(value: &Value) -> Result<Decimal, Error> {
    let text = match (value.as_str(), value.kind()) {
        (Some(text), _) => text.trim().to_string(),
        (None, ValueKind::Number) => value.to_string(),
        _ => return Err(invalid(format!("|money expects a number, got {}", value.kind()))),
    };
    // WHY: the message leaves the value out, since it may hold customer data and errors are logged.
    text.parse::<Decimal>()
        .map_err(|_| invalid("|money expects a number, got a string that is not one".to_string()))
}

/// Why a render failed.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenderError {
    /// No source has the view.
    #[error("view `{0}` was not found")]
    NotFound(String),
    /// The template failed (syntax, unknown name, filter error…).
    #[error("view `{name}` failed: {detail}")]
    Template {
        /// The view rendered.
        name: String,
        /// The engine's message, with the failing line when known.
        detail: String,
    },
    /// The render used all its fuel.
    #[error("view `{0}` ran out of fuel")]
    OutOfFuel(String),
    /// The output passed the cap.
    #[error("view `{0}` produced more output than allowed")]
    OutputLimit(String),
    /// The render did not finish in time.
    #[error("view `{0}` did not finish in time")]
    Timeout(String),
    /// The render task stopped unexpectedly.
    #[error("view `{0}` stopped unexpectedly")]
    Aborted(String),
    /// Every render thread and queue slot was taken.
    #[error("view `{0}` was not rendered: the theme renderer is busy")]
    Busy(String),
}

impl RenderError {
    /// Maps an engine error. Only a failure to load view `name` itself is [`RenderError::NotFound`]; a missing
    /// `include` or `extends` met while rendering is a template error of `name`, so the real cause is not hidden
    /// behind a not-found page.
    fn from_engine(name: &str, error: &Error, output_exceeded: bool, loading: bool) -> Self {
        if output_exceeded {
            return Self::OutputLimit(name.to_string());
        }
        match error.kind() {
            ErrorKind::TemplateNotFound if loading => Self::NotFound(name.to_string()),
            ErrorKind::OutOfFuel => Self::OutOfFuel(name.to_string()),
            _ => Self::Template {
                name: name.to_string(),
                detail: format!("{error:#}"),
            },
        }
    }
}

/// Writer that stops once more than `limit` bytes were written.
struct CappedWriter {
    buffer: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl io::Write for CappedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.buffer.len().saturating_add(bytes.len()) > self.limit {
            self.exceeded = true;
            return Err(io::Error::other("output limit"));
        }
        self.buffer.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Renders view `name` with `context` on the current thread, within the environment's fuel and `max_output`.
///
/// # Errors
///
/// [`RenderError`] describing the failure.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn render_view(
    env: &Environment<'static>,
    name: &str,
    context: &Value,
    max_output: usize,
) -> Result<String, RenderError> {
    let template = env
        .get_template(name)
        .map_err(|error| RenderError::from_engine(name, &error, false, true))?;
    render_with(name, max_output, |writer| {
        template.render_captured_to(context, writer).map(|_| ())
    })
}

/// Renders the partial `source` (registered by a crate or plugin) under `name`, like [`render_view`].
///
/// # Errors
///
/// [`RenderError`] describing the failure.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-storefront-plugin-hooks
pub fn render_source(
    env: &Environment<'static>,
    name: &str,
    source: &str,
    context: &Value,
    max_output: usize,
) -> Result<String, RenderError> {
    let template = env
        .template_from_named_str(name, source)
        .map_err(|error| RenderError::from_engine(name, &error, false, true))?;
    render_with(name, max_output, |writer| {
        template.render_captured_to(context, writer).map(|_| ())
    })
}

fn render_with(
    name: &str,
    max_output: usize,
    render: impl FnOnce(&mut CappedWriter) -> Result<(), Error>,
) -> Result<String, RenderError> {
    let mut writer = CappedWriter {
        buffer: Vec::new(),
        limit: max_output,
        exceeded: false,
    };
    match render(&mut writer) {
        Ok(()) => String::from_utf8(writer.buffer).map_err(|_| RenderError::Template {
            name: name.to_string(),
            detail: "output is not UTF-8".to_string(),
        }),
        Err(error) => Err(RenderError::from_engine(name, &error, writer.exceeded, false)),
    }
}

#[cfg(test)]
#[path = "theme_engine_tests.rs"]
mod tests;
