//! Gives the Windows program its icon, its name and its version, from `branding.toml`.

#[allow(dead_code)]
#[path = "src/icon.rs"]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=../../branding.toml");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // So other programs can see it (`main.rs`).
        println!("cargo:rustc-link-arg-bins=/EXPORT:RTSSHooksCompatibility,DATA");
        // What the program needs of Windows comes from Windows' own folder, never from the one the program is in, where
        // another program's file may have the same name.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        windows();
    }
}

/// Sharp letters on every screen and Windows' present look, also in a message before there is a window.
#[cfg(windows)]
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
  </windowsSettings></application>
</assembly>
"#;

#[cfg(windows)]
fn windows() {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    let branding = std::fs::read_to_string("../../branding.toml").unwrap();
    let value = |key: &str| {
        let line = branding.lines().find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('=')).unwrap_or_else(|| panic!("branding.toml has no {key}"));
        line.trim().trim_matches('"').to_owned()
    };
    let (name, id) = (value("name"), value("id"));
    let frames: Vec<IcoFrame> = [16, 20, 24, 32, 40, 48, 64, 128, 256].iter().map(|s| IcoFrame::as_png(&icon::draw(*s, icon::CASE), *s, *s, image::ExtendedColorType::Rgba8).unwrap()).collect();
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon.ico");
    IcoEncoder::new(std::fs::File::create(&path).unwrap()).encode_images(&frames).unwrap();
    let mut r = winresource::WindowsResource::new();
    r.set_icon(path.to_str().unwrap());
    r.set_manifest(MANIFEST);
    r.set("ProductName", &name).set("FileDescription", &name).set("InternalName", &id).set("OriginalFilename", &format!("{id}.exe")).set("LegalCopyright", "Copyright (C) 2026 SulphurS16. GNU GPL, version 3 or later");
    r.compile().unwrap();
}
