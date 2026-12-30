use std::env;
use std::path::PathBuf;
use std::process::Command;

/// Reads videos in the Mac and the iPhone app.
const FRAME_DECODER: &str = "../../ios-companion/Sources/Media/FrameDecoder.swift";

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    println!("cargo:rerun-if-changed=swift");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={FRAME_DECODER}");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let module_cache_dir = out_dir.join("module-cache");
    std::fs::create_dir_all(&module_cache_dir).expect("Failed to create swift module cache dir");
    let lib_path = out_dir.join("libmacos_bridge_swift.a");

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".to_string());
    let swift_arch = match target_arch.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => other,
    };
    let target_triple = format!("{}-apple-macosx13.0", swift_arch);

    let status = Command::new("swiftc")
        .args([
            "-parse-as-library",
            "-emit-library",
            "-static",
            "-O",
            "-whole-module-optimization",
            "-module-name",
            "LivePhotoBridge",
            "-module-cache-path",
            module_cache_dir.to_str().unwrap(),
            "-target",
            &target_triple,
            "swift/LivePhotoBridge.swift",
            "swift/WallpaperEdit.swift",
            "swift/ClipAnalysis.swift",
            "swift/SourceInfo.swift",
            "swift/Extras.swift",
            FRAME_DECODER,
            "-o",
            lib_path.to_str().unwrap(),
        ])
        .status()
        .expect("Failed to invoke swiftc");

    assert!(status.success(), "swiftc failed to compile the Swift bridge");

    // Find Swift stdlib search paths so static linking succeeds cleanly
    if let Ok(output) = Command::new("xcrun")
        .args(["--show-sdk-path"])
        .output()
    {
        if output.status.success() {
            let sdk = String::from_utf8_lossy(&output.stdout).trim().to_string();
            println!("cargo:rustc-link-search=native={}/usr/lib/swift", sdk);
        }
    }

    // Toolchain Swift runtime directory (for concurrency/compatibility libs)
    if let Ok(output) = Command::new("xcode-select").args(["-p"]).output() {
        if output.status.success() {
            let dev_dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let swift_lib = format!("{}/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/macosx", dev_dir);
            if PathBuf::from(&swift_lib).exists() {
                println!("cargo:rustc-link-search=native={}", swift_lib);
            }
            let swift_lib_clt = "/Library/Developer/CommandLineTools/usr/lib/swift/macosx";
            if PathBuf::from(swift_lib_clt).exists() {
                println!("cargo:rustc-link-search=native={}", swift_lib_clt);
            }
        }
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=macos_bridge_swift");

    // Link macOS frameworks used by LivePhotoBridge.swift
    for fw in [
        "Foundation",
        "AVFoundation",
        "CoreMedia",
        "CoreVideo",
        "CoreGraphics",
        "CoreImage",
        "ImageIO",
        "UniformTypeIdentifiers",
        "Photos",
        "AppKit",
        "IOKit",
        "ImageCaptureCore",
    ] {
        println!("cargo:rustc-link-lib=framework={}", fw);
    }

    // Add rpath for macOS system Swift runtime
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}
