use std::{env, error::Error, fs, path::Path, process::Command};

include!("src/mark.rs");

/// The program file's own icon, in the sizes Windows asks for.
fn icon() -> Vec<u8> {
    let sides = [16u32, 20, 24, 32, 40, 48, 64, 256];
    let mut head = vec![0, 0, 1, 0, sides.len() as u8, 0];
    let mut pictures = Vec::new();
    let mut at = 6 + 16 * sides.len();
    for side in sides {
        let mut picture = Vec::new();
        // The height counts twice, because old icons carry a second picture for see-through parts.
        for number in [40, side, side * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            picture.extend(number.to_le_bytes());
        }
        let pixels = mark(side);
        for line in pixels.chunks(side as usize * 4).rev() {
            for p in line.chunks(4) {
                picture.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        picture.resize(picture.len() + (side.div_ceil(32) * 4 * side) as usize, 0);
        let short = side as u8; // 256 is written as 0.
        head.extend([short, short, 0, 0, 1, 0, 32, 0]);
        head.extend((picture.len() as u32).to_le_bytes());
        head.extend((at as u32).to_le_bytes());
        at += picture.len();
        pictures.extend(picture);
    }
    head.extend(pictures);
    head
}

/// What Windows has to know before it starts the program: which versions it was made for, that it needs no administrator, and
/// that it draws sharply on every screen by itself. Without the first one Windows treats it like a program from 2012, and
/// may ask whether "Headroom-Setup" was installed correctly.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Headroom" version="1.0.0.0" processorArchitecture="amd64"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
</assembly>
"#;

/// The icon, and what Windows shows about the file: in its properties, in Task Manager and when it asks for permission.
fn about(version: &str) -> String {
    let mut numbers: Vec<&str> = version.split('.').collect();
    numbers.resize(4, "0");
    let four = numbers.join(",");
    let words = [
        ("FileDescription", "Headroom"),
        ("ProductName", "Headroom"),
        ("CompanyName", "Headroom, a free and open program"),
        ("LegalCopyright", "GNU General Public License, version 3"),
        ("InternalName", "headroom"),
        ("OriginalFilename", "headroom.exe"),
        ("FileVersion", version),
        ("ProductVersion", version),
    ];
    let words: String = { words.iter() }
        .map(|(name, value)| format!("VALUE \"{name}\", \"{value}\"\n"))
        .collect();
    format!(
        "1 ICON \"headroom.ico\"\n1 VERSIONINFO\nFILEVERSION {four}\nPRODUCTVERSION {four}\nFILEOS 0x40004\nFILETYPE 1\n\
         BEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904b0\"\nBEGIN\n{words}END\nEND\n\
         BLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 1200\nEND\nEND\n"
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/mark.rs");

    let out = env::var("OUT_DIR")?;
    let out = Path::new(&out);
    // The compiler adds a manifest of its own, which knows nothing of Windows 10, and two of them do not go together. It
    // looks for a file with a certain name, and finds this empty one first. It cannot read a path with spaces, but it works
    // in the main folder of the source code, so the way from there will do.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    let place = root.and_then(|root| out.strip_prefix(root).ok());
    let place = place.unwrap_or(out).display().to_string();
    let told = !place.contains(' ');
    if !told {
        println!(
            "cargo:warning=a space in a folder name: Windows is not told what the program is made for"
        );
    }

    fs::write(out.join("headroom.ico"), icon())?;
    fs::write(out.join("headroom.manifest"), MANIFEST)?;
    fs::write(out.join("empty.rc"), "1 RCDATA { \"x\" }\n")?;
    let mut rc = about(&env::var("CARGO_PKG_VERSION")?);
    if told {
        rc += "1 24 \"headroom.manifest\"\n";
    }
    fs::write(out.join("headroom.rc"), rc)?;
    let make = |from: &str, to: &str| {
        let made = Command::new("windres")
            .args([from, "-O", "coff", "-o", to])
            .current_dir(out)
            .status();
        made.is_ok_and(|status| status.success())
    };
    if make("headroom.rc", "icon.o") && make("empty.rc", "default-manifest.o") {
        let object = out.join("icon.o");
        println!("cargo:rustc-link-arg-bins={}", object.display());
        if told {
            println!("cargo:rustc-link-arg-bins=-B{place}");
        }
    } else {
        println!("cargo:warning=windres was not found, so the program file has no icon");
    }
    Ok(())
}
