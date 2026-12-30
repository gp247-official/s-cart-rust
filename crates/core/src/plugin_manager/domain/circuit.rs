//! Circuit breaker of an external service plugin (P2): which failures count, when the circuit opens and when it
//! closes again. Counting happens in the shared cache; only transitions are written to the database
//! (ADR-plugin-manager-service-registration-and-health §5). Pure.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-service-registration-and-health

/// State of a service's circuit.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Circuit {
    /// Calls go through.
    Closed,
    /// Calls are refused before they are sent; only health checks reach the service.
    Open,
}

impl Circuit {
    /// Stored name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open => "open",
        }
    }

    /// Parses a stored name; anything unknown is treated as open (fail-closed).
    pub fn parse(text: &str) -> Self {
        if text == "closed" { Self::Closed } else { Self::Open }
    }
}

/// How a call ended, as far as the circuit is concerned.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallOutcome {
    /// A response arrived with this status and a valid signature.
    Status(u16),
    /// No response: connection refused, timeout, blocked address.
    Unreachable,
    /// A response arrived but its signature, size or body was wrong.
    BadResponse,
}

impl CallOutcome {
    /// Whether the outcome counts as a failure of the service. Client errors (4xx) are business answers and do
    /// not count; server errors, missing or forged responses do.
    pub fn counts_as_failure(self) -> bool {
        match self {
            Self::Status(status) => status >= 500,
            Self::Unreachable | Self::BadResponse => true,
        }
    }
}

/// What to write after a call.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Nothing changes.
    Stay,
    /// The circuit opens (`service_down`).
    Open,
    /// The circuit closes (`service_up`).
    Close,
}

/// Transition after a counted failure, `failures` being the count including this one.
pub fn after_failure(circuit: Circuit, failures: i64, threshold: u32) -> Transition {
    if circuit == Circuit::Closed && failures >= i64::from(threshold.max(1)) {
        Transition::Open
    } else {
        Transition::Stay
    }
}

/// Transition after a successful health check: an open circuit closes.
pub fn after_health_success(circuit: Circuit) -> Transition {
    if circuit == Circuit::Open {
        Transition::Close
    } else {
        Transition::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_server_errors_and_missing_or_forged_responses_count() {
        assert!(!CallOutcome::Status(200).counts_as_failure());
        assert!(!CallOutcome::Status(404).counts_as_failure());
        assert!(!CallOutcome::Status(422).counts_as_failure());
        assert!(CallOutcome::Status(500).counts_as_failure());
        assert!(CallOutcome::Status(503).counts_as_failure());
        assert!(CallOutcome::Unreachable.counts_as_failure());
        assert!(CallOutcome::BadResponse.counts_as_failure());
    }

    #[test]
    fn the_circuit_opens_once_at_the_threshold_and_closes_on_a_healthy_check() {
        assert_eq!(after_failure(Circuit::Closed, 2, 3), Transition::Stay);
        assert_eq!(after_failure(Circuit::Closed, 3, 3), Transition::Open);
        assert_eq!(after_failure(Circuit::Open, 7, 3), Transition::Stay);
        assert_eq!(after_failure(Circuit::Closed, 1, 0), Transition::Open);
        assert_eq!(after_health_success(Circuit::Open), Transition::Close);
        assert_eq!(after_health_success(Circuit::Closed), Transition::Stay);
    }

    #[test]
    fn unknown_stored_states_are_open() {
        assert_eq!(Circuit::parse("closed"), Circuit::Closed);
        assert_eq!(Circuit::parse("open"), Circuit::Open);
        assert_eq!(Circuit::parse("weird"), Circuit::Open);
        assert_eq!(Circuit::Open.as_str(), "open");
    }
}
