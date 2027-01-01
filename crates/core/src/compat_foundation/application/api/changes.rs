//! Reading a list by the time of change: from a moment on, oldest change first, each page starting where the last one ended.
//! Numbered pages would skip and repeat rows, because the rows move to the end of the list as they change.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-changed-since-filter
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use laravel::time::ToSpan;
use laravel::time::civil::{Date, DateTime};
use laravel::time::fmt::strtime;

/// Longest mark of a page.
const MARK_MAX: usize = 200;
/// How a moment is written inside a mark.
const STORED: &str = "%Y-%m-%d %H:%M:%S";
/// Alphabet of base64 for addresses.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The last row of a page: the next page has what changed after it.
///
/// AI-DLC: unit api-sync · story US-api-sync-changed-since-filter
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeMark {
    /// When the row changed.
    pub at: DateTime,
    /// Its id.
    pub id: String,
}

impl ChangeMark {
    /// The mark as an application sends it back.
    pub fn encode(&self) -> String {
        encode(format!("{}|{}", self.at.strftime(STORED), self.id).as_bytes())
    }

    /// The mark written as `text`; `None` for anything this list did not give out.
    pub fn decode(text: &str) -> Option<Self> {
        if text.len() > MARK_MAX {
            return None;
        }
        let raw = String::from_utf8(decode(text)?).ok()?;
        let (at, id) = raw.split_once('|')?;
        if id.is_empty() || id.len() > 100 || id.contains('\0') {
            return None;
        }
        let at = strtime::parse(STORED, at).ok()?.to_datetime().ok()?;
        Some(Self { at, id: id.to_owned() })
    }
}

/// The changes a request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    /// First moment, in UTC.
    pub since: DateTime,
    /// End of the page before.
    pub after: Option<ChangeMark>,
}

/// The moment written as `text` in UTC: a day, or a day and a time with or without an offset (UTC without one).
///
/// AI-DLC: unit api-sync · story US-api-sync-changed-since-filter
pub fn moment(text: &str) -> Option<DateTime> {
    let head = text.get(..10)?;
    let day: Date = strtime::parse("%Y-%m-%d", head)
        .ok()?
        .to_date()
        .ok()
        .filter(|day: &Date| day.year() >= 1)?;
    let rest = &text[10..];
    if rest.is_empty() {
        return Some(day.at(0, 0, 0, 0));
    }
    let clock = rest.strip_prefix(['T', ' '])?;
    let split = clock.find(['Z', '+', '-']).unwrap_or(clock.len());
    let (clock, offset) = clock.split_at(split);
    let clock = clock.split_once('.').map_or(clock, |(whole, _)| whole);
    let format = if clock.len() == 5 { "%H:%M" } else { "%H:%M:%S" };
    let time = strtime::parse(format, clock).ok()?.to_time().ok()?;
    let local = day.to_datetime(time);
    let seconds = match offset {
        "" | "Z" => 0,
        offset => offset_seconds(offset)?,
    };
    // WHY the year: the database knows none before the first.
    local.checked_sub(seconds.seconds()).ok().filter(|at| at.year() >= 1)
}

/// Seconds of `+07:00` or `+0700`.
fn offset_seconds(offset: &str) -> Option<i64> {
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let digits: String = offset[1..].chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes): (i64, i64) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
    (hours <= 14 && minutes < 60).then_some(sign * (hours * 3600 + minutes * 60))
}

/// `bytes` in base64 for addresses, without padding.
fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .chain(std::iter::repeat(&0))
            .take(3)
            .fold(0_usize, |group, byte| group << 8 | usize::from(*byte));
        for place in 0..=chunk.len() {
            text.push(char::from(ALPHABET[group >> (18 - 6 * place) & 63]));
        }
    }
    text
}

/// The bytes of `text`; `None` when it is not base64 for addresses.
fn decode(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() % 4 == 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.as_bytes().chunks(4) {
        let mut group = 0_u32;
        for place in 0..4 {
            let value = match chunk.get(place) {
                Some(byte) => ALPHABET.iter().position(|known| known == byte)?,
                None => 0,
            };
            group = group << 6 | u32::try_from(value).ok()?;
        }
        bytes.extend_from_slice(&group.to_be_bytes()[1..chunk.len()]);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(text: &str) -> Option<String> {
        moment(text).map(|at| at.strftime(STORED).to_string())
    }

    #[test]
    fn moments_are_read_with_or_without_an_offset() {
        assert_eq!(utc("2026-10-31").as_deref(), Some("2026-10-31 00:00:00"));
        assert_eq!(utc("2026-10-31T08:00").as_deref(), Some("2026-10-31 08:00:00"));
        assert_eq!(utc("2026-10-31 08:00:09Z").as_deref(), Some("2026-10-31 08:00:09"));
        assert_eq!(utc("2026-10-31T08:00:00+07:00").as_deref(), Some("2026-10-31 01:00:00"));
        assert_eq!(
            utc("2026-01-01T00:30:00.123-0100").as_deref(),
            Some("2026-01-01 01:30:00")
        );
    }

    #[test]
    fn what_is_no_moment_is_refused() {
        for text in [
            "",
            "yesterday",
            "2026-13-01",
            "2026-10-31T",
            "2026-10-31T25:00",
            "2026-10-31T08:00:00 07:00",
            "2026-10-31T08:00+7",
            "2026-10-31T08:00:00+99:00",
            "ă026-10-31",
            "2026-10-3",
            "0000-01-01",
            "0001-01-01T00:00:00+07:00",
        ] {
            assert_eq!(moment(text), None, "{text}");
        }
    }

    #[test]
    fn a_mark_comes_back_as_it_was_given() {
        for id in ["a", "ab", "abc", "PRD-01|x", "sản-phẩm"] {
            let mark = ChangeMark {
                at: moment("2026-10-31T08:00:00").unwrap(),
                id: id.into(),
            };
            let text = mark.encode();
            assert!(
                text.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
                "{text}"
            );
            assert_eq!(ChangeMark::decode(&text), Some(mark));
        }
        // As S-Cart PHP writes it.
        assert_eq!(
            ChangeMark::decode("MjAyNi0xMC0zMSAwODowMDowMHw5ZjBj")
                .map(|mark| mark.id)
                .as_deref(),
            Some("9f0c")
        );
        for text in ["", "a", "????", "bm90IGEgbWFyaw", &"a".repeat(201)] {
            assert_eq!(ChangeMark::decode(text), None, "{text}");
        }
    }
}
