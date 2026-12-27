use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
    let linker_script = manifest_dir.join("../arch/x86_64/linker.ld");
    let linker_script = linker_script
        .canonicalize()
        .unwrap_or_else(|err| panic!("cannot find {}: {err}", linker_script.display()));
    let isr_asm = manifest_dir.join("../arch/x86_64/isr.S");
    let isr_asm = isr_asm
        .canonicalize()
        .unwrap_or_else(|err| panic!("cannot find {}: {err}", isr_asm.display()));

    println!("cargo:rerun-if-changed={}", linker_script.display());
    println!("cargo:rerun-if-changed={}", isr_asm.display());
    println!("cargo:rerun-if-changed=build.rs");

    // Build metadata. These are compile-time constants consumed by the kernel
    // (see `crate::BUILD_*` in main.rs). They are best-effort: missing git or
    // a non-git tree falls back to "unknown" instead of failing the build.
    let commit =
        git_output(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let commit_full = git_output(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = git_output(&["status", "--porcelain"])
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let commit_label = if dirty {
        format!("{commit}-dirty")
    } else {
        commit
    };

    // SOURCE_DATE_EPOCH (seconds since epoch) makes builds reproducible when
    // set; otherwise we use the build host's current UTC time.
    let build_date = match env::var("SOURCE_DATE_EPOCH") {
        Ok(value) if !value.is_empty() => value,
        _ => {
            // Fall back to a best-effort UTC timestamp via the `date` command.
            Command::new("date")
                .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| "unknown".into())
        }
    };

    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        // Cargo sets PROFILE for the build script's own compilation, not the
        // target. OPT_LEVEL is a more reliable signal of the kernel profile.
        match env::var("OPT_LEVEL").as_deref() {
            Ok("0") => "dev",
            Ok(_) => "release",
            Err(_) => "unknown",
        }
    };

    println!("cargo:rustc-env=GEMINI_BUILD_COMMIT={commit_label}");
    println!("cargo:rustc-env=GEMINI_BUILD_COMMIT_FULL={commit_full}");
    println!("cargo:rustc-env=GEMINI_BUILD_DATE={build_date}");
    println!("cargo:rustc-env=GEMINI_BUILD_PROFILE={profile}");
    println!("cargo:rustc-env=GEMINI_BUILD_ARCH=x86_64");
    println!("cargo:rustc-env=GEMINI_BUILD_TARGET=x86_64-unknown-none");

    println!("cargo:rustc-link-arg-bins=-T{}", linker_script.display());
}

fn git_output(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
