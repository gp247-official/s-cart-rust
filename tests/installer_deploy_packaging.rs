//! Feature-Test: the files a site is installed from keep it safe — only the proxy is reachable, every process runs as
//! production, no password is written down, and the base images still receive security patches.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-docker-compose-stack
// @aidlc-story US-installer-deploy-single-binary-install
// @aidlc-story US-DEP-006
// @aidlc-story US-DEP-007
// @aidlc-story US-DEP-docker-security-patch
// @aidlc-story US-DEP-trusted-proxy-explicit
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-compose-production-stack
// @aidlc-adr ADR-installer-deploy-binary-systemd-layout
// @aidlc-adr ADR-installer-deploy-two-slot-switch

const COMPOSE: &str = include_str!("../deploy/docker/compose.yaml");
const DOCKERFILE: &str = include_str!("../deploy/docker/Dockerfile");
const CADDYFILE: &str = include_str!("../deploy/docker/Caddyfile");
const DOCKERIGNORE: &str = include_str!("../.dockerignore");
const NGINX: &str = include_str!("../deploy/systemd/nginx.conf.example");
const UNITS: [(&str, &str); 3] = [
    ("web", include_str!("../deploy/systemd/s-cart-web.service")),
    ("worker", include_str!("../deploy/systemd/s-cart-worker.service")),
    ("scheduler", include_str!("../deploy/systemd/s-cart-scheduler.service")),
];
/// The web server that stands beside the usual one during an update.
const NEXT_UNIT: &str = include_str!("../deploy/systemd/s-cart-web-next.service");
/// The scripts that update a site, with what they share.
const UPDATE_SCRIPTS: [(&str, &str); 3] = [
    ("common", include_str!("../deploy/site-common.sh")),
    ("docker", include_str!("../deploy/docker/site.sh")),
    ("systemd", include_str!("../deploy/systemd/site.sh")),
];
const TARGET: &str = include_str!("../deploy/systemd/s-cart.target");
const APP_SERVICES: [&str; 3] = ["web", "worker", "scheduler"];

/// `text` without comment lines.
fn settings(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect()
}

/// Lines under the line `heading` of a YAML text, up to the next line that is not indented deeper.
fn block(yaml: &str, heading: &str) -> String {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut lines = settings(yaml)
        .lines()
        .map(str::to_string)
        .collect::<Vec<_>>()
        .into_iter()
        .skip_while(|line| line != heading && !line.starts_with(&format!("{heading} ")));
    let first = lines.next().unwrap_or_else(|| panic!("no `{heading}`"));
    lines
        .take_while(|line| line.trim().is_empty() || indent(line) > indent(&first))
        .map(|line| line + "\n")
        .collect()
}

/// Definition of a service of the Compose stack.
fn service(name: &str) -> String {
    block(&block(COMPOSE, "services:"), &format!("    {name}:"))
}

/// Number of seconds in a line such as `stop_grace_period: 250s`.
fn seconds(text: &str, key: &str) -> u32 {
    text.lines()
        .find_map(|line| line.trim().strip_prefix(key))
        .and_then(|value| value.trim().trim_end_matches('s').parse().ok())
        .unwrap_or_else(|| panic!("no `{key}` in:\n{text}"))
}

#[test]
fn only_the_proxy_can_be_reached_from_outside_the_server() {
    for name in ["web", "worker", "scheduler", "postgres", "redis"] {
        assert!(!service(name).contains("ports:"), "{name} publishes a port");
    }
    assert!(!block(COMPOSE, "x-app:").contains("ports:"));
    assert!(service("proxy").contains("ports:"));
}

#[test]
fn every_process_of_the_site_runs_as_production_whatever_the_settings_file_says() {
    let environment = block(&block(COMPOSE, "x-app:"), "    environment:");
    for pinned in ["APP_ENV: production", "APP_DEBUG: 'false'"] {
        assert!(environment.contains(pinned), "{pinned}");
    }
    for name in APP_SERVICES {
        let service = service(name);
        assert!(service.contains("<<: *app"), "{name}");
        // A second list would replace the shared one, not add to it.
        assert!(
            !service.contains("environment:") && !service.contains("env_file:"),
            "{name}"
        );
    }
}

/// Setting of the units that keeps a process from taking memory in pages of 2 MB.
const SMALL_PAGES: &str = "Environment=MIMALLOC_ALLOW_THP=0";

#[test]
fn no_process_takes_memory_it_never_uses() {
    let environment = block(&block(COMPOSE, "x-app:"), "    environment:");
    assert!(environment.contains("MIMALLOC_ALLOW_THP: '0'"));
    for (name, unit) in UNITS.into_iter().chain([("web-next", NEXT_UNIT)]) {
        assert!(settings(unit).lines().any(|line| line == SMALL_PAGES), "{name}");
    }
}

#[test]
fn no_password_is_written_in_the_stack_and_a_missing_one_stops_it() {
    let stack = settings(COMPOSE);
    for secret in ["SCART_DB_PASSWORD", "SCART_REDIS_PASSWORD"] {
        let uses = stack.matches(&format!("${{{secret}")).count();
        assert!(uses > 0, "{secret} is not used");
        assert_eq!(
            stack.matches(&format!("${{{secret}:?")).count(),
            uses,
            "{secret} has a fallback"
        );
    }
    for key in ["APP_KEY", "GP247_SECRET_KEY"] {
        assert!(!stack.contains(key), "{key} belongs in the settings file");
    }
    for (name, unit) in UNITS {
        let written: Vec<String> = settings(unit)
            .lines()
            .filter(|line| line.starts_with("Environment="))
            .map(str::to_string)
            .collect();
        assert_eq!(written, [SMALL_PAGES], "{name}");
    }
}

#[test]
fn several_sites_fit_on_one_server() {
    let stack = settings(COMPOSE);
    assert!(stack.starts_with("name: ${SCART_INSTANCE:-scart}-prod\n"));
    assert!(!stack.contains("container_name"), "a fixed name allows one site only");
    for variable in ["SCART_HTTP_PORT", "SCART_HTTPS_PORT", "SCART_NETWORK"] {
        assert!(stack.contains(&format!("${{{variable}:-")), "{variable}");
    }
    // Sharing one image, an update of one site would put the others on a version their data is not ready for.
    assert!(stack.contains("image: s-cart:${SCART_INSTANCE:-local}\n"));
    assert!(!stack.contains("SCART_IMAGE"), "a name two sites could share");
}

#[test]
fn the_site_cannot_do_more_in_the_database_than_own_its_data() {
    let setup = block(COMPOSE, "configs:");
    assert!(setup.contains("CREATE ROLE scart LOGIN PASSWORD"));
    assert!(setup.contains("ALTER ROLE postgres PASSWORD NULL;"));
    assert!(service("postgres").contains("/docker-entrypoint-initdb.d/"));
    assert!(
        !service("postgres").contains("POSTGRES_USER"),
        "that account is a superuser"
    );
}

#[test]
fn a_flood_of_visitors_cannot_use_up_the_memory_of_the_server() {
    assert!(service("redis").contains("maxmemory %s"));
    assert!(service("redis").contains("REDIS_MEMORY: ${SCART_REDIS_MEMORY:-"));
    assert!(settings(CADDYFILE).contains("max_header_size"));
}

/// Redis only holds page content that can be built again: losing it signs nobody out, loses no lock and stops no process.
#[test]
fn the_site_does_not_depend_on_redis() {
    let stack = settings(COMPOSE);
    for setting in [
        "CACHE_STORE: database",
        "SESSION_DRIVER: database",
        "QUEUE_CONNECTION: database",
        "GP247_CONTENT_CACHE: redis",
    ] {
        assert!(stack.contains(setting), "{setting}");
    }
    let redis = service("redis");
    assert!(
        !redis.contains("volumes:") && redis.contains("appendonly no") && redis.contains("save \"\""),
        "nothing to back up"
    );
    assert!(redis.contains("allkeys-lru"));
    let waits = block(&stack, "    depends_on:");
    let for_redis = block(&waits, "        redis:");
    assert!(
        for_redis.contains("service_started") && for_redis.contains("required: false"),
        "{for_redis}"
    );
}

#[test]
fn the_stack_for_a_live_site_is_not_the_one_of_a_developer() {
    for (file, name) in [
        (include_str!("../deploy/compose.dev.yaml"), "name: scart-dev"),
        (include_str!("../deploy/compose.test.yaml"), "name: scart-test"),
    ] {
        assert!(settings(file).lines().any(|line| line == name), "{name}");
    }
}

#[test]
fn base_images_follow_a_branch_that_still_gets_patches() {
    let images = settings(COMPOSE)
        .lines()
        .filter_map(|line| line.trim().strip_prefix("image: ").map(str::to_string))
        .chain(settings(DOCKERFILE).lines().filter_map(|line| {
            line.strip_prefix("FROM ")
                .map(|rest| rest.split(' ').next().unwrap_or(rest).to_string())
        }))
        .filter(|image| !image.starts_with("s-cart:") && !image.starts_with("rust:"))
        .collect::<Vec<_>>();
    assert_eq!(images.len(), 5, "{images:?}");
    for image in images {
        let (_, tag) = image
            .split_once(':')
            .unwrap_or_else(|| panic!("{image} has no version"));
        let version = tag.split('-').next().unwrap_or(tag);
        assert!(
            !image.contains('@') && tag != "latest" && !version.contains('.'),
            "{image} would stop receiving patches"
        );
    }
}

#[test]
fn the_image_is_built_with_the_rust_version_of_the_project() {
    let toolchain = include_str!("../rust-toolchain.toml");
    let version = toolchain
        .lines()
        .find_map(|line| line.strip_prefix("channel = "))
        .expect("channel")
        .trim_matches('"');
    assert!(DOCKERFILE.contains(&format!("FROM rust:{version}-")), "{version}");
}

#[test]
fn the_site_runs_without_rights_it_does_not_need() {
    let last_stage = &DOCKERFILE[DOCKERFILE.rfind("\nFROM ").expect("stages")..];
    assert!(last_stage.contains("\nUSER 10001:10001\n"));
    let app = block(COMPOSE, "x-app:");
    for limit in ["read_only: true", "cap_drop: [ALL]"] {
        assert!(app.contains(limit), "{limit}");
    }
    assert!(block(COMPOSE, "x-service:").contains("no-new-privileges:true"));
    for (name, unit) in UNITS {
        for limit in [
            "User=s-cart",
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "ReadWritePaths=/var/lib/s-cart",
        ] {
            assert!(unit.lines().any(|line| line == limit), "{name}: {limit}");
        }
    }
}

/// The image is built from everything the binary and the admin bundle embed: the shipped GP247Front template and the
/// admin pages of the bundled plugins.
// @aidlc-story US-TPL-template-vendor-resident
#[test]
fn the_image_carries_the_shipped_template_and_the_plugin_pages() {
    let kept: Vec<&str> = DOCKERIGNORE.lines().collect();
    for folder in ["!templates", "!extensions"] {
        assert!(kept.contains(&folder), "{folder}");
    }
    let assets = &DOCKERFILE[..DOCKERFILE.find("AS binary").expect("binary stage")];
    assert!(
        assets.contains("COPY extensions extensions"),
        "plugin pages in the admin bundle"
    );
    let binary = &DOCKERFILE[DOCKERFILE.find("AS binary").expect("binary stage")..];
    assert!(binary.contains("COPY templates templates"), "GP247Front compiled in");
}

#[test]
fn settings_files_never_reach_the_image() {
    let lines: Vec<&str> = DOCKERIGNORE.lines().filter(|line| !line.starts_with('#')).collect();
    assert_eq!(lines.first(), Some(&"*"), "everything is left out first");
    for kept_out in ["**/.env*", "public/hot", "public/data"] {
        assert!(lines.contains(&kept_out), "{kept_out}");
    }
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("!.env") || *line == "!storage")
    );
}

#[test]
fn a_stop_waits_for_the_running_job() {
    // The longest job may take 2 minutes; the framework advises more than twice that.
    assert!(seconds(&service("worker"), "stop_grace_period:") >= 250);
    assert!(seconds(UNITS[1].1, "TimeoutStopSec=") >= 250);
    for unit in [&service("web"), UNITS[0].1] {
        let key = if unit.contains("TimeoutStopSec=") {
            "TimeoutStopSec="
        } else {
            "stop_grace_period:"
        };
        assert!(seconds(unit, key) >= 30);
    }
}

#[test]
fn a_process_that_dies_comes_back() {
    assert!(block(COMPOSE, "x-service:").contains("restart: unless-stopped"));
    for name in ["proxy", "postgres", "redis"] {
        assert!(service(name).contains("<<: *service"), "{name}");
    }
    for (name, unit) in UNITS {
        assert!(unit.lines().any(|line| line == "Restart=always"), "{name}");
        assert!(TARGET.contains(&format!("s-cart-{name}.service")), "{name}");
    }
}

#[test]
fn each_process_has_its_own_health_check() {
    for name in APP_SERVICES {
        assert!(
            service(name).contains(&format!("test: ['CMD', 's-cart', 'gp247:health', '{name}']")),
            "{name}"
        );
    }
}

#[test]
fn a_visitor_cannot_choose_the_store_through_the_proxy() {
    for replaced in [
        "header_up X-Forwarded-Host {http.request.hostport}",
        "header_up X-Forwarded-For {client_ip}",
        "header_up -X-Forwarded-Prefix",
        "trusted_proxies_strict",
    ] {
        assert!(settings(CADDYFILE).contains(replaced), "{replaced}");
    }
    for replaced in [
        "X-Forwarded-Host $host;",
        "X-Forwarded-For $remote_addr;",
        "X-Forwarded-Proto $scheme;",
        "X-Forwarded-Prefix \"\";",
    ] {
        assert!(
            settings(NGINX).contains(&format!("proxy_set_header {replaced}")),
            "{replaced}"
        );
    }
    let app = block(COMPOSE, "x-app:");
    let address = "${SCART_NETWORK:-172.30.47}.250";
    assert!(app.contains(&format!("GP247_TRUSTED_PROXIES: {address}\n")));
    assert!(
        service("proxy").contains(&format!("ipv4_address: {address}\n")),
        "only the proxy is trusted"
    );
    for outsider in ["worker", "scheduler", "postgres", "redis"] {
        assert!(service(outsider).contains("networks: [back]"), "{outsider}");
    }
}

#[test]
fn installing_and_updating_are_never_automatic() {
    for text in [COMPOSE, DOCKERFILE, UNITS[0].1, UNITS[1].1, UNITS[2].1] {
        let text = settings(text);
        for command in ["gp247:install", "gp247:update", "migrate"] {
            assert!(!text.contains(command), "{command} in:\n{text}");
        }
    }
}

#[test]
fn the_archive_for_systemd_is_taken_from_the_same_image() {
    let script = include_str!("../deploy/systemd/bundle.sh");
    assert!(script.contains("docker create") && script.contains("docker cp"));
    for needed in ["site.sh", "site-common.sh"] {
        assert!(script.contains(needed), "a site cannot be updated without {needed}");
    }
}

/// The second web server is the same as the usual one, and runs only while a site is updated: an ordinary start of the
/// site never starts it.
#[test]
fn the_other_web_server_runs_only_during_an_update() {
    let next = service("web-next");
    assert!(
        next.contains("<<: *web") && next.contains("profiles: [upgrade]"),
        "{next}"
    );
    assert!(next.contains("-next\n"), "an image of its own");

    assert!(!NEXT_UNIT.contains("[Install]") && !TARGET.contains("web-next"));
    let hardening = |unit: &str| -> String {
        unit.lines()
            .skip_while(|line| !line.starts_with("NoNewPrivileges="))
            .take_while(|line| !line.starts_with("[Install]"))
            .filter(|line| !line.is_empty())
            .map(|line| format!("{line}\n"))
            .collect()
    };
    assert_eq!(hardening(NEXT_UNIT), hardening(UNITS[0].1), "the same protection");
}

/// While visitors are on the second web server the usual one stands in for it, so they are not left alone when it stops.
#[test]
fn visitors_are_never_sent_to_a_web_server_alone_during_an_update() {
    assert!(settings(CADDYFILE).contains("reverse_proxy @next web-next:8000 web:8000 {"));
    assert!(
        settings(CADDYFILE).contains("fail_duration "),
        "without it Caddy asks the web server that is gone again and again"
    );
    assert!(service("proxy").contains("./switch:/run/switch:ro"));
    let (_, systemd) = UPDATE_SCRIPTS[2];
    assert!(
        systemd.contains("'server 127.0.0.1:%s max_fails=0; server 127.0.0.1:%s max_fails=0 backup;'"),
        "connections nginx keeps open after a reload must reach both"
    );
    assert!(settings(NGINX).contains("include /etc/nginx/s-cart-upstream;"));
}

/// An update changes data only through `gp247:update`, and never throws a backup, a volume or a folder away.
#[test]
fn the_update_scripts_delete_no_data() {
    for (name, script) in UPDATE_SCRIPTS {
        let script = settings(script);
        for forbidden in [
            "rm -r",
            "rm -fr",
            "rm -R",
            "down -v",
            "--volumes",
            "volume rm",
            "prune",
            "dropdb",
            "DROP ",
            "TRUNCATE",
            "migrate",
            "FLUSH",
            "mkfs",
            "--delete",
        ] {
            assert!(!script.contains(forbidden), "`{forbidden}` in {name}");
        }
    }
}

/// The backup is made before the data is touched, and a site that would lose data asks first.
#[test]
fn the_data_is_backed_up_before_it_is_updated() {
    let script = settings(UPDATE_SCRIPTS[0].1);
    let at = |text: &str| script.find(text).unwrap_or_else(|| panic!("no `{text}`"));
    let refusal = at("run it again with --accept-breaking");
    let backup = at("        back_up\n");
    let update = at("new_version gp247:update --backup-confirmed ||");
    let visitors = at("    move_visitors\n");
    assert!(refusal < backup && backup < update && update < visitors);
}

/// What the scripts decide when an update fails, is interrupted or is taken back: `deploy/tests/order-of-steps.sh`.
/// Sites run on Linux; on Windows the same file runs in Git Bash by hand.
#[cfg(unix)]
#[test]
fn an_update_that_fails_or_is_interrupted_ends_well() {
    let answer = std::process::Command::new("sh")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/deploy/tests/order-of-steps.sh"))
        .output()
        .expect("sh runs");
    assert!(answer.status.success(), "{}", String::from_utf8_lossy(&answer.stdout));
}

/// A new version is not built on a server that has too little memory for it, because the system would end the open shop:
/// `deploy/tests/room-to-build.sh`.
#[cfg(unix)]
#[test]
fn a_new_version_is_only_built_where_there_is_room() {
    let answer = std::process::Command::new("sh")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/deploy/tests/room-to-build.sh"))
        .output()
        .expect("sh runs");
    assert!(answer.status.success(), "{}", String::from_utf8_lossy(&answer.stdout));
}

/// Shell commands of a guide, without their comments.
fn commands(guide: &str) -> Vec<String> {
    let mut inside = false;
    let mut found = Vec::new();
    for line in guide.lines() {
        match line.trim() {
            "```sh" => inside = true,
            "```" => inside = false,
            command if inside => found.push(command.split(" # ").next().unwrap_or(command).trim().to_string()),
            _ => {}
        }
    }
    found
}

#[test]
fn every_language_of_a_guide_gives_the_same_commands() {
    for (english, translation) in [
        (
            include_str!("../docs/install/docker.md"),
            include_str!("../docs/install/docker_vi.md"),
        ),
        (
            include_str!("../docs/install/systemd.md"),
            include_str!("../docs/install/systemd_vi.md"),
        ),
        (
            include_str!("../docs/install/systemd.md"),
            include_str!("../docs/install/systemd_ja.md"),
        ),
    ] {
        let commands_en = commands(english);
        assert!(
            commands_en
                .iter()
                .any(|line| line.contains("gp247:install --admin-email"))
        );
        assert_eq!(commands_en, commands(translation));
    }
}
