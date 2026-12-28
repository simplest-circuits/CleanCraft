//! Build script.
//!
//! 1. Embeds the application manifest that rule G-03 asks for: the program
//!    is built `asInvoker`, starts with the rights of the user who opened it
//!    and never elevates on its own. The linker writes the manifest.
//! 2. Embeds the program icon (`assets/icon.ico`) and the version
//!    information of the exe through the Windows resource compiler.
//! 3. Embeds the translation catalogue `i18n/<locale>/cleancraft.tsv` as the
//!    table that `craft-i18n` reads. With `CRAFT_I18N_DIR` unset (the normal
//!    case) only the app's own catalogue is embedded; see
//!    `docs/ui-notes.md`.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/icon.ico");

    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows && msvc {
        println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker' uiAccess='false'");
    }
    if windows {
        let mut resource = winresource::WindowsResource::new();
        // The icon is committed; `cargo run --example make_icon` rebuilds it.
        if std::path::Path::new("assets/icon.ico").is_file() {
            resource.set_icon("assets/icon.ico");
        } else {
            println!("cargo::warning=assets/icon.ico is missing; the exe gets no icon");
        }
        resource
            .set("ProductName", "CleanCraft")
            .set("FileDescription", "CleanCraft")
            .set("CompanyName", "simplest-circuits")
            .set("OriginalFilename", "cleancraft.exe")
            .set("InternalName", "cleancraft")
            .set(
                "LegalCopyright",
                "The CleanCraft authors. MIT OR Apache-2.0.",
            );
        if let Err(error) = resource.compile() {
            println!("cargo::error=embedding the icon and version information: {error}");
        }
    }

    if let Err(error) = craft_i18n_build::Catalogs::new("cleancraft")
        .app_dir("i18n")
        .write("craft_i18n.rs")
    {
        println!("cargo::error=embedding the translation catalogue: {error}");
    }
}
