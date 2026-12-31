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

/// Questions the app asks once.
#[derive(Clone, Copy)]
pub enum Question {
    Shortcut,
    Bit4id,
}

impl Question {
    fn key(self) -> &'static str {
        match self {
            Question::Shortcut => "shortcut",
            Question::Bit4id => "bit4id",
        }
    }
}

fn answers() -> (PathBuf, glib::KeyFile) {
    let path = dir().join("settings.ini");
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(&path, glib::KeyFileFlags::NONE); // missing the first time
    (path, file)
}

pub fn answer(question: Question) -> Option<bool> {
    answers().1.boolean("answers", question.key()).ok()
}

pub fn remember(question: Question, yes: bool) -> std::io::Result<()> {
    let (path, file) = answers();
    file.set_boolean("answers", question.key(), yes);
    make_parent(&path)?;
    fs::write(path, file.to_data())
}
