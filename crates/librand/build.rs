//! Puts the icon and the version into the program file on Windows.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, fs, path::Path};

    println!("cargo:rerun-if-changed=assets/icon.ico");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    let icon = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("assets/icon.ico");
    let icon = icon.display().to_string().replace('\\', "/");
    let version = env::var("CARGO_PKG_VERSION")?;
    let numbers: Vec<_> = version.split(['.', '-', '+']).take(3).collect();
    let numbers = format!("{},0", numbers.join(","));
    // The manifest comes with the interface toolkit.
    let script = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
{{
  BLOCK "StringFileInfo"
  {{
    BLOCK "040904b0"
    {{
      VALUE "FileDescription", "lib·rand"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "librand"
      VALUE "LegalCopyright", "MIT license"
      VALUE "OriginalFilename", "librand.exe"
      VALUE "ProductName", "lib·rand"
      VALUE "ProductVersion", "{version}"
    }}
  }}
  BLOCK "VarFileInfo"
  {{
    VALUE "Translation", 0x409, 1200
  }}
}}
"#
    );
    let file = Path::new(&env::var("OUT_DIR")?).join("librand.rc");
    fs::write(&file, script)?;
    embed_resource::compile(&file, embed_resource::NONE).manifest_optional()?;
    Ok(())
}
