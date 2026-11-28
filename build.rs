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
