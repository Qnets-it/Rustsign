// Without a console window. The tests need one for their report.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod bit4id;
#[cfg(target_os = "macos")]
mod bundle;
mod pades;
mod reader;
mod settings;
mod shortcut;
mod signer;
#[cfg(test)]
mod tests;
mod token;
mod translate;
mod ui;

use gtk4::{gio, glib, prelude::*};

fn main() -> glib::ExitCode {
    #[cfg(target_os = "macos")]
    bundle::use_own_files();
    let app = libadwaita::Application::builder()
        .application_id("network.qnets.Rustsign")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_activate(|app| ui::open(app, vec![]));
    app.connect_open(|app, files, _| {
        ui::open(app, files.to_vec());
    });
    app.run()
}
