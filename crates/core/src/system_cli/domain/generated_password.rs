//! Rules for a password the command line generates: it must satisfy the administrators' policy in force.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-admin-password-reset
// @aidlc-adr ADR-system-cli-password-input

use crate::admin_shell::domain::password_policy::PasswordPolicy;

/// Length aimed for when the policy allows it (long enough to resist guessing, short enough to type once).
pub const PREFERRED_LENGTH: usize = 20;
/// Candidates drawn before giving up; with at least six characters from letters, digits and symbols a
/// candidate misses a required class far less than once in ten draws.
pub const MAX_ATTEMPTS: usize = 64;

/// Length of a generated password under `policy`: [`PREFERRED_LENGTH`] clamped into `[min, max]`.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub fn generated_length(policy: &PasswordPolicy) -> usize {
    PREFERRED_LENGTH.clamp(usize::from(policy.min()), usize::from(policy.max()))
}

/// Whether `candidate` meets every rule of `policy` (lengths counted in characters, like the framework).
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub fn satisfies(candidate: &str, policy: &PasswordPolicy) -> bool {
    let length = candidate.chars().count();
    let has = |test: fn(&char) -> bool| candidate.chars().any(|c| test(&c));
    length >= usize::from(policy.min())
        && length <= usize::from(policy.max())
        && (!policy.letters() || has(char::is_ascii_alphabetic))
        && (!policy.mixed_case() || (has(char::is_ascii_uppercase) && has(char::is_ascii_lowercase)))
        && (!policy.numbers() || has(char::is_ascii_digit))
        && (!policy.symbols() || has(|c| !c.is_alphanumeric() && !c.is_whitespace()))
}

/// Draws candidates of [`generated_length`] from `draw` until one satisfies `policy`.
///
/// Returns `None` when [`MAX_ATTEMPTS`] candidates all miss a rule (a broken source).
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub fn generate(policy: &PasswordPolicy, mut draw: impl FnMut(usize) -> String) -> Option<String> {
    let length = generated_length(policy);
    (0..MAX_ATTEMPTS)
        .map(|_| draw(length))
        .find(|candidate| satisfies(candidate, policy))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin_shell::domain::password_policy::PolicyInput;

    fn policy(min: u16, max: u16, letter: bool, mixed_case: bool, number: bool, symbol: bool) -> PasswordPolicy {
        PasswordPolicy::validate(&PolicyInput {
            min: min.to_string(),
            max: max.to_string(),
            letter,
            mixed_case,
            number,
            symbol,
        })
        .expect("valid test policy")
    }

    #[test]
    fn the_length_stays_inside_the_policy_bounds() {
        assert_eq!(generated_length(&policy(12, 64, false, false, false, false)), 20);
        assert_eq!(generated_length(&policy(6, 8, false, false, false, false)), 8);
        assert_eq!(generated_length(&policy(30, 72, false, false, false, false)), 30);
    }

    #[test]
    fn every_class_the_policy_requires_is_checked() {
        let strict = policy(6, 72, true, true, true, true);
        assert!(satisfies("aB3$xyz", &strict));
        assert!(!satisfies("ab3$xyz", &strict), "no upper case");
        assert!(!satisfies("aBc$xyz", &strict), "no digit");
        assert!(!satisfies("aB3xyzw", &strict), "no symbol");
        assert!(
            !satisfies("123$%^&", &policy(6, 72, true, false, false, false)),
            "no letter"
        );
        assert!(!satisfies("aB3$x", &strict), "too short");
        assert!(
            !satisfies("aB3$xyzw", &policy(6, 7, false, false, false, false)),
            "too long"
        );
    }

    #[test]
    fn lengths_count_characters_not_bytes() {
        assert!(satisfies("ééééé1", &policy(6, 6, false, false, false, false)));
    }

    #[test]
    fn generation_retries_until_a_candidate_satisfies_the_policy() {
        let strict = policy(8, 8, true, true, true, true);
        let mut drawn = vec!["aaaaaaaa", "aB3$aaaa"].into_iter();
        let password = generate(&strict, |length| {
            assert_eq!(length, 8);
            drawn.next().unwrap_or("x").to_string()
        });
        assert_eq!(password.as_deref(), Some("aB3$aaaa"));
    }

    #[test]
    fn a_source_that_never_satisfies_the_policy_gives_up() {
        let strict = policy(8, 8, true, true, true, true);
        let mut calls = 0;
        assert!(
            generate(&strict, |_| {
                calls += 1;
                "aaaaaaaa".into()
            })
            .is_none()
        );
        assert_eq!(calls, MAX_ATTEMPTS);
    }
}
