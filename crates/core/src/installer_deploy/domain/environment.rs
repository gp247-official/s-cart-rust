//! Contents of the production settings file (`.env`) `gp247:env-init` writes.
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-006
// @aidlc-story US-DEP-security-production-config
// @aidlc-adr ADR-installer-deploy-generated-environment-secrets

/// `APP_NAME` when the application declares no product.
const PLATFORM_NAME: &str = "GP247";
/// Domains kept for examples (RFC 2606), which the installation guide uses: nobody can have a site there.
const SAMPLE_DOMAINS: [&str; 3] = ["example.com", "example.org", "example.net"];

/// How the site will be run.
///
/// AI-DLC: unit installer-deploy · story US-DEP-006
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// `deploy/docker/compose.yaml`: the stack brings PostgreSQL and Redis.
    Docker,
    /// Binary with systemd: the owner brings PostgreSQL; everything else lives in it.
    Systemd,
}

impl Target {
    /// Settings of the file that hold the address of the site.
    ///
    /// AI-DLC: unit installer-deploy · story US-DEP-006
    pub const fn address_settings(self) -> &'static str {
        match self {
            Self::Docker => "APP_URL, SCART_SITE_ADDRESS and MAIL_FROM_ADDRESS",
            Self::Systemd => "APP_URL and MAIL_FROM_ADDRESS",
        }
    }
}

/// Secrets of a new site. `Debug` never shows them.
#[derive(Clone)]
pub struct Secrets {
    /// `APP_KEY`.
    pub app_key: String,
    /// `GP247_SECRET_KEY`.
    pub secret_key: String,
    /// PostgreSQL password; letters and digits only, it is part of a URL.
    pub database_password: String,
    /// Redis password; letters and digits only, it is part of a URL.
    pub redis_password: String,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secrets([redacted])")
    }
}

/// Address of a site: `http(s)://host[:port]`, without a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteAddress {
    secure: bool,
    host: String,
    port: Option<u16>,
}

impl SiteAddress {
    /// Reads an address the owner typed; `None` when it is anything but a plain web address.
    ///
    /// AI-DLC: unit installer-deploy · story US-DEP-006
    pub fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.trim().trim_end_matches('/').split_once("://")?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let (host, port) = match rest.split_once(':') {
            Some((host, port)) => (host, Some(port.parse::<u16>().ok().filter(|port| *port > 0)?)),
            None => (rest, None),
        };
        let valid = !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
        valid.then(|| Self {
            secure,
            host: host.to_ascii_lowercase(),
            port,
        })
    }

    /// Whether this is an address of the installation guide, taken over without typing the own domain.
    ///
    /// AI-DLC: unit installer-deploy · story US-DEP-006
    pub fn is_sample(&self) -> bool {
        SAMPLE_DOMAINS.iter().any(|sample| {
            self.host
                .strip_suffix(sample)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'))
        })
    }

    /// Sender of the e-mails of the site, until the owner chooses another: an address of its own domain, as mail servers
    /// refuse letters that pretend to come from elsewhere.
    fn sender(&self) -> String {
        format!("no-reply@{}", self.host.strip_prefix("www.").unwrap_or(&self.host))
    }

    /// The address without its port: the proxy of the stack always listens on the standard ones inside its container.
    fn without_port(&self) -> String {
        format!("{}://{}", if self.secure { "https" } else { "http" }, self.host)
    }

    /// Ports of this server the proxy is reached at, for HTTP and HTTPS.
    fn published_ports(&self) -> (u16, u16) {
        match (self.secure, self.port) {
            (true, Some(port)) => (80, port),
            (false, Some(port)) => (port, 443),
            (_, None) => (80, 443),
        }
    }
}

impl std::fmt::Display for SiteAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.without_port())?;
        self.port.map_or(Ok(()), |port| write!(f, ":{port}"))
    }
}

/// `name` as a value of the settings file; quoted when it is more than one plain word. Quotes and control characters,
/// which no reader of the file agrees on, are left out.
fn quoted(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control() && *c != '\'').collect();
    if name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        name
    } else {
        format!("'{name}'")
    }
}

/// The settings file of a new production site at `address`, for the product the application declares (`product`, empty
/// when it declares none).
///
/// AI-DLC: unit installer-deploy · story US-DEP-006 · story US-DEP-install-default-product-name
pub fn production_environment(target: Target, address: &SiteAddress, product: &str, secrets: &Secrets) -> String {
    let Secrets {
        app_key,
        secret_key,
        database_password,
        redis_password,
    } = secrets;
    let name = quoted(product.trim());
    let (app_name, install_name) = if name.is_empty() {
        (PLATFORM_NAME, String::new())
    } else {
        (
            name.as_str(),
            format!("\n# Read once, by gp247:install.\nGP247_INSTALL_PRODUCT_NAME={name}\n"),
        )
    };
    let common = format!(
        "# Settings of this site. It holds its secrets: keep it out of Git, readable by its owner only, and keep a\n\
         # copy somewhere else. Without APP_KEY and GP247_SECRET_KEY the secrets saved in the database cannot be read again.\n\
         APP_NAME={app_name}\n\
         APP_ENV=production\n\
         APP_DEBUG=false\n\
         APP_URL={address}\n\
         APP_KEY={app_key}\n\
         GP247_SECRET_KEY={secret_key}\n\
         {install_name}\
         \n\
         LOG_CHANNEL=stderr\n\
         LOG_LEVEL=warning\n\
         \n\
         # Names, addresses and carts of visitors are not readable in the database. Changing this signs everybody out.\n\
         SESSION_ENCRYPT=true\n\
         \n\
         # No e-mail is sent until a mailer is configured, here or in the admin area. MAIL_FROM_ADDRESS is the sender.\n\
         MAIL_MAILER=log\n\
         MAIL_FROM_ADDRESS={sender}\n",
        sender = address.sender(),
    );
    let rest = match target {
        Target::Docker => {
            let (http, https) = address.published_ports();
            format!(
                "\n# Read by deploy/docker/compose.yaml. The database password only applies when the database is first created.\n\
                 SCART_SITE_ADDRESS={site}\n\
                 SCART_HTTP_PORT={http}\n\
                 SCART_HTTPS_PORT={https}\n\
                 SCART_DB_PASSWORD={database_password}\n\
                 SCART_REDIS_PASSWORD={redis_password}\n",
                site = address.without_port(),
            )
        }
        Target::Systemd => format!(
            "\n# Create the role and the database with this password first (see the installation guide).\n\
             DATABASE_URL=postgres://scart:{database_password}@127.0.0.1:5432/scart\n\
             DB_CONNECTION=postgres\n\
             CACHE_STORE=database\n\
             SESSION_DRIVER=database\n\
             QUEUE_CONNECTION=database\n\
             \n\
             SERVER_HOST=127.0.0.1\n\
             SERVER_PORT=8000\n\
             # The reverse proxy on this machine.\n\
             GP247_TRUSTED_PROXIES=127.0.0.1\n"
        ),
    };
    common + &rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> Secrets {
        Secrets {
            app_key: "base64:app".into(),
            secret_key: "base64:gp247".into(),
            database_password: "dbpass".into(),
            redis_password: "redispass".into(),
        }
    }

    fn address(url: &str) -> SiteAddress {
        SiteAddress::parse(url).expect("web address")
    }

    /// Value of `key` in the file.
    fn value<'a>(file: &'a str, key: &str) -> Option<&'a str> {
        file.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
    }

    #[test]
    fn both_targets_are_production_with_their_own_secrets() {
        for target in [Target::Docker, Target::Systemd] {
            let file = production_environment(target, &address("https://shop.test"), "Shop", &secrets());
            assert_eq!(value(&file, "APP_ENV"), Some("production"));
            assert_eq!(value(&file, "APP_DEBUG"), Some("false"));
            assert_eq!(value(&file, "APP_URL"), Some("https://shop.test"));
            assert_eq!(value(&file, "APP_KEY"), Some("base64:app"));
            assert_eq!(value(&file, "GP247_SECRET_KEY"), Some("base64:gp247"));
            assert_eq!(value(&file, "SESSION_ENCRYPT"), Some("true"));
            assert!(file.lines().all(|line| !line.starts_with(' ')), "{file}");
        }
    }

    #[test]
    fn letters_come_from_the_domain_of_the_site() {
        for (url, sender) in [
            ("https://shop.test", "no-reply@shop.test"),
            ("https://www.shop.test:8443", "no-reply@shop.test"),
            ("http://localhost:8080", "no-reply@localhost"),
        ] {
            let file = production_environment(Target::Docker, &address(url), "Shop", &secrets());
            assert_eq!(value(&file, "MAIL_FROM_ADDRESS"), Some(sender));
        }
    }

    #[test]
    fn docker_gets_the_passwords_of_the_stack_and_systemd_a_database_address() {
        let docker = production_environment(Target::Docker, &address("https://shop.test"), "Shop", &secrets());
        assert_eq!(value(&docker, "SCART_DB_PASSWORD"), Some("dbpass"));
        assert_eq!(value(&docker, "SCART_REDIS_PASSWORD"), Some("redispass"));
        assert_eq!(value(&docker, "DATABASE_URL"), None);
        let systemd = production_environment(Target::Systemd, &address("https://shop.test"), "Shop", &secrets());
        assert_eq!(
            value(&systemd, "DATABASE_URL"),
            Some("postgres://scart:dbpass@127.0.0.1:5432/scart")
        );
        assert_eq!(value(&systemd, "GP247_TRUSTED_PROXIES"), Some("127.0.0.1"));
        assert!(!systemd.contains("redispass"));
    }

    #[test]
    fn a_port_in_the_address_is_published_by_the_proxy_and_not_part_of_its_site() {
        for (url, site, http, https) in [
            ("https://shop.test", "https://shop.test", "80", "443"),
            ("http://localhost:8080", "http://localhost", "8080", "443"),
            ("https://shop.test:8443", "https://shop.test", "80", "8443"),
        ] {
            let file = production_environment(Target::Docker, &address(url), "Shop", &secrets());
            assert_eq!(value(&file, "APP_URL"), Some(url));
            assert_eq!(value(&file, "SCART_SITE_ADDRESS"), Some(site));
            assert_eq!(value(&file, "SCART_HTTP_PORT"), Some(http));
            assert_eq!(value(&file, "SCART_HTTPS_PORT"), Some(https));
        }
    }

    #[test]
    fn the_site_is_named_after_the_product_the_application_declares() {
        let file =
            |product: &str| production_environment(Target::Docker, &address("https://shop.test"), product, &secrets());
        let shop = file("My Shop $1");
        assert_eq!(value(&shop, "APP_NAME"), Some("'My Shop $1'"));
        assert_eq!(value(&shop, "GP247_INSTALL_PRODUCT_NAME"), Some("'My Shop $1'"));
        assert_eq!(value(&file("S-Cart"), "APP_NAME"), Some("S-Cart"));
        assert_eq!(value(&file("A'\nB=1"), "APP_NAME"), Some("'AB=1'"));
        let unnamed = file(" ");
        assert_eq!(value(&unnamed, "APP_NAME"), Some("GP247"));
        assert_eq!(value(&unnamed, "GP247_INSTALL_PRODUCT_NAME"), None);
    }

    #[test]
    fn a_site_address_is_a_plain_web_address() {
        assert_eq!(
            address("HTTPS://Shop.Example.com/").to_string(),
            "https://shop.example.com"
        );
        assert_eq!(address("http://localhost:8080").to_string(), "http://localhost:8080");
        for bad in [
            "shop.test",
            "ftp://a.test",
            "https://",
            "https://:8080",
            "https://a.test:0",
            "https://a.test:99999",
            "https://a.test:port",
            "https://a.test/shop",
            "https://a b",
            "https://u@a.test",
            "https://a\nX=1",
        ] {
            assert_eq!(SiteAddress::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn debug_output_hides_the_secrets() {
        assert_eq!(format!("{:?}", secrets()), "Secrets([redacted])");
    }
}
