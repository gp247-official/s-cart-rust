// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
}
