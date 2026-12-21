use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/uway.ico");
    println!("cargo:rerun-if-changed=assets/uway.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("uway.res");
    let sdk = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .and_then(|dir| fs::read_dir(dir.join("Windows Kits/10/bin")).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|dir| dir.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max();
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or(sdk)
        .unwrap_or_else(|| "rc.exe".into());
    let status = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("assets/uway.rc")
        .status()
        .expect("Windows SDK resource compiler (rc.exe)");
    assert!(status.success(), "Could not embed UWay icon");
    println!("cargo:rustc-link-arg-bin=uway={}", out.display());
}
