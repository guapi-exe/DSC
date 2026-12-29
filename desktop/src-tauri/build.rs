use std::{env, path::PathBuf, process::Command};

// Keep native build dependencies on the host compiler when cross-checking Linux.
fn linux_tool(name: &str, fallback: &str) -> std::ffi::OsString {
    let target = env::var("TARGET").expect("Cargo target");
    let mut tool = None;
    for key in [format!("{name}_{target}"), format!("{name}_{}", target.replace('-', "_")), name.to_string()] {
        println!("cargo:rerun-if-env-changed={key}");
        if tool.is_none() { tool = env::var_os(&key); }
    }
    tool.unwrap_or_else(|| fallback.into())
}

fn build_linux_audio() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("dsc_music.o");
    println!("cargo:rerun-if-changed=src/music/linux.c");
    let status = Command::new(linux_tool("CC", "cc"))
        .args(["-std=c11", "-O2", "-fPIC", "-c", "src/music/linux.c", "-o"])
        .arg(&object)
        .status()
        .expect("a C compiler is required to build Linux audio");
    assert!(
        status.success(),
        "failed to compile Linux audio (libpulse-dev required)"
    );
    let status = Command::new(linux_tool("AR", "ar"))
        .arg("crs")
        .arg(out.join("libdsc_music.a"))
        .arg(&object)
        .status()
        .expect("failed to run Linux ar");
    assert!(status.success(), "failed to archive Linux audio");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=dsc_music");
    println!("cargo:rustc-link-lib=pulse");
}

fn build_macos_audio() {
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => panic!("unsupported macOS architecture: {other}"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("dsc_music.o");
    println!("cargo:rerun-if-changed=src/music/macos.m");
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-arch",
            arch,
            "-mmacosx-version-min=13.0",
            "-fobjc-arc",
            "-fblocks",
            "-O2",
            "-c",
            "src/music/macos.m",
            "-o",
        ])
        .arg(&object)
        .status()
        .expect("Xcode command line tools are required to build macOS audio");
    assert!(status.success(), "failed to compile macOS audio");
    let status = Command::new("xcrun")
        .args(["--sdk", "macosx", "ar", "crs"])
        .arg(out.join("libdsc_music.a"))
        .arg(&object)
        .status()
        .expect("failed to run macOS ar");
    assert!(status.success(), "failed to archive macOS audio");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=dsc_music");
    println!("cargo:rustc-link-lib=objc");
    for framework in [
        "Foundation",
        "CoreFoundation",
        "CoreGraphics",
        "CoreMedia",
        "ScreenCaptureKit",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn main() {
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => build_macos_audio(),
        Ok("linux") => build_linux_audio(),
        _ => (),
    }
    tauri_build::build()
}
