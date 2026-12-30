//! Guard: the framework has one session guard, the administrators'. Its conveniences that read "the user" would quietly
//! mean the administrator signed in on the same browser, so the storefront may not use them, and one function only
//! changes the password of an existing customer.
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-adr ADR-storefront-customer-session-guard
// @aidlc-adr ADR-storefront-customer-credentials

use std::path::{Path, PathBuf};

/// Every Rust file below `dir`.
fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            found.extend(sources(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
    found
}

/// Text of `path` without its comment lines and without blanks, so a pattern is found however it is wrapped.
fn code(path: &Path) -> String {
    std::fs::read_to_string(path)
        .expect("source file")
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| line.chars().filter(|character| !character.is_whitespace()))
        .collect()
}

#[test]
fn the_storefront_never_asks_the_framework_who_the_user_is() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let banned = [
        "validate(authenticated",
        "validate(current_password",
        "ignore=user",
        "Passwords<",
        "Auth<",
        "Auth::user",
        "auth::user(",
    ];
    for dir in [root.join("src/storefront"), root.join("../front/src/storefront")] {
        let files = sources(&dir);
        assert!(files.len() > 5, "{} was scanned", dir.display());
        for file in files {
            let code = code(&file);
            for pattern in banned {
                assert!(!code.contains(pattern), "{}: {pattern}", file.display());
            }
            if code.contains("Throttle::per_") {
                assert!(
                    code.contains(".by("),
                    "{}: a limit must name the client it counts",
                    file.display()
                );
            }
        }
    }
}

#[test]
fn one_function_changes_the_password_of_a_customer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let writers: Vec<PathBuf> = sources(&root)
        .into_iter()
        .filter(|file| {
            let code = code(file);
            code.contains("password:hash") || code.contains("gp247_shop_customerSETpassword")
        })
        .collect();
    assert_eq!(
        writers,
        [root.join("shop_admin").join("application").join("customer.rs")]
    );
}
