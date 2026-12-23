// Building a large window takes more than the 1 MiB main-thread stack that
// Windows reserves by default. Match the 8 MiB of macOS and Linux.
fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let target = |name: &str| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" {
        let option = if target("CARGO_CFG_TARGET_ENV") == "msvc" {
            "/STACK:8388608"
        } else {
            "-Wl,--stack,8388608"
        };
        println!("cargo::rustc-link-arg-bins={option}");
    }
}
