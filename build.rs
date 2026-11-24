fn main() {
    let target = std::env::var("TARGET").unwrap();
    println!("cargo:rustc-env=AXC_HOST={target}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=runtime/src/windows_output.rs");

    if target == "x86_64-pc-windows-msvc" {
        let object = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap())
            .join("windows_output.obj");
        let status = std::process::Command::new(std::env::var_os("RUSTC").unwrap())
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
