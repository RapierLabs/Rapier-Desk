use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=cpp/shim.h");
    println!("cargo:rerun-if-changed=cpp/shim.cpp");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/ctp-bridge must live under <workspace>/crates/");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    let mut build = cc::Build::new();
    build.cpp(true).file("cpp/shim.cpp").include("cpp");

    if target_env == "msvc" {
        build
            .flag("/std:c++17")
            .flag("/EHsc")
            .flag("/W3")
            .define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build
            .flag_if_supported("-std=c++17")
            .flag_if_supported("-Wall")
            .flag_if_supported("-Wextra")
            .flag_if_supported("-Wno-unused-parameter");
    }

    match (target_os.as_str(), target_arch.as_str()) {
        ("macos", "aarch64") | ("macos", "x86_64") => {
            let vendor_dir = workspace_root.join("vendor/macos");
            let trader_headers = vendor_dir.join("thosttraderapi_se.framework/Headers");
            let md_headers = vendor_dir.join("thostmduserapi_se.framework/Headers");

            assert!(
                trader_headers.exists() && md_headers.exists(),
                "Missing macOS CTP frameworks under {}",
                vendor_dir.display()
            );

            build.include(&trader_headers).include(&md_headers);

            println!("cargo:rustc-link-search=framework={}", vendor_dir.display());
            println!("cargo:rustc-link-lib=framework=thosttraderapi_se");
            println!("cargo:rustc-link-lib=framework=thostmduserapi_se");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", vendor_dir.display());
        }
        ("linux", "x86_64") => {
            let vendor_dir = workspace_root.join("vendor/linux-x86_64");
            assert!(
                vendor_dir.join("ThostFtdcTraderApi.h").exists(),
                "Missing Linux CTP SDK under {}",
                vendor_dir.display()
            );

            build.include(&vendor_dir);

            println!("cargo:rustc-link-search=native={}", vendor_dir.display());
            println!("cargo:rustc-link-lib=dylib:+verbatim=thosttraderapi_se.so");
            println!("cargo:rustc-link-lib=dylib:+verbatim=thostmduserapi_se.so");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", vendor_dir.display());
        }
        ("windows", "x86_64") => {
            let vendor_dir = workspace_root.join("vendor/windows-x86_64");
            assert!(
                vendor_dir.join("ThostFtdcTraderApi.h").exists(),
                "Missing Windows CTP SDK under {}",
                vendor_dir.display()
            );

            build.include(&vendor_dir);

            println!("cargo:rustc-link-search=native={}", vendor_dir.display());
            println!("cargo:rustc-link-lib=dylib=thosttraderapi_se");
            println!("cargo:rustc-link-lib=dylib=thostmduserapi_se");
        }
        (os, arch) => {
            panic!("Unsupported CTP target platform: {os}-{arch}");
        }
    }

    build.compile("rapier_ctp_shim");
}
