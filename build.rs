fn main() {
    tauri_build::build();
    // The same executable serves CLI and UI. Resolve GUI imports on first use.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo:rustc-link-arg=delayimp.lib");
        for dll in [
            "ole32",
            "comctl32",
            "shlwapi",
            "shell32",
            "combase",
            "user32",
            "gdi32",
            "dwmapi",
            "imm32",
            "msimg32",
            "oleaut32",
            "crypt32",
            "advapi32",
            "bcrypt",
            "ws2_32",
            "api-ms-win-core-winrt-error-l1-1-0",
        ] {
            println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}.dll");
        }
    }
}
