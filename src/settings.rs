//! What the app remembers between runs, in the user's configuration folder.
use gtk4::glib;
use std::{fs, path::PathBuf};

pub fn dir() -> PathBuf {
    glib::user_config_dir().join("opentruesign")
}

/// The image that goes in the stamp, if the user chose one.
pub fn stamp_image() -> PathBuf {
    dir().join("stamp.png")
}

/// Makes the folder that `file` goes in.
pub fn make_parent(file: &std::path::Path) -> std::io::Result<()> {
    file.parent().map_or(Ok(()), fs::create_dir_all)
}
