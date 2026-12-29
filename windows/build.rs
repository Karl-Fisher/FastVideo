use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=fastvideo.rc");
    println!("cargo:rerun-if-changed=../assets/fastvideo.ico");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let (mut compiler, output) = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        let path = out.join("fastvideo.res");
        let mut rc = Command::new("rc.exe");
        rc.args(["/nologo", "/fo"]).arg(&path).arg("fastvideo.rc");
        (rc, path)
    } else {
        let path = out.join("fastvideo.o");
        let mut rc = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()));
        rc.args(["-i", "fastvideo.rc", "-O", "coff", "-o"])
            .arg(&path);
        (rc, path)
    };
    assert!(
        compiler
            .status()
            .expect("Windows resource compiler")
            .success()
    );
    println!("cargo:rustc-link-arg={}", output.display());
}
