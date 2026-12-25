use std::env;
use std::path::PathBuf;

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
    println!("cargo:rustc-link-arg-bins=-T{}", linker_script.display());
}
