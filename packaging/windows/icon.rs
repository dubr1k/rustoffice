// Проводник читает ресурс EXE до запуска окна, в том числе в переносной копии.
use std::{env, io, path::PathBuf, process::Command};

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../packaging/windows/icon.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return Ok(());
    }

    let dir = "../../packaging/windows";
    println!("cargo::rerun-if-changed={dir}/rustoffice.ico");
    println!("cargo::rerun-if-changed={dir}/rustoffice.rc");
    let resource =
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR")).join("rustoffice.res");
    let compile = |tool: &str, flags: &[&str]| {
        Command::new(tool)
            .current_dir(dir)
            .args(flags)
            .arg("/FO")
            .arg(&resource)
            .arg("rustoffice.rc")
            .status()
    };
    let status = match compile("llvm-rc", &["/no-preprocess"]) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && cfg!(windows) => {
            compile("rc.exe", &["/nologo"])
        }
        result => result,
    }
    .map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("RustOffice icon (llvm-rc or rc.exe): {e}"),
        )
    })?;
    if !status.success() {
        return Err(io::Error::other(format!("rustoffice.rc: {status}")));
    }
    println!("cargo::rustc-link-arg-bins={}", resource.display());
    Ok(())
}
