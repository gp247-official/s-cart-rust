//! The render of one screen: its data, layout blocks and hook partials, turned into a page with the fallbacks of the
//! render gateway. A job is plain data, so the same code runs on the server's render threads (templates shipped with
//! the product) and in a sandbox process (packages installed by the site owner).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-story US-TPL-storefront-plugin-hooks
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-screen-resolution-fallback
// @aidlc-adr ADR-frontend-template-dev-named-blocks-and-hooks

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gp247_core::plugin_manager::application::active::PluginPartial;
use laravel::http::StatusCode;
use minijinja::Environment;
use minijinja::value::Value;
use serde::{Deserialize, Serialize};

use super::extensions::LockedExtensions;
use super::hook_data::HookPlan;
use super::plugin_context::{PLUGIN_VARIABLE, PluginPackage};
use super::theme_engine::{
    InstalledPackage, PackageOrigin, RenderError, RenderState, RenderedSlots, STATE_KEY, render_source, render_view,
};
use crate::frontend_template_dev::domain::blocks::{BlockKind, LayoutBlock, arrange, placed_views};
use crate::frontend_template_dev::domain::data_map::{DataMap, PLACED_BLOCKS_KEY};
use crate::frontend_template_dev::domain::escape::escape_html;
use crate::frontend_template_dev::domain::manifest::valid_name;
use crate::frontend_template_dev::domain::screen::ScreenId;

/// View rendered when a screen exists nowhere.
const NOT_FOUND_VIEW: &str = "screen/notfound.html";
/// Shown when even the base screens fail; no detail reaches the visitor.
pub const STATIC_ERROR_PAGE: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Service unavailable</title>\
    </head><body><h1>Sorry, this page cannot be shown right now.</h1><p>Please try again in a moment.</p></body></html>";
/// Most warnings one render reports; a template cannot fill the log with them.
const MAX_NOTES: usize = 20;
/// Longest note, in characters.
const MAX_NOTE_CHARS: usize = 1000;

/// Something the render has to report to the server's log.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Whether the screen itself failed (an error), not only a part of it (a warning).
    pub severe: bool,
    /// What happened.
    pub message: String,
}

/// The page a render produced.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenOutcome {
    /// HTTP status.
    pub status: u16,
    /// Markup of the page.
    pub html: String,
    /// What the server should log.
    pub notes: Vec<Note>,
}

impl ScreenOutcome {
    /// Writes the notes to the log, naming `screen` and `package`.
    pub fn log(&self, screen: ScreenId, package: &str) {
        for note in &self.notes {
            // WHY: a note repeats text of the template, which must not forge lines of the log.
            let message = note.message.replace(char::is_control, " ");
            let screen = screen.code();
            if note.severe {
                tracing::error!(screen, package, "{message}");
            } else {
                tracing::warn!(screen, package, "{message}");
            }
        }
    }
}

/// A block or hook partial a crate registered, as it is compiled into an environment.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisteredPartial {
    /// Name it is compiled under.
    pub view: String,
    /// Jinja source.
    pub source: String,
    /// Who registered it.
    pub owner: String,
}

/// Every registered block and hook partial.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
pub fn registered_partials(extensions: &LockedExtensions) -> Vec<RegisteredPartial> {
    let partial = |view: String, source: &str, owner: &str| RegisteredPartial {
        view,
        source: source.to_string(),
        owner: owner.to_string(),
    };
    let blocks = extensions
        .blocks
        .entries()
        .map(|(name, entry)| partial(registered_block_view(name), &entry.source, &entry.owner));
    let hooks = extensions.hooks.hooks().flat_map(|(hook, spec)| {
        spec.partials
            .iter()
            .map(move |p| partial(hook_view(hook, &p.owner), &p.source, &p.owner))
    });
    blocks.chain(hooks).collect()
}

/// Compiles the registered block and hook partials into `env` once, so renders do not compile them again; a
/// partial that does not compile is logged and left out (rendering it then finds nothing).
pub fn add_partials(env: &mut Environment<'static>, partials: &[RegisteredPartial]) {
    for RegisteredPartial { view, source, owner } in partials {
        if let Err(error) = env.add_template_owned(view.clone(), source.clone()) {
            tracing::warn!(%error, view, owner, "registered theme partial does not compile; left out");
        }
    }
}

/// A hook of the platform with the partials that render on this page.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct HookSlot {
    /// Hook name.
    name: String,
    /// Key of the screen context its partials receive.
    context_key: String,
    /// Owners of the registered partials that render, each with the data its extension built.
    partials: Vec<(String, Option<serde_json::Value>)>,
}

/// Everything one screen render needs.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenJob {
    /// The screen.
    pub screen: ScreenId,
    /// Layout key that chooses the blocks of the page.
    layout_page: Option<String>,
    /// Data of the screen.
    data: serde_json::Value,
    /// Per-render state, with the package that renders.
    state: RenderState,
    /// Layout blocks of the store.
    blocks: Vec<LayoutBlock>,
    /// Owner of each registered block view.
    block_owners: BTreeMap<String, String>,
    /// Hooks whose value the screen has.
    hooks: Vec<HookSlot>,
    /// Storefront partials of the declarative plugins running for the store.
    plugin_partials: Vec<PluginPartial>,
    /// The plugins those partials belong to, by key.
    plugins: BTreeMap<String, PluginPackage>,
    /// Largest output of one view, in bytes.
    max_output: usize,
    /// `APP_DEBUG`.
    debug: bool,
}

/// The parts of a [`ScreenJob`] that depend on the store and the request.
pub struct ScreenParts {
    /// Per-render state, with the package that renders.
    pub state: RenderState,
    /// Layout blocks of the store.
    pub blocks: Vec<LayoutBlock>,
    /// Storefront partials of the declarative plugins running for the store.
    pub plugin_partials: Vec<PluginPartial>,
    /// Which extension partials render, with their data.
    pub plan: HookPlan,
}

impl ScreenJob {
    /// The job that renders `screen` with `data`.
    pub fn new(
        screen: ScreenId,
        data: serde_json::Value,
        parts: ScreenParts,
        extensions: &LockedExtensions,
        max_output: usize,
        debug: bool,
    ) -> Self {
        let hooks: Vec<HookSlot> = extensions
            .hooks
            .hooks()
            .filter(|(_, spec)| data.get(&spec.context_key).is_some())
            .map(|(name, spec)| HookSlot {
                name: name.to_string(),
                context_key: spec.context_key.clone(),
                partials: spec
                    .partials
                    .iter()
                    .filter(|partial| parts.plan.renders(name, &partial.owner))
                    .map(|partial| {
                        let data = parts.plan.data(name, &partial.owner).cloned();
                        (partial.owner.clone(), data)
                    })
                    .collect(),
            })
            .collect();
        let layout_page = data
            .get("layout_page")
            .and_then(|v| v.as_str())
            .or(screen.layout_page())
            .map(str::to_string);
        let placed = placed_views(&parts.blocks, layout_page.as_deref());
        // WHY only the ones this page shows: a page without a plugin's part has nothing to isolate.
        let plugin_partials = parts
            .plugin_partials
            .into_iter()
            .filter(|partial| match partial.kind.as_str() {
                "hooks" => hooks.iter().any(|slot| slot.name == partial.name),
                _ => placed.contains(&partial.name),
            })
            .collect();
        Self {
            screen,
            layout_page,
            data,
            state: parts.state,
            blocks: parts.blocks,
            block_owners: extensions
                .blocks
                .entries()
                .map(|(name, entry)| (name.to_string(), entry.owner.clone()))
                .collect(),
            hooks,
            plugin_partials,
            plugins: BTreeMap::new(),
            max_output,
            debug,
        }
    }

    /// The package that renders the screen, `None` for the base screens alone.
    pub fn package(&self) -> Option<&InstalledPackage> {
        self.state.package.as_ref()
    }

    /// Whether every view of the page is compiled into the binary, so it may render inside the server.
    pub fn is_shipped(&self) -> bool {
        self.plugin_partials.is_empty() && self.package().is_none_or(|p| p.origin == PackageOrigin::Shipped)
    }

    /// Whether parts of declarative plugins show on the page.
    pub fn has_plugin_parts(&self) -> bool {
        !self.plugin_partials.is_empty()
    }

    /// The parts of declarative plugins the page shows.
    pub fn plugin_parts(&self) -> &[PluginPartial] {
        &self.plugin_partials
    }

    /// The same page whose plugin parts know their plugins, by key; the part of a plugin not in `plugins` is left out.
    #[must_use]
    pub fn with_plugins(self, plugins: BTreeMap<String, PluginPackage>) -> Self {
        Self { plugins, ..self }
    }

    /// The same page without the parts of declarative plugins.
    #[must_use]
    pub fn without_plugin_parts(mut self) -> Self {
        self.plugin_partials.clear();
        self.plugins.clear();
        self
    }

    /// The same page from views compiled into the binary alone: the base screens stand in for an installed template,
    /// and the parts of declarative plugins are left out.
    #[must_use]
    pub fn shipped_only(mut self) -> Self {
        self.state.package = self.state.package.filter(|p| p.origin == PackageOrigin::Shipped);
        self.without_plugin_parts()
    }

    /// Names the template and the plugins that render the page. A sandbox process works for one such set only.
    pub fn owner(&self) -> String {
        let plugins: BTreeSet<&str> = self.plugin_partials.iter().map(|p| p.key.as_str()).collect();
        let owners = std::iter::once(self.package_label()).chain(plugins.into_iter().map(str::to_string));
        owners.collect::<Vec<_>>().join("+")
    }

    /// Names the page and its [`Self::owner`]: what a broken limit is held against.
    pub fn culprits(&self) -> String {
        format!("{} {}", self.screen.code(), self.owner())
    }

    /// `<key>@<version>` of the package, `base` for the base screens alone; names the package in the log.
    pub fn package_label(&self) -> String {
        self.package().map_or_else(
            || "base".to_string(),
            |package| format!("{}@{}", package.key, package.version),
        )
    }

    /// Renders the screen inside its layout from `env` (the package, then the base screens), with the fallbacks of
    /// the render gateway; `base` gives the environment of the base screens alone when the package fails.
    pub fn run(&self, env: &Environment<'static>, base: &dyn Fn() -> Arc<Environment<'static>>) -> ScreenOutcome {
        let run = Run {
            job: self,
            env,
            notes: RefCell::default(),
        };
        let (status, html) = run.page(base);
        ScreenOutcome {
            status: status.as_u16(),
            html,
            notes: run.notes.into_inner(),
        }
    }
}

/// One execution of a [`ScreenJob`].
struct Run<'a> {
    job: &'a ScreenJob,
    env: &'a Environment<'static>,
    notes: RefCell<Vec<Note>>,
}

impl Run<'_> {
    /// Reports `message` to the server's log.
    fn note(&self, severe: bool, message: String) {
        let mut notes = self.notes.borrow_mut();
        // WHY severe notes always: there are a few per page at most, and they say why the page failed.
        if severe || notes.len() < MAX_NOTES {
            let message = message.chars().take(MAX_NOTE_CHARS).collect();
            notes.push(Note { severe, message });
        }
    }

    /// Renders `view` from `env`.
    fn view(&self, env: &Environment<'static>, view: &str, context: &Value) -> Result<String, RenderError> {
        render_view(env, view, context, self.job.max_output)
    }

    /// Renders the screen inside its layout, with the fallbacks of the render gateway.
    fn page(&self, base: &dyn Fn() -> Arc<Environment<'static>>) -> (StatusCode, String) {
        let job = self.job;
        let theme = theme_value(job.package());
        let common = common_values(&job.data);
        // WHY a block that fails still counts: the screen would include the same broken view and fail with it.
        let placed = placed_views(&job.blocks, job.layout_page.as_deref());
        let blocks = self.render_blocks(&common, &theme, &placed);
        let hooks = self.render_hooks(&common, &theme);
        // WHY `theme` from the state: the base-screen retry renders without the package, so it must not
        // describe the package that failed.
        let context = |state: &RenderState| {
            let mut map = to_values(&job.data);
            map.insert("theme".into(), theme_value(state.package.as_ref()));
            map.insert("blocks".into(), Value::from_object(RenderedSlots(blocks.clone())));
            map.insert("hooks".into(), Value::from_object(RenderedSlots(hooks.clone())));
            map.insert(PLACED_BLOCKS_KEY.into(), Value::from(placed.clone()));
            map.insert(STATE_KEY.into(), Value::from_object(state.clone()));
            Value::from(map)
        };
        let view = job.screen.view();
        // WHY: the not-found screen keeps its meaning for browsers and crawlers when a handler renders it.
        let ok = if job.screen == ScreenId::NotFound {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::OK
        };
        match self.view(self.env, view, &context(&job.state)) {
            Ok(html) => (ok, html),
            Err(RenderError::NotFound(_)) => self.not_found(self.env, &context(&job.state)),
            Err(error) if job.debug => {
                self.note(true, format!("theme screen failed: {error}"));
                (StatusCode::INTERNAL_SERVER_ERROR, debug_page(&error))
            }
            Err(error) if job.package().is_some() => {
                self.note(true, format!("template screen failed; using the base screen: {error}"));
                let base_state = RenderState {
                    package: None,
                    ..job.state.clone()
                };
                let env = base();
                match self.view(&env, view, &context(&base_state)) {
                    Ok(html) => (ok, html),
                    Err(RenderError::NotFound(_)) => self.not_found(&env, &context(&base_state)),
                    Err(error) => self.static_error(&error),
                }
            }
            Err(error) => self.static_error(&error),
        }
    }

    /// Renders `screen/notfound` (404) from `env`.
    fn not_found(&self, env: &Environment<'static>, context: &Value) -> (StatusCode, String) {
        match self.view(env, NOT_FOUND_VIEW, context) {
            Ok(html) => (StatusCode::NOT_FOUND, html),
            Err(error) if self.job.debug => (StatusCode::INTERNAL_SERVER_ERROR, debug_page(&error)),
            Err(error) => self.static_error(&error),
        }
    }

    /// Reports `error` and answers with the static error page (500).
    fn static_error(&self, error: &RenderError) -> (StatusCode, String) {
        self.note(
            true,
            format!("base screen failed; showing the static error page: {error}"),
        );
        (StatusCode::INTERNAL_SERVER_ERROR, STATIC_ERROR_PAGE.to_string())
    }

    /// Layout blocks by position: admin HTML as is, block views from the template chain first, then from the
    /// block registry. A failing block is reported and left out.
    fn render_blocks(
        &self,
        common: &BTreeMap<String, Value>,
        theme: &Value,
        placed: &[String],
    ) -> BTreeMap<String, String> {
        let job = self.job;
        let mut map = common.clone();
        map.insert("theme".into(), theme.clone());
        map.insert(PLACED_BLOCKS_KEY.into(), Value::from(placed.to_vec()));
        map.insert(
            "block_data".into(),
            job.data
                .get("block_data")
                .map(template_value)
                .unwrap_or_else(|| Value::from(())),
        );
        map.insert(STATE_KEY.into(), Value::from_object(job.state.clone()));
        let context = Value::from(map.clone());
        let mut out = BTreeMap::new();
        for (position, blocks) in arrange(job.blocks.clone(), job.layout_page.as_deref()) {
            let mut markup = String::new();
            for block in blocks {
                match block.kind {
                    BlockKind::Html => markup.push_str(&block.text),
                    BlockKind::View => markup.push_str(&self.render_block_view(&block.text, &context, &map)),
                }
            }
            out.insert(position, markup);
        }
        out
    }

    /// One block view: the template chain's `blocks/<name>.html`, else the registered block, else the blocks of declarative
    /// plugins; empty on failure. `context` holds the values of `map`.
    fn render_block_view(&self, name: &str, context: &Value, map: &BTreeMap<String, Value>) -> String {
        if !valid_name(name) {
            self.note(false, format!("layout block names a malformed view, skipped: {name}"));
            return String::new();
        }
        let owner = self.job.block_owners.get(name);
        let result = match self.view(self.env, &format!("blocks/{name}.html"), context) {
            Err(RenderError::NotFound(_)) if owner.is_some() => {
                self.view(self.env, &registered_block_view(name), context)
            }
            // WHY this order: the template wins, then crate blocks, then declarative plugins.
            Err(RenderError::NotFound(_)) => Ok(self.render_plugin_partials("blocks", name, map)),
            other => other,
        };
        result.unwrap_or_else(|error| {
            let owner = owner.map_or("template", String::as_str);
            self.note(
                false,
                format!("layout block `{name}` ({owner}) failed; left out: {error}"),
            );
            String::new()
        })
    }

    /// Hook partials, each with the common values and the screen value under the hook's context key.
    fn render_hooks(&self, common: &BTreeMap<String, Value>, theme: &Value) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for slot in &self.job.hooks {
            let Some(value) = self.job.data.get(&slot.context_key) else {
                continue;
            };
            let mut map = common.clone();
            map.insert("theme".into(), theme.clone());
            map.insert(slot.context_key.clone(), field_value(&slot.context_key, value));
            map.insert(STATE_KEY.into(), Value::from_object(self.job.state.clone()));
            let context = Value::from(map.clone());
            let mut markup = String::new();
            for (owner, data) in &slot.partials {
                // WHY a context per partial: `hook_data` belongs to the extension that built it, no other partial reads it.
                let own = match data {
                    Some(data) => {
                        let mut own = map.clone();
                        own.insert("hook_data".into(), hook_data_value(data));
                        Value::from(own)
                    }
                    None => context.clone(),
                };
                match self.view(self.env, &hook_view(&slot.name, owner), &own) {
                    Ok(html) => markup.push_str(&html),
                    Err(error) => {
                        let hook = &slot.name;
                        self.note(
                            false,
                            format!("hook partial of {owner} on `{hook}` failed; left out: {error}"),
                        );
                    }
                }
            }
            markup.push_str(&self.render_plugin_partials("hooks", &slot.name, &map));
            out.insert(slot.name.clone(), markup);
        }
        out
    }

    /// Partials `<kind>/<name>.html` of the declarative plugins running for the store, in plugin order, each with
    /// `values` and its own plugin; one that cannot be read or fails is reported and left out.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
    fn render_plugin_partials(&self, kind: &str, name: &str, values: &BTreeMap<String, Value>) -> String {
        let mut markup = String::new();
        let matching = |p: &&PluginPartial| p.kind == kind && p.name == name;
        for partial in self.job.plugin_partials.iter().filter(matching) {
            let view = format!("plugins/{}/{kind}/{name}.html", partial.key);
            let rendered = self
                .plugin_values(&partial.key, values)
                .ok_or_else(|| "the plugin no longer runs".to_string())
                .and_then(|context| {
                    let source = std::fs::read_to_string(&partial.path).map_err(|error| error.to_string())?;
                    render_source(self.env, &view, &source, &context, self.job.max_output).map_err(|e| e.to_string())
                });
            match rendered {
                Ok(html) => markup.push_str(&html),
                Err(error) => {
                    let plugin = &partial.key;
                    self.note(
                        false,
                        format!("partial {kind}/{name} of plugin {plugin} failed; left out: {error}"),
                    );
                }
            }
        }
        markup
    }

    /// `values` as the partials of plugin `key` see them: with the plugin itself, whose files `asset()` finds.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
    fn plugin_values(&self, key: &str, values: &BTreeMap<String, Value>) -> Option<Value> {
        let plugin = self.job.plugins.get(key)?;
        let state = RenderState {
            plugin: Some(plugin.clone()),
            ..self.job.state.clone()
        };
        let mut own = values.clone();
        own.insert(PLUGIN_VARIABLE.into(), plugin.variable());
        own.insert(STATE_KEY.into(), Value::from_object(state));
        Some(Value::from(own))
    }
}

/// Name the partial of registered block `name` is compiled under.
fn registered_block_view(name: &str) -> String {
    format!("registered/blocks/{name}.html")
}

/// Name the partial `owner` attached to hook `hook` is compiled under.
fn hook_view(hook: &str, owner: &str) -> String {
    format!("hooks/{hook}/{owner}.html")
}

/// `theme` of the context: key, version and option values of the package (`base` when none).
pub(crate) fn theme_value(package: Option<&InstalledPackage>) -> Value {
    match package {
        Some(package) => Value::from_serialize(serde_json::json!({
            "key": package.key,
            "version": package.version.as_str(),
            "options": package.options,
        })),
        None => Value::from_serialize(serde_json::json!({"key": "base", "version": "", "options": {}})),
    }
}

/// The common variables of `data` (what blocks and hooks receive).
fn common_values(data: &serde_json::Value) -> BTreeMap<String, Value> {
    DataMap::embedded()
        .common
        .iter()
        .filter_map(|var| {
            data.get(&var.name)
                .map(|value| (var.name.clone(), field_value(&var.name, value)))
        })
        .collect()
}

/// Every key of `data` as template values; the platform keys are set afterwards and win.
fn to_values(data: &serde_json::Value) -> BTreeMap<String, Value> {
    data.as_object()
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| (key.clone(), field_value(key, value)))
                .collect()
        })
        .unwrap_or_default()
}

/// Suffix of the fields that carry HTML a handler already sanitized; only these print unescaped.
pub const SAFE_HTML_SUFFIX: &str = "_html";

/// `value` as a template value; strings of `*_html` fields are marked safe, everything else escapes on output.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn template_value(value: &serde_json::Value) -> Value {
    match value {
        serde_json::Value::Object(object) => Value::from(
            object
                .iter()
                .map(|(key, value)| (key.clone(), field_value(key, value)))
                .collect::<BTreeMap<String, Value>>(),
        ),
        serde_json::Value::Array(items) => Value::from(items.iter().map(template_value).collect::<Vec<_>>()),
        other => Value::from_serialize(other),
    }
}

/// `hook_data` as a template value: only a top-level `*_html` string is safe markup, so a provider that nests data
/// whose keys come from users can never print it unescaped.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
fn hook_data_value(data: &serde_json::Value) -> Value {
    match data {
        serde_json::Value::Object(object) => Value::from(
            object
                .iter()
                .map(|(key, value)| match value {
                    serde_json::Value::String(text) if key.ends_with(SAFE_HTML_SUFFIX) => {
                        (key.clone(), Value::from_safe_string(text.clone()))
                    }
                    other => (key.clone(), Value::from_serialize(other)),
                })
                .collect::<BTreeMap<String, Value>>(),
        ),
        other => Value::from_serialize(other),
    }
}

/// The value of field `key`: a string under a `*_html` key is safe markup.
pub(crate) fn field_value(key: &str, value: &serde_json::Value) -> Value {
    match value {
        serde_json::Value::String(text) if key.ends_with(SAFE_HTML_SUFFIX) => Value::from_safe_string(text.clone()),
        other => template_value(other),
    }
}

/// Error page for `APP_DEBUG`: the engine's message with the failing view and line, escaped.
fn debug_page(error: &RenderError) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Theme error</title></head><body>\
         <h1>Theme error</h1><pre>{}</pre></body></html>",
        escape_html(&error.to_string())
    )
}

#[cfg(test)]
mod tests {
    use gp247_core::kernel::Locale;

    use super::*;
    use crate::frontend_template_dev::domain::version::TemplateVersion;

    #[test]
    fn hook_data_marks_only_top_level_html_keys_safe() {
        let value = hook_data_value(&serde_json::json!({
            "captcha_html": "<b>top</b>",
            "nested": { "user_html": "<script>x</script>" }
        }));
        let mut env = minijinja::Environment::new();
        env.set_auto_escape_callback(|_| minijinja::AutoEscape::Html);
        let html = env
            .render_str(
                "{{ d.captcha_html }}|{{ d.nested.user_html }}",
                minijinja::context! { d => value },
            )
            .unwrap();
        assert!(html.starts_with("<b>top</b>|"), "{html}");
        assert!(html.contains("&lt;script&gt;") && !html.contains("<script>"), "{html}");
    }

    #[test]
    fn theme_value_describes_the_package_or_base() {
        let base = theme_value(None);
        assert_eq!(base.get_attr("key").unwrap().as_str(), Some("base"));
    }

    #[test]
    fn common_values_keep_only_common_variables() {
        let data = serde_json::json!({"store": {"name": "S"}, "product": {"name": "P"}, "is_rtl": false});
        let common = common_values(&data);
        assert!(common.contains_key("store") && common.contains_key("is_rtl") && !common.contains_key("product"));
    }

    #[test]
    fn only_html_fields_are_safe() {
        let value = template_value(&serde_json::json!({
            "name": "<b>x</b>",
            "content_html": "<p>ok</p>",
            "items": [{"description_html": "<i>y</i>", "html": "<u>z</u>"}],
            "list_html": ["<s>no</s>"],
        }));
        let mut env = Environment::new();
        env.set_auto_escape_callback(|_| minijinja::AutoEscape::Html);
        let out = env
            .render_str("{{ v.name }}|{{ v.content_html }}|{{ v.items[0].description_html }}|{{ v.items[0].html }}|{{ v.list_html[0] }}", minijinja::context! { v => value })
            .unwrap();
        assert_eq!(
            out,
            "&lt;b&gt;x&lt;&#x2f;b&gt;|<p>ok</p>|<i>y</i>|&lt;u&gt;z&lt;&#x2f;u&gt;|&lt;s&gt;no&lt;&#x2f;s&gt;"
        );
    }

    #[test]
    fn a_job_drops_what_is_installed_step_by_step() {
        let package = |origin| InstalledPackage {
            key: "Mini".into(),
            version: TemplateVersion::parse("1.0").unwrap(),
            root: "x".into(),
            options: BTreeMap::new(),
            origin,
        };
        let part = |name: &str| PluginPartial {
            key: "Promo".into(),
            kind: "hooks".into(),
            name: name.into(),
            path: "y".into(),
        };
        let job = |origin, parts| {
            let parts = ScreenParts {
                state: RenderState {
                    locale: Locale::fallback(),
                    csrf_token: None,
                    currency: None,
                    package: Some(package(origin)),
                    plugin: None,
                    dry_run: false,
                },
                blocks: Vec::new(),
                plugin_partials: parts,
                plan: HookPlan::default(),
            };
            let data = serde_json::json!({"product": {"name": "P"}});
            ScreenJob::new(
                ScreenId::ProductDetail,
                data,
                parts,
                &LockedExtensions::default(),
                1000,
                false,
            )
        };
        let full = job(
            PackageOrigin::Installed,
            vec![part("shop_product_detail_bottom"), part("elsewhere")],
        );
        assert_eq!(full.plugin_partials.len(), 1, "only the parts this page shows");
        assert!(!full.is_shipped() && full.has_plugin_parts());
        assert_eq!(full.culprits(), "S02 Mini@1.0+Promo");
        let without_parts = full.clone().without_plugin_parts();
        assert_eq!(
            (without_parts.owner().as_str(), without_parts.is_shipped()),
            ("Mini@1.0", false)
        );
        let base = full.shipped_only();
        assert_eq!((base.owner().as_str(), base.is_shipped()), ("base", true));
        let shipped = job(PackageOrigin::Shipped, vec![part("shop_product_detail_bottom")]);
        assert!(!shipped.is_shipped(), "a plugin part is enough to leave the server");
        assert_eq!(shipped.shipped_only().owner(), "Mini@1.0");
    }

    #[test]
    fn a_failing_screen_is_reported_after_any_number_of_warnings() {
        let env = Environment::new();
        let data = serde_json::json!({});
        let parts = ScreenParts {
            state: RenderState {
                locale: Locale::fallback(),
                csrf_token: None,
                currency: None,
                package: None,
                plugin: None,
                dry_run: false,
            },
            blocks: Vec::new(),
            plugin_partials: Vec::new(),
            plan: HookPlan::default(),
        };
        let job = ScreenJob::new(ScreenId::Home, data, parts, &LockedExtensions::default(), 1000, false);
        let run = Run {
            job: &job,
            env: &env,
            notes: RefCell::default(),
        };
        for index in 0..(MAX_NOTES * 2) {
            run.note(false, format!("warning {index}"));
        }
        run.note(true, "x".repeat(MAX_NOTE_CHARS * 2));
        let notes = run.notes.into_inner();
        assert_eq!(notes.len(), MAX_NOTES + 1);
        let last = notes.last().unwrap();
        assert!(last.severe && last.message.len() == MAX_NOTE_CHARS);
    }

    #[test]
    fn debug_pages_escape_the_message() {
        let page = debug_page(&RenderError::Template {
            name: "x.html".into(),
            detail: "<script>".into(),
        });
        assert!(page.contains("&lt;script&gt;") && !page.contains("<script>"));
    }
}
