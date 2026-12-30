//! Admin language switch: `POST <admin>/locale` keeps the chosen language in the session and goes back, so Inertia
//! reloads the page with the new dictionary (ADR-admin-shell-admin-client-i18n decision 5). Open on the sign-in
//! screens too, so a guest can read them in their language.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::admin_shell::application::admin_locale::{LOCALE_SESSION_KEY, is_offered};
use crate::admin_shell::application::translator::trans;

/// Language picked in the switcher.
#[laravel::input]
#[validate(anyone)]
pub struct LocaleChoice {
    #[validate(required, max_length(50))]
    code: String,
}

/// Keeps `code` as the admin language when it is an active admin language.
///
/// # Errors
///
/// A field error on `code` for a language that is not offered; session or database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn update(session: Session, Valid(input): Valid<LocaleChoice>) -> laravel::Result<Redirect> {
    if !is_offered(&input.code).await? {
        let mut errors = InvalidInput::new();
        errors.add("code", trans("admin.locale_not_offered", &[]).await?);
        return Err(errors.into());
    }
    session.put(LOCALE_SESSION_KEY, input.code);
    Ok(Redirect::back())
}
