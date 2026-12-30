//! The steps of a checkout: which ones an order needs and which one the shopper is at. A page further on is never shown
//! before the ones it depends on are answered (ADR-storefront-checkout-draft-and-steps decisions 2 and 8).
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

/// A step of the checkout.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// Who orders and where it goes.
    Address,
    /// How it is delivered.
    Shipping,
    /// How it is paid.
    Payment,
    /// Reading it all again before ordering.
    Confirm,
}

impl Step {
    /// Name in addresses, forms and templates.
    pub fn code(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Shipping => "shipping",
            Self::Payment => "payment",
            Self::Confirm => "confirm",
        }
    }

    /// The step named `code`.
    pub fn parse(code: &str) -> Option<Self> {
        [Self::Address, Self::Shipping, Self::Payment, Self::Confirm]
            .into_iter()
            .find(|step| step.code() == code)
    }
}

/// What the order needs.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    /// Something is delivered and the store ships.
    pub shipping: bool,
    /// The store asks for a payment method.
    pub payment: bool,
}

/// What the shopper answered.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Answers {
    /// The address is complete.
    pub address: bool,
    /// A delivery is chosen.
    pub shipping: bool,
    /// A payment method is chosen.
    pub payment: bool,
}

/// The steps of an order with these needs, in order.
///
/// AI-DLC: unit storefront · story US-LW-006
pub fn path(needs: Needs) -> Vec<Step> {
    let mut steps = vec![Step::Address];
    if needs.shipping {
        steps.push(Step::Shipping);
    }
    if needs.payment {
        steps.push(Step::Payment);
    }
    steps.push(Step::Confirm);
    steps
}

/// The furthest step that may be shown: the first one not answered.
///
/// AI-DLC: unit storefront · story US-LW-006
pub fn furthest(needs: Needs, answers: Answers) -> Step {
    path(needs)
        .into_iter()
        .find(|step| match step {
            Step::Address => !answers.address,
            Step::Shipping => !answers.shipping,
            Step::Payment => !answers.payment,
            Step::Confirm => true,
        })
        .unwrap_or(Step::Confirm)
}

/// The step to show when `wanted` is asked for: it, or the first one still to answer before it.
///
/// AI-DLC: unit storefront · story US-LW-006
pub fn allowed(wanted: Step, needs: Needs, answers: Answers) -> Step {
    let furthest = furthest(needs, answers);
    if wanted > furthest || !path(needs).contains(&wanted) {
        furthest
    } else {
        wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Needs = Needs {
        shipping: true,
        payment: true,
    };

    #[test]
    fn a_step_is_never_shown_before_the_ones_it_depends_on() {
        let nothing = Answers::default();
        assert_eq!(allowed(Step::Confirm, ALL, nothing), Step::Address);
        let placed = Answers {
            address: true,
            ..nothing
        };
        assert_eq!(allowed(Step::Payment, ALL, placed), Step::Shipping);
        let chosen = Answers {
            address: true,
            shipping: true,
            payment: true,
        };
        assert_eq!(allowed(Step::Confirm, ALL, chosen), Step::Confirm);
        assert_eq!(allowed(Step::Address, ALL, chosen), Step::Address, "going back is free");
    }

    #[test]
    fn steps_an_order_does_not_need_are_left_out() {
        let downloads = Needs {
            shipping: false,
            payment: true,
        };
        assert_eq!(path(downloads), [Step::Address, Step::Payment, Step::Confirm]);
        let placed = Answers {
            address: true,
            ..Answers::default()
        };
        assert_eq!(allowed(Step::Shipping, downloads, placed), Step::Payment);
        let neither = Needs {
            shipping: false,
            payment: false,
        };
        assert_eq!(furthest(neither, placed), Step::Confirm);
    }

    #[test]
    fn steps_are_named_as_addresses_name_them() {
        for step in path(ALL) {
            assert_eq!(Step::parse(step.code()), Some(step));
        }
        assert_eq!(Step::parse("pay"), None);
    }
}
