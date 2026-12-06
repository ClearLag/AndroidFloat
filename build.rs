fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/scrcpy-bundle.zip");

    // Compile Windows resource (.res) for app icon if windres is available
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let rc_path = format!("{}/app.rc", out_dir);
    let res_path = format!("{}/app.res", out_dir);
    let ico_path = std::fs::canonicalize("assets/app.ico")
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    // Strip \\?\ prefix if present
    let ico_clean = ico_path.trim_start_matches("//?/").trim_start_matches("\\\\?\\");
    std::fs::write(&rc_path, format!("1 ICON \"{}\"\n", ico_clean)).unwrap();

    // Try llvm-windres or windres if present on PATH; otherwise skip gracefully
    let windres_candidates = ["x86_64-w64-mingw32-windres", "windres", "llvm-windres"];
    for tool in windres_candidates {
        if let Ok(status) = std::process::Command::new(tool)
            .args([&rc_path, "-O", "coff", "-o", &res_path])
            .status()
        {
            if status.success() {
                println!("cargo:rustc-link-arg={}", res_path);
                return;
            }
        }
    }
}
