use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/app must live under <workspace>/crates/");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();

    match (target_os.as_str(), target_arch.as_str()) {
        ("macos", "aarch64") | ("macos", "x86_64") => {
            let vendor_dir = workspace_root.join("vendor/macos");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", vendor_dir.display());
        }
        ("linux", "x86_64") => {
            let vendor_dir = workspace_root.join("vendor/linux-x86_64");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", vendor_dir.display());
        }
        _ => {}
    }
}
