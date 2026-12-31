//! Puts the AppImage in the applications menu, which nothing else does for it.
use crate::{settings::make_parent, signer::Result, translate::tr};
use gtk4::glib;
use std::{
    fs,
    path::{Path, PathBuf},
};

const ENTRY: &str = include_str!("../packaging/appimage/network.qnets.OpenTrueSign.desktop");
pub const ICON: &[u8] = include_bytes!("../packaging/appimage/network.qnets.OpenTrueSign.svg");

/// The AppImage this runs from, if it does.
pub fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from)
}

fn entry_path(data: &Path) -> PathBuf {
    data.join("applications/network.qnets.OpenTrueSign.desktop")
}

pub fn is_installed() -> bool {
    entry_path(&glib::user_data_dir()).exists()
}

pub fn install(appimage: &Path) -> Result<()> {
    install_in(&glib::user_data_dir(), appimage)
}

pub fn install_in(data: &Path, appimage: &Path) -> Result<()> {
    let path = appimage
        .to_str()
        .ok_or(tr("The app's folder has an unusual name"))?;
    let icon = data.join("icons/hicolor/scalable/apps/network.qnets.OpenTrueSign.svg");
    let entry = entry_path(data);
    make_parent(&icon)?;
    make_parent(&entry)?;
    fs::write(icon, ICON)?;
    fs::write(
        entry,
        ENTRY.replace("Exec=opentruesign", &format!("Exec={}", quote(path))),
    )?;
    Ok(())
}

/// Quotes a program for Exec, whose value is unescaped twice: as a string, then as an argument.
fn quote(program: &str) -> String {
    let mut quoted = String::from("\"");
    for c in program.chars() {
        match c {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => quoted.extend([r"\\", c.encode_utf8(&mut [0; 4])]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted + "\""
}
