//! Makes GTK use the files inside the macOS app, as nothing else tells it where they are.
use std::{env, process::Command};

/// Must run before anything else, as changing the environment is only safe with a single thread.
pub fn use_own_files() {
    let Ok(program) = env::current_exe() else {
        return;
    };
    let resources = program.with_file_name("../Resources");
    let set = |name: &str, file: &str| unsafe { env::set_var(name, resources.join(file)) };
    if !resources.join("share").is_dir() {
        return; // not in an app, such as with `cargo run`
    }
    set("XDG_DATA_DIRS", "share");
    set("GSETTINGS_SCHEMA_DIR", "share/glib-2.0/schemas");
    set("GDK_PIXBUF_MODULE_FILE", "loaders.cache");
    set("FONTCONFIG_PATH", "fonts");
    // Apps opened from Finder are not told the user's language.
    if env::var_os("LANG").is_none()
        && let Ok(locale) = Command::new("/usr/bin/defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
    {
        let locale = String::from_utf8_lossy(&locale.stdout);
        let locale = locale.trim().split('@').next().unwrap_or_default();
        if !locale.is_empty() {
            unsafe { env::set_var("LANG", format!("{locale}.UTF-8")) };
        }
    }
}
