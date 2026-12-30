//! `cargo test-all [options of cargo nextest run]` runs every test of the workspace, then removes the copies of the test
//! database the run made, whether the tests passed or not. `cargo test-databases` lists the copies; with `--execute` it
//! removes them. Copies are made again when needed; no other database is ever touched.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-test-database-guard

use std::path::Path;
use std::process::{Command, ExitCode};

use gp247_core::testing::databases::{Cleanup, TestDatabases};

/// Directory of this crate.
const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.split_first() {
        Some((command, options)) if command == "run" => {
            let code = run_the_tests(options);
            // WHY the code of the tests: a copy left behind says nothing about the code under test.
            if let Err(error) = clean_up(true).await {
                println!("Test databases not removed: {error:#}");
            }
            code
        }
        Some((command, options)) if command == "databases" => {
            match clean_up(options.iter().any(|option| option == "--execute")).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    println!("Test databases not removed: {error:#}");
                    ExitCode::FAILURE
                }
            }
        }
        // WHY silent: test runners start every test program, to list its tests (`--list`) or without any option.
        _ => ExitCode::SUCCESS,
    }
}

/// Runs the tests of the workspace with the `options` of `cargo nextest run`.
fn run_the_tests(options: &[String]) -> ExitCode {
    // WHY removed: Cargo sets them for this program only, and some libraries are built anew when they change.
    let of_this_program = std::env::vars_os().map(|(name, _)| name).filter(|name| {
        let name = name.to_string_lossy();
        name.starts_with("CARGO_MANIFEST_") || name.starts_with("CARGO_PKG_") || name == "OUT_DIR"
    });
    let mut cargo = Command::new("cargo");
    for name in of_this_program {
        cargo.env_remove(name);
    }
    let status = cargo
        // WHY the targets are named: they are all but the examples. This program is one, and Windows does not let Cargo
        // build a program anew while it runs.
        .args(["nextest", "run", "--workspace", "--lib", "--bins", "--test", "*"])
        .args(options)
        .current_dir(Path::new(MANIFEST_DIR).join("../.."))
        .status();
    match status {
        Ok(status) => status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .map_or(ExitCode::FAILURE, ExitCode::from),
        Err(error) => {
            println!("cargo nextest did not start: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Lists the copies of this checkout, or removes them when `execute` is set.
async fn clean_up(execute: bool) -> laravel::Result<()> {
    let databases = TestDatabases::of_checkout(MANIFEST_DIR);
    if !execute {
        let copies = databases.copies().await?;
        for copy in &copies {
            println!("{copy}");
        }
        println!(
            "{} test databases; remove them with: cargo test-databases --execute",
            copies.len()
        );
        return Ok(());
    }
    match databases.drop_unused().await? {
        Cleanup::InUse(copy) => println!("Test databases kept: another test run is using {copy}"),
        Cleanup::Dropped(dropped, used) => {
            println!("{} test databases removed", dropped.len());
            for copy in used {
                println!("Kept, still in use: {copy}");
            }
        }
    }
    Ok(())
}
