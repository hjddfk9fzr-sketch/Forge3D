use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/forge3d.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let target = env::var("TARGET").expect("Cargo target");
    let msvc = target.ends_with("-msvc");
    let compiler = if msvc {
        "rc.exe".into()
    } else {
        env::var_os("WINDRES").unwrap_or_else(|| {
            if env::var("HOST").as_deref() == Ok(&target) {
                "windres".into()
            } else {
                let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("target architecture");
                format!("{arch}-w64-mingw32-windres").into()
            }
        })
    };
    let result = if msvc {
        "forge3d-icon.res"
    } else {
        "forge3d-icon.o"
    };
    fs::copy("assets/forge3d.ico", out.join("forge3d.ico")).expect("copy Forge3D icon");
    fs::write(out.join("forge3d-icon.rc"), "1 ICON \"forge3d.ico\"\n")
        .expect("write Windows resources");
    let mut command = Command::new(compiler);
    command.current_dir(&out);
    if msvc {
        command.args(["/nologo", "/foforge3d-icon.res", "forge3d-icon.rc"]);
    } else {
        command.args(["-i", "forge3d-icon.rc", "-O", "coff", "-o", result]);
    }
    assert!(
        command
            .status()
            .expect("run Windows resource compiler")
            .success(),
        "could not embed Forge3D icon"
    );
    println!(
        "cargo:rustc-link-arg-bin=forge3d={}",
        out.join(result).display()
    );
}
