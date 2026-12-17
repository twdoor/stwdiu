use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=packaging/stwdiu.ico");
    println!("cargo:rerun-if-changed=packaging/stwdiu.rc");
    let version = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let rc = out.join("stwdiu.rc");
    fs::copy("packaging/stwdiu.ico", out.join("stwdiu.ico")).unwrap();
    let resources = include_str!("packaging/stwdiu.rc")
        .replace("@NUMERIC_VERSION@", &version)
        .replace("@VERSION@", env!("CARGO_PKG_VERSION"));
    fs::write(&rc, resources).unwrap();
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_required()
        .expect("Compile Stwdiu's Windows icon and version information");
}
