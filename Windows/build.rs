fn main() {
    let dst = std::env::var("OUT_DIR").unwrap() + "/icon.o";
    assert!(std::process::Command::new("windres")
        .args(["app.rc", "-O", "coff", "-o", &dst])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-arg={dst}");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=BetterShot.ico");
}
