//! Puts the icon, the version details and the manifest into the exe.
//! It writes the resource file by hand, so building needs nothing but Rust and Microsoft's linker.

use std::path::Path;
use std::{env, fs};

const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;
const ENGLISH: u16 = 0x0409;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    if env::var("CARGO_CFG_WINDOWS").is_err() || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let mut file = resource(0, 0, &[]);
    add_icon(&mut file, &fs::read("assets/fjaer.ico").expect("icon"));
    file.extend(resource(VERSION, 1, &version()));
    file.extend(resource(MANIFEST, 1, &fs::read("assets/fjaer.manifest").expect("manifest")));

    let path = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("fjaer.res");
    fs::write(&path, file).expect("resource file");
    println!("cargo:rustc-link-arg-bins={}", path.display());
    // Load Windows' own libraries from the system folder only, never from next to the exe.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    if env::var("PROFILE").as_deref() == Ok("release") {
        // Leave out the build time and the debug file's name, so that the same source gives the same exe.
        println!("cargo:rustc-link-arg-bins=/Brepro");
        println!("cargo:rustc-link-arg-bins=/DEBUG:NONE");
    }
}

fn resource(kind: u16, name: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // size of this header
    out.extend([0xffff, kind, 0xffff, name].map(u16::to_le_bytes).concat());
    out.extend(0u32.to_le_bytes());
    out.extend(
        [if kind == 0 { 0 } else { 0x1030 }, if kind == 0 { 0 } else { ENGLISH }].map(u16::to_le_bytes).concat(),
    );
    out.extend([0; 8]);
    out.extend(data);
    pad(&mut out);
    out
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

/// An .ico file is a list of pictures. In an exe, each picture is a resource of its own.
fn add_icon(file: &mut Vec<u8>, ico: &[u8]) {
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for (id, entry) in (1..=count).zip(ico[6..].as_chunks::<16>().0) {
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().expect("4 bytes")) as usize;
        let (size, start) = (number(8), number(12));
        file.extend(resource(ICON, id, &ico[start..start + size]));
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    file.extend(resource(ICON_GROUP, 1, &group));
}

/// What Windows shows under Properties > Details.
fn version() -> Vec<u8> {
    let version = env!("CARGO_PKG_VERSION");
    let mut parts = version.split(['.', '-']).map(|part| part.parse::<u32>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    let fixed: [u32; 13] = [0xfeef_04bd, 0x1_0000, high, low, high, low, 0x3f, 0, 0x4_0004, 1, 0, 0, 0];

    let strings = [
        ("CompanyName", "Fjær"),
        ("FileDescription", "Fjær"),
        ("FileVersion", version),
        ("InternalName", "fjaer"),
        ("LegalCopyright", "MIT licence. Not affiliated with Spotify."),
        ("OriginalFilename", "fjaer.exe"),
        ("ProductName", "Fjær"),
        ("ProductVersion", version),
    ]
    .map(|(key, value)| {
        let text = wide(value);
        block(key, &text, text.len() / 2, true, &[])
    });
    let table = block("040904b0", &[], 0, true, &strings);
    let language = block("Translation", &[ENGLISH, 0x04b0].map(u16::to_le_bytes).concat(), 4, false, &[]);
    block(
        "VS_VERSION_INFO",
        &fixed.map(u32::to_le_bytes).concat(),
        52,
        false,
        &[block("StringFileInfo", &[], 0, true, &[table]), block("VarFileInfo", &[], 0, true, &[language])],
    )
}

fn block(key: &str, value: &[u8], value_length: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = [0, value_length as u16, u16::from(text)].map(u16::to_le_bytes).concat();
    out.extend(wide(key));
    pad(&mut out);
    out.extend(value);
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let length = out.len() as u16;
    out[..2].copy_from_slice(&length.to_le_bytes());
    out
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
