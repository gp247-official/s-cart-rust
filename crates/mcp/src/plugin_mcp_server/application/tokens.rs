//! Tokens an administrator gives their agents. They live with the tokens of the REST API, under an audience of their own, so neither
//! opens the other's doors, and a new password ends them all.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-access-token

use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::application::api::config::TokenLife;
use gp247_core::compat_foundation::application::api::sessions::{
    self, ApiAudience, ApiClient, ApiOwner, FoundSession, OwnedSession,
};

use super::catalog::{Level, Tool};

/// May look things up.
pub const READ: &str = "mcp:read";
/// May change things.
pub const WRITE: &str = "mcp:write";
/// Starts the name of a tool the token is limited to.
pub const TOOL: &str = "mcp:tool:";
/// Seconds of a day.
const DAY: i64 = 24 * 60 * 60;

/// The token an administrator asks for.
#[derive(Debug, Clone)]
pub struct NewToken {
    /// Name to recognize it by.
    pub name: String,
    /// What it may do at most.
    pub level: Level,
    /// Tools it is limited to; empty for all.
    pub tools: Vec<String>,
    /// Days it lives.
    pub days: i64,
}

/// `user` as an owner of agents' tokens.
pub fn owner_of(user: &AdminUser) -> ApiOwner {
    ApiOwner {
        audience: ApiAudience::Mcp,
        id: user.id.clone(),
        password_hash: user.password.as_str().to_owned(),
    }
}

/// Makes a token for `user` and returns it with its id. It is not told again.
///
/// # Errors
///
/// Database failures; the application has no valid `APP_KEY`.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn issue(user: &AdminUser, token: &NewToken, client: ApiClient) -> laravel::Result<(String, String)> {
    let mut abilities = vec![READ.to_owned()];
    if token.level == Level::Write {
        abilities.push(WRITE.to_owned());
    }
    abilities.extend(token.tools.iter().map(|tool| format!("{TOOL}{tool}")));
    let client = ApiClient {
        name: Some(token.name.clone()),
        ..client
    };
    let life = TokenLife {
        access: token.days * DAY,
        refresh: None,
    };
    let issued = sessions::open_for(&owner_of(user), &client, life, &abilities).await?;
    Ok((issued.access_token, issued.session_id))
}

/// The tokens `user` may see: their own, or everybody's for an administrator.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn visible_to(user: &AdminUser, administrator: bool) -> laravel::Result<Vec<OwnedSession>> {
    sessions::of_administrators(ApiAudience::Mcp, (!administrator).then_some(user.id.as_str())).await
}

/// Ends token `id` when `user` may see it; `false` when there is none.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn revoke(user: &AdminUser, administrator: bool, id: &str) -> laravel::Result<bool> {
    let owner = visible_to(user, administrator)
        .await?
        .into_iter()
        .find(|token| token.id == id)
        .map(|token| token.owner_id);
    match owner {
        Some(owner) => sessions::revoke(ApiAudience::Mcp, &owner, id).await,
        None => Ok(false),
    }
}

/// What a token may do.
#[derive(Debug, Clone)]
pub struct Grant(Vec<String>);

impl Grant {
    /// The grant of `token`.
    pub fn of(token: &FoundSession) -> Self {
        Self(token.abilities())
    }

    /// Whether the token lets its bearer use `tool`.
    pub fn covers(&self, tool: &Tool) -> bool {
        let has = |ability: &str| self.0.iter().any(|own| own == ability);
        let mut listed = self.0.iter().filter_map(|own| own.strip_prefix(TOOL)).peekable();
        has(READ)
            && (tool.level == Level::Read || has(WRITE))
            && (listed.peek().is_none() || listed.any(|name| name == tool.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_mcp_server::application::catalog::TOOLS;

    fn covers(abilities: &[&str], tool: &Tool) -> bool {
        Grant(abilities.iter().map(ToString::to_string).collect()).covers(tool)
    }

    #[test]
    fn a_token_opens_what_it_was_given_for() {
        let read = &TOOLS[0];
        let write = Tool {
            level: Level::Write,
            ..*read
        };
        assert!(covers(&[READ], read) && !covers(&[READ], &write) && covers(&[READ, WRITE], &write));
        assert!(!covers(&[], read) && !covers(&["admin"], read) && !covers(&[WRITE], &write));
        let only = format!("{TOOL}{}", read.name);
        assert!(covers(&[READ, &only], read) && !covers(&[READ, "mcp:tool:other"], read));
    }
}
