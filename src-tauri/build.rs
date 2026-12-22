fn main() {
    println!("cargo:rerun-if-env-changed=JOBDESK_CODEX_EXE");
    if let Some(path) = std::env::var_os("JOBDESK_CODEX_EXE") {
        println!(
            "cargo:rustc-env=JOBDESK_CODEX_EXE={}",
            path.to_string_lossy()
        );
    }
    tauri_build::build()
}
