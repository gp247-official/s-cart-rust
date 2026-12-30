//! Reading a password for an administration command: a hidden prompt on a terminal, one line of stdin in a
//! script — never a command-line argument.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-admin-password-reset
// @aidlc-story US-AUI-007
// @aidlc-adr ADR-system-cli-password-input

use std::io::{BufRead, IsTerminal, Read};

use laravel::console::{Console, PromptError};

/// Longest stdin line read, in bytes (policies allow at most 72 characters; anything far longer is refused).
pub const MAX_STDIN_BYTES: u64 = 4096;

/// Outcome of reading a password.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
#[derive(PartialEq, Eq)]
pub enum PasswordInput {
    /// The password exactly as typed (only the line ending removed).
    Given(String),
    /// Nothing was typed, or there was nowhere to read from.
    Missing,
    /// The confirmation differs from the first answer.
    Mismatch,
}

impl std::fmt::Debug for PasswordInput {
    /// Never shows the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Given(_) => "Given([redacted])",
            Self::Missing => "Missing",
            Self::Mismatch => "Mismatch",
        })
    }
}

/// Reads the password of `--password-stdin`: on a terminal (or a test's scripted answers) a hidden prompt
/// asked twice; otherwise one line of stdin. A terminal stdin is never read as a plain line, so a typed
/// password is never echoed.
///
/// # Errors
///
/// Prompt failures (Ctrl+C exits with status 130 through the framework) and stdin read failures.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub async fn read_password(console: &mut Console, question: &str, again: &str) -> laravel::Result<PasswordInput> {
    match console.password(question).await {
        Ok(first) => {
            if first.is_empty() {
                return Ok(PasswordInput::Missing);
            }
            let second = console.password(again).await?;
            Ok(if first == second {
                PasswordInput::Given(first)
            } else {
                PasswordInput::Mismatch
            })
        }
        Err(PromptError::NonInteractive(_)) if !std::io::stdin().is_terminal() => {
            let line = laravel::task::spawn_blocking(read_stdin_line).await??;
            Ok(line.map_or(PasswordInput::Missing, PasswordInput::Given))
        }
        Err(PromptError::NonInteractive(_)) => Ok(PasswordInput::Missing),
        Err(error) => Err(error.into()),
    }
}

/// First line of stdin, at most [`MAX_STDIN_BYTES`].
fn read_stdin_line() -> std::io::Result<Option<String>> {
    let mut buffer = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX_STDIN_BYTES)
        .read_until(b'\n', &mut buffer)?;
    Ok(first_line(&buffer))
}

/// The password in `bytes`: the first line without its `\n` / `\r\n`, everything else kept as typed;
/// `None` when empty or not UTF-8.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub fn first_line(bytes: &[u8]) -> Option<String> {
    let line = bytes.split(|b| *b == b'\n').next().unwrap_or_default();
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    std::str::from_utf8(line)
        .ok()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_ending_is_removed_and_everything_else_kept() {
        assert_eq!(first_line(b"  S3cret pass  \n").as_deref(), Some("  S3cret pass  "));
        assert_eq!(first_line(b"S3cret\r\n").as_deref(), Some("S3cret"));
        assert_eq!(first_line(b"no-newline").as_deref(), Some("no-newline"));
        assert_eq!(first_line("mật khẩu\n".as_bytes()).as_deref(), Some("mật khẩu"));
    }

    #[test]
    fn only_the_first_line_counts() {
        assert_eq!(first_line(b"first\nsecond\n").as_deref(), Some("first"));
    }

    #[test]
    fn empty_or_invalid_input_is_missing() {
        assert_eq!(first_line(b""), None);
        assert_eq!(first_line(b"\n"), None);
        assert_eq!(first_line(b"\r\n"), None);
        assert_eq!(first_line(&[0xff, 0xfe, b'\n']), None);
    }

    #[test]
    fn debug_output_hides_the_password() {
        assert_eq!(
            format!("{:?}", PasswordInput::Given("secret".into())),
            "Given([redacted])"
        );
    }
}
