use std::env;
use std::fs;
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
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        }
        ("linux", "x86_64") => {
            let vendor_dir = workspace_root.join("vendor/linux-x86_64");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", vendor_dir.display());
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
        }
        ("windows", "x86_64") => {
            let vendor_dir = workspace_root.join("vendor/windows-x86_64");
            let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
            // OUT_DIR is `<target>/<profile>/build/<pkg>/out`; copy DLLs next to the built binary.
            if let Some(profile_dir) = out_dir.ancestors().nth(3) {
                for dll in ["thosttraderapi_se.dll", "thostmduserapi_se.dll"] {
                    let src = vendor_dir.join(dll);
                    println!("cargo:rerun-if-changed={}", src.display());
                    if src.exists() {
                        let dst = profile_dir.join(dll);
                        let _ = fs::copy(&src, &dst);
                        let deps_dst = profile_dir.join("deps").join(dll);
                        if profile_dir.join("deps").exists() {
                            let _ = fs::copy(&src, &deps_dst);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}
