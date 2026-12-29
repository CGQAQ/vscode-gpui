use std::{env, fs, path::Path};

const ICON: &str = "assets/icon/code-gpui.ico";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={ICON}");
    let target = |name: &str| env::var(name).unwrap_or_default();
    // Which browsers show the pages of extensions: a web view of the system, or
    // one that is installed and draws them. Checks try the second one on Windows.
    println!("cargo::rustc-check-cfg=cfg(native_pages, drawn_pages, keyring)");
    let system = target("CARGO_CFG_TARGET_OS");
    let native = matches!(&*system, "macos" | "windows");
    if native {
        println!("cargo::rustc-cfg=native_pages");
    }
    if !native || system == "windows" && env::var_os("CARGO_FEATURE_SMOKE").is_some() {
        println!("cargo::rustc-cfg=drawn_pages");
    }
    // Whether secrets need the keyring of a desktop, which can be missing.
    // Checks try this on other systems, too.
    if !native || env::var_os("CARGO_FEATURE_SMOKE").is_some() {
        println!("cargo::rustc-cfg=keyring");
    }
    if target("CARGO_CFG_TARGET_OS") == "windows" {
        // Building a large window takes more than the 1 MiB main-thread stack that
        // Windows reserves by default. Match the 8 MiB of macOS and Linux.
        let msvc = target("CARGO_CFG_TARGET_ENV") == "msvc";
        let option = if msvc {
            "/STACK:8388608"
        } else {
            "-Wl,--stack,8388608"
        };
        println!("cargo::rustc-link-arg-bins={option}");
        // The linker of GNU does not read such a file.
        if msvc {
            let file = Path::new(&target("OUT_DIR")).join("icon.res");
            let written = fs::read(ICON)
                .map_err(|error| error.to_string())
                .and_then(|ico| resources(&ico).ok_or("not an icon".into()))
                .and_then(|res| fs::write(&file, res).map_err(|error| error.to_string()));
            match written {
                Ok(()) => println!("cargo::rustc-link-arg-bins={}", file.display()),
                Err(error) => println!("cargo::warning=The programs have no icon. {ICON}: {error}"),
            }
        }
    }
}

/// Pack an icon the way the resource compiler of Windows does it: each picture,
/// and a list of them. The list has the number 1, where GPUI looks for the icon
/// of its windows.
fn resources(ico: &[u8]) -> Option<Vec<u8>> {
    const PICTURE: u16 = 3;
    const LIST: u16 = 14;
    let count = u16::from_le_bytes(*ico.get(4..)?.first_chunk()?);
    let mut list = ico.get(..6)?.to_vec();
    let mut out = Vec::new();
    // An empty one at the start tells the linker what kind of file this is.
    add(&mut out, 0, 0, &[]);
    for number in 1..=count {
        let entry = ico.get(usize::from(number) * 16 - 10..)?.get(..16)?;
        let field = |at: usize| {
            let bytes = *entry[at..].first_chunk()?;
            usize::try_from(u32::from_le_bytes(bytes)).ok()
        };
        let (size, start) = (field(8)?, field(12)?);
        add(&mut out, PICTURE, number, ico.get(start..)?.get(..size)?);
        list.extend(&entry[..12]);
        list.extend(number.to_le_bytes());
    }
    add(&mut out, LIST, 1, &list);
    Some(out)
}

fn add(out: &mut Vec<u8>, kind: u16, number: u16, data: &[u8]) {
    const HEAD: u32 = 32;
    out.extend(u32::try_from(data.len()).unwrap_or(0).to_le_bytes());
    out.extend(HEAD.to_le_bytes());
    for name in [kind, number] {
        out.extend(0xffff_u16.to_le_bytes());
        out.extend(name.to_le_bytes());
    }
    // No version, no language.
    out.extend([0; 16]);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
