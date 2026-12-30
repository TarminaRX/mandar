use std::path::{Path, PathBuf};
use std::process::Command;

const SYSTEM_LIBRARIES: [&str; 5] = ["c++", "icucore", "iconv", "resolv", "z"];
const SYSTEM_FRAMEWORKS: [&str; 4] = [
    "CoreFoundation",
    "CoreServices",
    "Security",
    "SystemConfiguration",
];

fn main() {
    let target = required_env("TARGET");
    if !target.ends_with("-apple-darwin") {
        panic!("curl-impersonate-sys only supports macOS, not {target}. Build without the `impersonate` feature.");
    }

    let library_dir = vendored_library_dir(&target);
    let archive_path = library_dir.join("libcurl-impersonate.a");
    println!("cargo:rerun-if-changed={}", archive_path.display());
    if !archive_path.exists() {
        panic!(
            "{} is missing. Run `bash scripts/fetch-libcurl-impersonate.sh {target}` first.",
            archive_path.display()
        );
    }

    println!("cargo:rustc-link-search=native={}", library_dir.display());
    println!("cargo:rustc-link-lib=static=curl-impersonate");
    link_clang_runtime();

    for library in SYSTEM_LIBRARIES {
        println!("cargo:rustc-link-lib=dylib={library}");
    }
    for framework in SYSTEM_FRAMEWORKS {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn required_env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|error| panic!("{name} is not set by cargo: {error}"))
}

fn vendored_library_dir(target: &str) -> PathBuf {
    Path::new(&required_env("CARGO_MANIFEST_DIR"))
        .join("../../vendor/libcurl-impersonate")
        .join(target)
}

// The archive calls `__isPlatformVersionAtLeast`, which rustc's `-nodefaultlibs` link leaves out.
fn link_clang_runtime() {
    let output = Command::new("clang")
        .arg("--print-runtime-dir")
        .output()
        .unwrap_or_else(|error| panic!("failed to run clang: {error}"));
    let runtime_dir = String::from_utf8_lossy(&output.stdout);

    println!("cargo:rustc-link-search=native={}", runtime_dir.trim());
    println!("cargo:rustc-link-lib=static=clang_rt.osx");
}
