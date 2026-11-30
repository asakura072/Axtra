use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let target = std::env::var("TARGET").unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap();
    let output_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    println!("cargo:rustc-env=AXC_HOST={target}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=runtime/src/windows_output.rs");
    println!("cargo:rerun-if-changed=runtime/src/windows_console.rs");

    let mut schema = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut schema);
    for path in [
        "src/alib.rs",
        "src/alib_codec.rs",
        "src/ast.rs",
        "src/parser.rs",
        "src/project.rs",
        "src/sema/mod.rs",
        "src/sema/expr.rs",
        "src/sema/modules.rs",
        "src/syntax.rs",
    ] {
        println!("cargo:rerun-if-changed={path}");
        std::fs::read(path)
            .expect("could not read compiler source")
            .hash(&mut schema);
    }
    println!("cargo:rustc-env=AXC_ALIB_SCHEMA={:016x}", schema.finish());
    let mut bytecode = DefaultHasher::new();
    for path in [
        "src/bytecode.rs",
        "src/alib_codec.rs",
        "src/abi.rs",
        "src/system_apis.rs",
    ] {
        println!("cargo:rerun-if-changed={path}");
        std::fs::read(path)
            .expect("could not read bytecode format source")
            .hash(&mut bytecode);
    }
    println!(
        "cargo:rustc-env=AXC_BYTECODE_SCHEMA={:016x}",
        bytecode.finish()
    );

    let targets = Command::new(&rustc)
        .args(["--print", "target-list"])
        .output()
        .expect("could not query built-in Rust targets");
    assert!(
        targets.status.success(),
        "could not query built-in Rust targets"
    );
    std::fs::write(output_dir.join("rust-targets.txt"), targets.stdout)
        .expect("could not save built-in Rust targets");

    if target == "x86_64-pc-windows-msvc" {
        let object = output_dir.join("windows_output.obj");
        let status = Command::new(rustc)
            .args([
                "--edition=2024",
                "--crate-type=lib",
                "--emit=obj",
                "--target",
            ])
            .arg(target)
            .args(["-C", "opt-level=s", "-C", "panic=abort"])
            .arg("runtime/src/windows_output.rs")
            .arg("-o")
            .arg(object)
            .status()
            .expect("could not compile the Windows output support");
        assert!(
            status.success(),
            "could not compile the Windows output support"
        );
    }
}
