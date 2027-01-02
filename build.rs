use std::{env, path::Path};

fn main() {
    const ICON: &str = "assets/icon.ico";
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winres::WindowsResource::new();
        assert!(Path::new(ICON).is_file(), "{ICON} is missing");
        res.set_icon(ICON);
        res.set("ProductName", "Nebula")
            .set("FileDescription", "Nebula Discord Client");
        res.compile().expect("failed to compile Windows resources");
    }
}
