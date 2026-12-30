//! Output contract every `gp247:*` command uses: `--json`, one envelope on stdout, stable exit codes.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-001
// @aidlc-story US-CLI-005
// @aidlc-story US-system-cli-single-binary-subcommands
// @aidlc-adr ADR-system-cli-command-output-envelope

use std::io::Write;

use laravel::console::{Console, PromptError, clap};
use laravel::validation::InvalidInput;
use serde_json::{Map, Value, json};

use super::precondition::{Precondition, ensure};
use crate::system_cli::application::envelope::{Envelope, ErrorCode};

/// Message of `internal_error`: the details go to the log, never to the output.
pub const INTERNAL_ERROR_MESSAGE: &str = "The command failed unexpectedly; the details are in the application log.";

/// The `--json` option shared by every `gp247:*` command (`#[command(flatten)] format: OutputFormat`).
///
/// AI-DLC: unit system-cli · story US-CLI-001
#[derive(Debug, Clone, Copy, Default, clap::Args)]
pub struct OutputFormat {
    /// Print one JSON envelope `{ok, command, data, warnings, error}` on stdout instead of text.
    #[arg(long)]
    pub json: bool,
}

/// Result of one command run, printed for people or as the JSON envelope.
///
/// Every command ends through [`CommandReport::success`] or [`CommandReport::failure`] and returns the exit
/// code they give; only the first of them prints, so stdout never holds two envelopes.
///
/// AI-DLC: unit system-cli · story US-CLI-001
#[derive(Debug)]
pub struct CommandReport {
    command: &'static str,
    json: bool,
    warnings: Vec<String>,
    finished: Option<u8>,
}

impl CommandReport {
    /// Report of `command` (its full name, such as `gp247:doctor`) in `format`.
    pub const fn new(command: &'static str, format: OutputFormat) -> Self {
        Self {
            command,
            json: format.json,
            warnings: Vec::new(),
            finished: None,
        }
    }

    /// Whether the run prints the JSON envelope.
    pub const fn is_json(&self) -> bool {
        self.json
    }

    /// Command name.
    pub const fn command(&self) -> &'static str {
        self.command
    }

    /// Records a non-fatal problem: printed to stderr now (both modes) and listed in `warnings`.
    pub fn warn(&mut self, console: &mut Console, message: impl Into<String>) {
        let message = message.into();
        console.warn(&message);
        self.warnings.push(message);
    }

    /// Ends the run successfully: the envelope with `data`, or `human` for people. Returns exit code `0`.
    pub fn success(&mut self, console: &mut Console, data: Value, human: impl FnOnce(&mut Console)) -> u8 {
        if let Some(code) = self.finished {
            return code;
        }
        if self.json {
            let envelope = Envelope::success(self.command, data, std::mem::take(&mut self.warnings));
            emit(console, &envelope);
        } else {
            human(console);
        }
        self.finish(0)
    }

    /// Ends the run with error `code` and a safe `message` (printed with `console.error` for people).
    /// Returns exit code `1`.
    pub fn failure(&mut self, console: &mut Console, code: ErrorCode, message: &str, data: Value) -> u8 {
        if let Some(code) = self.finished {
            return code;
        }
        if self.json {
            let envelope = Envelope::failure(self.command, code, message, data, std::mem::take(&mut self.warnings));
            emit(console, &envelope);
        } else {
            console.error(message);
        }
        self.finish(1)
    }

    /// Ends the run with `invalid_input`: `data.errors` maps each field to its messages; people see one
    /// `field: message` line per problem.
    pub fn invalid_input(&mut self, console: &mut Console, errors: &InvalidInput) -> u8 {
        let fields: Map<String, Value> = errors
            .errors()
            .iter()
            .map(|(field, messages)| (field.to_string(), json!(messages)))
            .collect();
        if !self.json {
            for (field, messages) in errors.errors() {
                for message in messages {
                    console.error(format!("{field}: {message}"));
                }
            }
        }
        self.failure(
            console,
            ErrorCode::INVALID_INPUT,
            "Some arguments are invalid.",
            json!({ "errors": fields }),
        )
    }

    /// Checks `precondition`; when it does not hold, ends the run with its error and returns `Some(1)`.
    pub async fn require(&mut self, console: &mut Console, precondition: Precondition) -> Option<u8> {
        match ensure(precondition).await {
            Ok(()) => None,
            Err(unmet) => Some(self.failure(console, unmet.code, &unmet.message, Value::Null)),
        }
    }

    /// Exit code of a finished run.
    fn finish(&mut self, code: u8) -> u8 {
        self.finished = Some(code);
        code
    }
}

/// Runs a command body under the output contract: with `--json`, an error the body returns becomes the
/// `internal_error` envelope (details logged, never printed) instead of the framework's plain message, so a
/// script always reads exactly one envelope. Without `--json` the error propagates as the framework prints it.
///
/// # Errors
///
/// The body's error, without `--json`.
///
/// AI-DLC: unit system-cli · story US-CLI-001
pub async fn run_reported(
    console: &mut Console,
    report: &mut CommandReport,
    body: impl AsyncFnOnce(&mut Console, &mut CommandReport) -> laravel::Result<u8>,
) -> laravel::Result<u8> {
    match body(console, report).await {
        Ok(code) => Ok(code),
        // WHY: Ctrl+C at a prompt keeps the framework's own exit code (130), as the logical design promises.
        Err(error) if report.is_json() && !is_cancelled(&error) => {
            tracing::error!(command = report.command(), error = %format!("{error:#}"), "command failed");
            Ok(report.failure(console, ErrorCode::INTERNAL_ERROR, INTERNAL_ERROR_MESSAGE, Value::Null))
        }
        Err(error) => Err(error),
    }
}

/// Whether `error` is the owner pressing Ctrl+C at a prompt.
fn is_cancelled(error: &laravel::Error) -> bool {
    matches!(error.downcast_ref::<PromptError>(), Some(PromptError::Cancelled))
}

/// Prints the envelope as one stdout line.
fn emit(console: &mut Console, envelope: &Envelope) {
    print_always(console, envelope.to_line());
}

/// Prints `line` on stdout even under `--quiet`: the envelope, or a value shown only once (a generated
/// password) that the owner cannot get back if it is suppressed.
///
/// AI-DLC: unit system-cli · story US-CLI-001
pub fn print_always(console: &mut Console, line: impl AsRef<str>) {
    let line = line.as_ref();
    if console.is_quiet() {
        // WHY: `--quiet` drops every `console.line`; stderr stays quiet (ADR-system-cli-command-output-envelope,
        // checkpoint S0).
        let mut stdout = std::io::stdout().lock();
        if let Err(error) = writeln!(stdout, "{line}").and_then(|()| stdout.flush()) {
            tracing::warn!(%error, "could not write to stdout");
        }
    } else {
        console.line(line);
    }
}
