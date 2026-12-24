//! Takes the place of a C compiler, of `ar` and of `pkg-config` while
//! `check-system.mjs` runs. A type check never reads what they make, so this
//! only creates the files, and every library exists.
use std::{env, fs, path::Path};

fn main() {
    let own = env::current_exe().unwrap_or_default();
    let args: Vec<String> = env::args().skip(1).collect();
    let has = |arg: &str| args.iter().any(|own| own == arg);
    if own.file_stem().is_some_and(|name| name == "pkg-config") {
        println!(
            "{}",
            match (has("--version"), has("--modversion")) {
                (true, _) => "0.29.2",
                (_, true) => "99.0.0",
                _ => "",
            }
        );
        return;
    }
    // Build scripts ask which compiler this is.
    if has("--version") || has("-v") {
        println!("clang version 17.0.0");
        return;
    }
    if has("-E") {
        println!("\"clang\"");
        return;
    }
    let mut all = args.iter();
    let mut made = None;
    while let Some(arg) = all.next() {
        if arg == "-o" {
            made = all.next().cloned();
        } else if let Some(path) = arg.strip_prefix("-o") {
            made = Some(path.into());
        } else if arg.ends_with(".a") && made.is_none() {
            made = Some(arg.clone());
        }
    }
    let Some(made) = made else {
        return;
    };
    if let Some(folder) = Path::new(&made).parent() {
        let _ = fs::create_dir_all(folder);
    }
    if let Err(error) = fs::write(&made, "") {
        eprintln!("Could not write {made}. {error}");
        std::process::exit(1);
    }
}
