mod bit4id;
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
    let app = libadwaita::Application::builder()
        .application_id("network.qnets.OpenTrueSign")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_activate(|app| ui::open(app, None));
    app.connect_open(|app, files, _| {
        for file in files {
            ui::open(app, Some(file.clone()));
        }
    });
    app.run()
}
