//! Generates the message catalogs from `locales/` (see `src/i18n.rs`).

fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    let out = std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR");
    rune_i18n::codegen::generate(&dir, std::path::Path::new(&out)).expect("cannot generate the catalogs");
}
