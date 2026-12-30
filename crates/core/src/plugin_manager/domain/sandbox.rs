//! Rules of the sandbox processes that compile and render views of installed packages: the messages the server and a
//! process exchange, their size limits, the settings of a process, and when a screen that keeps breaking the limits
//! is set aside for a while.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::collections::HashMap;
use std::time::Duration;

/// Largest job or answer, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
/// Largest question a process may ask the server: a route name with its arguments, a view name.
pub const MAX_QUESTION_BYTES: usize = 64 * 1024;
/// Most questions one job may ask: a page asks one per address it prints, a few hundred at most.
pub const MAX_QUESTIONS: usize = 2000;
/// Smallest memory setting: a process needs about 30 MB for itself.
pub const MIN_MEMORY_MB: u64 = 64;
/// Largest memory setting.
pub const MAX_MEMORY_MB: u64 = 4096;
/// Stack of the thread that renders (address space, used only as needed): deep values built within the fuel limit
/// print and drop without overflowing.
pub const STACK_BYTES: usize = 64 * 1024 * 1024;

/// What a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    /// Process → server: the limits are in place, jobs may come.
    Ready,
    /// Server → process: a job.
    Job,
    /// Process → server: a question about the application.
    Question,
    /// Server → process: the answer to a question.
    Answer,
    /// Either way: the question or the job failed; the body says why.
    Failure,
    /// Process → server: the result of the job.
    Done,
}

impl MessageKind {
    /// The byte that marks the kind.
    fn tag(self) -> u8 {
        match self {
            Self::Ready => b'H',
            Self::Job => b'J',
            Self::Question => b'Q',
            Self::Answer => b'A',
            Self::Failure => b'F',
            Self::Done => b'D',
        }
    }

    /// The kind marked by `tag`.
    fn from_tag(tag: u8) -> Option<Self> {
        [
            Self::Ready,
            Self::Job,
            Self::Question,
            Self::Answer,
            Self::Failure,
            Self::Done,
        ]
        .into_iter()
        .find(|kind| kind.tag() == tag)
    }
}

/// Length of the header in front of a message body.
pub const HEADER_BYTES: usize = 5;

/// Why a message was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MessageError {
    /// The header is not one of ours: the two sides do not speak the same protocol.
    #[error("the message header is not valid")]
    BadHeader,
    /// The body is larger than allowed.
    #[error("the message is larger than allowed ({size} bytes)")]
    TooLarge {
        /// Announced size.
        size: usize,
    },
    /// The body of a job or question has no name.
    #[error("the message names nothing")]
    NoName,
}

/// The largest body a message of `kind` may have.
fn limit_of(kind: MessageKind) -> usize {
    match kind {
        MessageKind::Question => MAX_QUESTION_BYTES,
        _ => MAX_MESSAGE_BYTES,
    }
}

/// `body` as a message ready to send.
///
/// # Errors
///
/// [`MessageError::TooLarge`].
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub fn encode(kind: MessageKind, body: &[u8]) -> Result<Vec<u8>, MessageError> {
    let too_large = MessageError::TooLarge { size: body.len() };
    if body.len() > limit_of(kind) {
        return Err(too_large);
    }
    let size = u32::try_from(body.len()).map_err(|_| too_large)?;
    let mut message = Vec::with_capacity(HEADER_BYTES + body.len());
    message.extend_from_slice(&size.to_le_bytes());
    message.push(kind.tag());
    message.extend_from_slice(body);
    Ok(message)
}

/// The kind and body size announced by `header`.
///
/// # Errors
///
/// [`MessageError::BadHeader`], [`MessageError::TooLarge`] (checked before anything is allocated for the body).
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub fn decode_header(header: [u8; HEADER_BYTES]) -> Result<(MessageKind, usize), MessageError> {
    let [a, b, c, d, tag] = header;
    let kind = MessageKind::from_tag(tag).ok_or(MessageError::BadHeader)?;
    let size = usize::try_from(u32::from_le_bytes([a, b, c, d])).map_err(|_| MessageError::BadHeader)?;
    if size > limit_of(kind) {
        return Err(MessageError::TooLarge { size });
    }
    Ok((kind, size))
}

/// The body of a job or question: `name`, a line break, then `payload`.
pub fn named_body(name: &str, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(name.len() + 1 + payload.len());
    body.extend_from_slice(name.as_bytes());
    body.push(b'\n');
    body.extend_from_slice(payload);
    body
}

/// Splits the body of a job or question into its name and payload.
///
/// # Errors
///
/// [`MessageError::NoName`].
pub fn split_named_body(body: &[u8]) -> Result<(&str, &[u8]), MessageError> {
    let end = body
        .iter()
        .position(|byte| *byte == b'\n')
        .ok_or(MessageError::NoName)?;
    let name = std::str::from_utf8(&body[..end]).map_err(|_| MessageError::NoName)?;
    if name.is_empty() {
        return Err(MessageError::NoName);
    }
    Ok((name, &body[end + 1..]))
}

/// Broken limits within [`STRIKE_WINDOW`] that set a screen aside.
pub const MAX_STRIKES: usize = 3;
/// How long a broken limit counts.
pub const STRIKE_WINDOW: Duration = Duration::from_secs(5 * 60);
/// How long a screen is set aside.
pub const SET_ASIDE: Duration = Duration::from_secs(5 * 60);
/// Most screens remembered at once.
const MAX_ENTRIES: usize = 1000;

/// What is known about one screen.
#[derive(Debug, Clone, Default)]
struct Strikes {
    /// When it broke a limit, within the window.
    times: Vec<Duration>,
    /// Until when it is, or was, set aside.
    until: Option<Duration>,
}

/// Counts the screens that break the limits of their process. Three times within five minutes set a screen aside for
/// five minutes, so one bad screen with many visits does not keep every process busy; if it breaks a limit again soon
/// after, it is set aside at once. Good renders in between change nothing: a screen may hang for one product only.
/// Times are measured from any fixed moment.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Default)]
pub struct StrikeBook {
    entries: HashMap<String, Strikes>,
}

impl StrikeBook {
    /// Whether `screen` is set aside at `now`.
    pub fn is_set_aside(&self, screen: &str, now: Duration) -> bool {
        self.entries
            .get(screen)
            .and_then(|strikes| strikes.until)
            .is_some_and(|until| now < until)
    }

    /// Records that `screen` broke a limit at `now`; returns whether it is set aside from now on.
    pub fn strike(&mut self, screen: &str, now: Duration) -> bool {
        if self.entries.len() >= MAX_ENTRIES && !self.entries.contains_key(screen) {
            // WHY: only screens that keep failing matter; forgetting the others costs them a few more tries.
            self.entries
                .retain(|_, strikes| strikes.until.is_some_and(|until| now < until));
        }
        let strikes = self.entries.entry(screen.to_string()).or_default();
        strikes.times.retain(|time| now.saturating_sub(*time) < STRIKE_WINDOW);
        strikes.times.push(now);
        let relapsed = strikes
            .until
            .is_some_and(|until| now.saturating_sub(until) < STRIKE_WINDOW);
        if strikes.times.len() < MAX_STRIKES && !relapsed {
            return false;
        }
        strikes.times.clear();
        strikes.until = Some(now + SET_ASIDE);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [MessageKind; 6] = [
        MessageKind::Ready,
        MessageKind::Job,
        MessageKind::Question,
        MessageKind::Answer,
        MessageKind::Failure,
        MessageKind::Done,
    ];

    #[test]
    fn every_kind_survives_the_trip() {
        for kind in KINDS {
            let message = encode(kind, b"body").unwrap();
            let header: [u8; HEADER_BYTES] = message[..HEADER_BYTES].try_into().unwrap();
            assert_eq!(decode_header(header), Ok((kind, 4)));
            assert_eq!(&message[HEADER_BYTES..], b"body");
        }
    }

    #[test]
    fn foreign_and_oversized_headers_are_refused() {
        assert_eq!(decode_header([1, 0, 0, 0, b'x']), Err(MessageError::BadHeader));
        assert_eq!(decode_header(*b"runni"), Err(MessageError::BadHeader));
        let huge = [0xff, 0xff, 0xff, 0xff, b'D'];
        assert!(matches!(decode_header(huge), Err(MessageError::TooLarge { .. })));
    }

    #[test]
    fn a_question_has_a_much_smaller_limit() {
        let body = vec![b'a'; MAX_QUESTION_BYTES + 1];
        assert!(encode(MessageKind::Question, &body).is_err());
        assert!(encode(MessageKind::Done, &body).is_ok());
        let size = u32::try_from(body.len()).unwrap().to_le_bytes();
        let header = [size[0], size[1], size[2], size[3], b'Q'];
        assert!(matches!(decode_header(header), Err(MessageError::TooLarge { .. })));
    }

    #[test]
    fn a_named_body_splits_at_the_first_line_break() {
        let body = named_body("route", b"a\nb");
        assert_eq!(split_named_body(&body), Ok(("route", &b"a\nb"[..])));
        for bad in [&b"no line break"[..], b"\npayload", b"\xff\xfe\npayload"] {
            assert_eq!(split_named_body(bad), Err(MessageError::NoName));
        }
    }

    #[test]
    fn three_strikes_within_five_minutes_set_a_screen_aside_for_five_minutes() {
        let mut book = StrikeBook::default();
        let at = Duration::from_secs;
        assert!(!book.strike("home Bad", at(1)));
        assert!(!book.strike("home Bad", at(100)));
        assert!(!book.is_set_aside("home Bad", at(200)));
        assert!(book.strike("home Bad", at(200)));
        assert!(book.is_set_aside("home Bad", at(499)));
        assert!(!book.is_set_aside("list Bad", at(201)), "other screens go on");
        assert!(!book.is_set_aside("home Bad", at(500)), "a new try after five minutes");
        assert!(
            book.strike("home Bad", at(510)),
            "it did not get better: set aside at once"
        );
        assert!(
            !book.strike("home Bad", at(1200)),
            "long after, it counts from the start again"
        );
    }

    #[test]
    fn strikes_far_apart_do_not_add_up() {
        let mut book = StrikeBook::default();
        for minute in [0, 4, 8, 12, 16] {
            assert!(
                !book.strike("home Slow", Duration::from_secs(minute * 60)),
                "minute {minute}"
            );
        }
    }

    #[test]
    fn the_book_does_not_grow_without_end() {
        let mut book = StrikeBook::default();
        for _ in 0..MAX_STRIKES {
            book.strike("kept", Duration::ZERO);
        }
        for index in 0..(MAX_ENTRIES * 2) {
            book.strike(&format!("screen-{index}"), Duration::ZERO);
        }
        assert!(book.entries.len() <= MAX_ENTRIES);
        assert!(book.is_set_aside("kept", Duration::from_secs(1)));
    }
}
