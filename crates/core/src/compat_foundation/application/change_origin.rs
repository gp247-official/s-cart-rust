//! Where a change of the shop comes from and who made it: noted when a request comes in, read by whoever records the change.
//! Work put in the queue keeps the origin of the request that asked for it; commands and scheduled tasks have none.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-record

use laravel::context;
use serde::{Deserialize, Serialize};

/// Key in the context, kept out of the logs.
const KEY: &str = "gp247.change_origin";

/// Where a change comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The pages of the shop.
    Web,
    /// The admin area.
    Admin,
    /// The REST API.
    Api,
    /// A command, a scheduled task or a message of another system.
    System,
}

impl Source {
    /// The source as stored.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Admin => "admin",
            Self::Api => "api",
            Self::System => "system",
        }
    }

    /// The source of a request for `path`; `admin_prefix` is where the admin area lives.
    pub fn of_path(path: &str, admin_prefix: &str) -> Self {
        let below = |prefix: &str| {
            let prefix = prefix.trim_matches('/');
            let rest = path.trim_start_matches('/').strip_prefix(prefix);
            !prefix.is_empty() && rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        if below("api") {
            Self::Api
        } else if below(admin_prefix) {
            Self::Admin
        } else {
            Self::Web
        }
    }
}

/// Who made a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    /// `admin` or `customer`.
    pub kind: String,
    /// Account id.
    pub id: String,
}

/// Where a change comes from and who made it.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeOrigin {
    /// Where from.
    pub source: Source,
    /// Who, when somebody is signed in.
    pub actor: Option<Actor>,
}

impl ChangeOrigin {
    /// The origin of what is being done now.
    pub fn current() -> Self {
        context::get_hidden(KEY).unwrap_or(Self {
            source: Source::System,
            actor: None,
        })
    }

    /// Notes that a request from `source` began.
    pub fn begin(source: Source) {
        context::add_hidden(KEY, Self { source, actor: None });
    }

    /// Notes who sent the request being answered.
    pub fn made_by(kind: &str, id: &str) {
        let actor = Actor {
            kind: kind.to_owned(),
            id: id.to_owned(),
        };
        let source = Self::current().source;
        context::add_hidden(
            KEY,
            Self {
                source,
                actor: Some(actor),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::Source;

    #[test]
    fn an_address_tells_where_a_change_comes_from() {
        let of = |path: &str| Source::of_path(path, "/gp247_admin/").as_str();
        assert_eq!((of("/api/v2/core/info"), of("api")), ("api", "api"));
        assert_eq!((of("/gp247_admin"), of("/gp247_admin/order")), ("admin", "admin"));
        assert_eq!((of("/"), of("/apiary"), of("/gp247_admin2")), ("web", "web", "web"));
        assert_eq!(Source::of_path("/x", "").as_str(), "web");
    }
}
