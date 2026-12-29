use crate::{
    pades::{self, Placement, STAMP_HEIGHT, STAMP_WIDTH},
    signer::{Result, Signer, common_name},
    token,
};
use gtk4::{self as gtk, gio, glib, prelude::*};
use openssl::x509::X509;
use std::{cell::RefCell, rc::Rc};

enum Key {
    Pkcs12(glib::Bytes),
    Token { certs: Vec<X509>, ca: Vec<X509> },
}

#[derive(Default)]
struct State {
    /// The bytes read when the file was opened, so what is previewed is what gets signed.
    file: Option<(gio::File, glib::Bytes)>,
    pdf: Option<poppler::Document>,
    /// Top-left corner of the stamp in page points.
    stamp: (f64, f64),
    key: Option<Key>,
}

struct Ui {
    window: gtk::ApplicationWindow,
    preview: gtk::DrawingArea,
    page: gtk::SpinButton,
    pades: gtk::CheckButton,
    cades: gtk::CheckButton,
    key_label: gtk::Label,
    certs: gtk::DropDown,
    secret: gtk::PasswordEntry,
    sign: gtk::Button,
    status: gtk::Label,
    state: RefCell<State>,
}

pub fn open(app: &gtk::Application, file: Option<gio::File>) {
    let label = |text: &str| {
        gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(36)
            .build()
    };
    let heading = |text: &str| {
        let l = label(text);
        l.add_css_class("heading");
        l
    };
    let cades = gtk::CheckButton::with_label("Any file, saved as .p7m (CAdES)");
    let ui = Rc::new(Ui {
        window: gtk::ApplicationWindow::builder()
            .application(app)
            .title("OpenTrueSign")
            .default_width(1000)
            .default_height(750)
            .build(),
        preview: gtk::DrawingArea::builder()
            .hexpand(true)
            .vexpand(true)
            .build(),
        page: gtk::SpinButton::with_range(1.0, 1.0, 1.0),
        pades: gtk::CheckButton::builder()
            .label("PDF with visible signature (PAdES)")
            .group(&cades)
            .build(),
        cades,
        key_label: label("Nothing selected"),
        certs: gtk::DropDown::builder().visible(false).build(),
        secret: gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .placeholder_text("PIN or password")
            .build(),
        sign: gtk::Button::with_label("Sign and save…"),
        status: label(""),
        state: RefCell::default(),
    });
    ui.preview
        .update_property(&[gtk::accessible::Property::Label("Page preview")]);
    ui.page
        .update_property(&[gtk::accessible::Property::Label("Page to stamp")]);
    ui.sign.add_css_class("suggested-action");
    ui.status.set_selectable(true);

    let open = gtk::Button::with_label("Open…");
    let token = gtk::Button::with_label("Smart card or USB token…");
    let pkcs12 = gtk::Button::with_label("Certificate file (.p12, .pfx)…");
    let header = gtk::HeaderBar::new();
    header.pack_start(&open);
    ui.window.set_titlebar(Some(&header));

    let side = gtk::Box::new(gtk::Orientation::Vertical, 8);
    side.set_width_request(300);
    for set_margin in [
        gtk::Box::set_margin_top,
        gtk::Box::set_margin_bottom,
        gtk::Box::set_margin_start,
        gtk::Box::set_margin_end,
    ] {
        set_margin(&side, 12);
    }
    side.append(&heading("Signature type"));
    side.append(&ui.pades);
    side.append(&ui.cades);
    side.append(&heading("Page to stamp"));
    side.append(&ui.page);
    side.append(&label("Click the page to move the stamp."));
    side.append(&heading("Sign with"));
    side.append(&token);
    side.append(&pkcs12);
    side.append(&ui.key_label);
    side.append(&ui.certs);
    side.append(&ui.secret);
    side.append(&ui.sign);
    side.append(&ui.status);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    content.append(&ui.preview);
    content.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    content.append(&side);
    ui.window.set_child(Some(&content));

    on_click(&open, &ui, async |ui| {
        if let Some(file) = choose(&ui, "Open a document", None).await {
            ui.load(file).await?;
        }
        Ok(())
    });
    on_click(&pkcs12, &ui, async |ui| {
        let Some(file) = choose(&ui, "Choose a certificate file", Some(&["*.p12", "*.pfx"])).await
        else {
            return Ok(());
        };
        let bytes = file.load_bytes_future().await?.0;
        ui.set_key(Key::Pkcs12(bytes), &name(&file));
        Ok(())
    });
    on_click(&token, &ui, async |ui| {
        let Some(file) = choose(&ui, "Choose your card's PKCS#11 driver", Some(&["*.so*"])).await
        else {
            return Ok(());
        };
        let path = file.path().ok_or("The driver must be a local file")?;
        ui.status.set_text("Reading the card…");
        let (certs, ca) = gio::spawn_blocking(move || token::certificates(&path))
            .await
            .map_err(|_| "Reading the card failed")??;
        let names: Vec<String> = certs.iter().map(|c| common_name(c)).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        ui.certs.set_model(Some(&gtk::StringList::new(&names)));
        ui.set_key(Key::Token { certs, ca }, &name(&file));
        ui.status.set_text("");
        Ok(())
    });
    on_click(&ui.sign, &ui, Ui::sign);

    ui.page.connect_value_changed(glib::clone!(
        #[weak(rename_to = area)]
        ui.preview,
        move |_| area.queue_draw()
    ));
    ui.pades.connect_toggled(glib::clone!(
        #[weak]
        ui,
        move |_| ui.refresh()
    ));
    ui.preview.set_draw_func(glib::clone!(
        #[weak]
        ui,
        move |_, cr, _, _| {
            let _ = ui.draw(cr); // cairo keeps its own error state, nothing to recover
        }
    ));
    let click = gtk::GestureClick::new();
    click.connect_pressed(glib::clone!(
        #[weak]
        ui,
        move |_, _, x, y| {
            let Some((_, scale, left, top)) = ui.shown_page() else {
                return;
            };
            ui.state.borrow_mut().stamp = ((x - left) / scale, (y - top) / scale);
            ui.preview.queue_draw();
        }
    ));
    ui.preview.add_controller(click);

    ui.refresh();
    ui.window.present();
    if let Some(file) = file {
        run(&ui, async move |ui| ui.load(file).await);
    }
    // The signal handlers hold weak references, the window keeps the state alive.
    let keep = RefCell::new(Some(ui.clone()));
    ui.window.connect_destroy(move |_| {
        keep.take();
    });
}

fn on_click(
    button: &gtk::Button,
    ui: &Rc<Ui>,
    action: impl AsyncFn(Rc<Ui>) -> Result<()> + Clone + 'static,
) {
    button.connect_clicked(glib::clone!(
        #[weak]
        ui,
        move |_| run(&ui, action.clone())
    ));
}

/// Runs an action with the window locked, showing any error in the status line.
fn run(ui: &Rc<Ui>, action: impl AsyncFnOnce(Rc<Ui>) -> Result<()> + 'static) {
    let ui = ui.clone();
    glib::spawn_future_local(async move {
        let content = ui.window.child();
        if let Some(c) = &content {
            c.set_sensitive(false);
        }
        ui.status.set_text("");
        if let Err(e) = action(ui.clone()).await {
            ui.status.set_text(&e.to_string());
        }
        if let Some(c) = &content {
            c.set_sensitive(true);
        }
        ui.refresh();
    });
}

async fn choose(ui: &Ui, title: &str, patterns: Option<&[&str]>) -> Option<gio::File> {
    let dialog = gtk::FileDialog::builder().title(title).build();
    if let Some(patterns) = patterns {
        let filter = gtk::FileFilter::new();
        patterns.iter().for_each(|p| filter.add_pattern(p));
        dialog.set_default_filter(Some(&filter));
    }
    dialog.open_future(Some(&ui.window)).await.ok()
}

fn name(file: &gio::File) -> String {
    file.basename()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

impl Ui {
    async fn load(&self, file: gio::File) -> Result<()> {
        let bytes = file.load_bytes_future().await?.0;
        let pdf = poppler::Document::from_bytes(&bytes, None).ok();
        let pages = pdf.as_ref().map_or(1, |d| d.n_pages());
        self.window
            .set_title(Some(&format!("{} - OpenTrueSign", name(&file))));
        self.page.set_range(1.0, pages.into());
        self.page.set_value(pages.into());
        self.pades.set_active(pdf.is_some());
        self.cades.set_active(pdf.is_none());
        let height = pdf
            .as_ref()
            .and_then(|d| d.page(pages - 1))
            .map_or(0.0, |p| p.size().1);
        let mut state = self.state.borrow_mut();
        state.stamp = (36.0, height - STAMP_HEIGHT - 36.0);
        state.pdf = pdf;
        state.file = Some((file, bytes));
        Ok(())
    }

    fn set_key(&self, key: Key, name: &str) {
        self.certs.set_visible(matches!(key, Key::Token { .. }));
        self.key_label.set_text(name);
        self.secret.set_text("");
        self.secret.grab_focus();
        self.state.borrow_mut().key = Some(key);
    }

    fn refresh(&self) {
        let state = self.state.borrow();
        self.pades.set_sensitive(state.pdf.is_some());
        self.page.set_sensitive(self.pades.is_active());
        self.sign
            .set_sensitive(state.file.is_some() && state.key.is_some());
        self.preview.queue_draw();
    }

    /// The current page with its scale and top-left corner inside the preview.
    fn shown_page(&self) -> Option<(poppler::Page, f64, f64, f64)> {
        let page = self
            .state
            .borrow()
            .pdf
            .as_ref()?
            .page(self.page.value_as_int() - 1)?;
        let (w, h) = page.size();
        let (area_w, area_h) = (self.preview.width() as f64, self.preview.height() as f64);
        let scale = ((area_w - 24.0) / w).min((area_h - 24.0) / h).max(0.01);
        Some((
            page,
            scale,
            (area_w - w * scale) / 2.0,
            (area_h - h * scale) / 2.0,
        ))
    }

    fn draw(&self, cr: &gtk::cairo::Context) -> std::result::Result<(), gtk::cairo::Error> {
        let Some((page, scale, left, top)) = self.shown_page() else {
            return Ok(());
        };
        let (w, h) = page.size();
        cr.translate(left, top);
        cr.scale(scale, scale);
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(0.0, 0.0, w, h);
        cr.fill()?;
        cr.save()?;
        page.render(cr);
        cr.restore()?;
        if self.pades.is_active() {
            let (x, y) = self.state.borrow().stamp;
            // Same clamping as pades::stamp_rect.
            let x = x.min(w - STAMP_WIDTH).max(0.0);
            let y = y.min(h - STAMP_HEIGHT).max(0.0);
            cr.rectangle(x, y, STAMP_WIDTH, STAMP_HEIGHT);
            cr.set_source_rgba(0.1, 0.4, 0.9, 0.15);
            cr.fill_preserve()?;
            cr.set_source_rgb(0.1, 0.4, 0.9);
            cr.set_line_width(1.0);
            cr.stroke()?;
            cr.set_font_size(10.0);
            cr.move_to(x + 6.0, y + 15.0);
            cr.show_text("Signed digitally by")?;
        }
        Ok(())
    }

    async fn sign(self: Rc<Self>) -> Result<()> {
        let pades = self.pades.is_active();
        let secret = self.secret.text();
        let (source, data, at, unlock) = {
            let state = self.state.borrow();
            let (file, data) = state.file.clone().ok_or("Open a document first")?;
            let at = Placement {
                page: self.page.value_as_int() as u32,
                x: state.stamp.0,
                y: state.stamp.1,
            };
            let unlock: Box<dyn FnOnce() -> Result<Signer> + Send> = match &state.key {
                Some(Key::Pkcs12(der)) => {
                    let der = der.clone();
                    Box::new(move || Signer::from_pkcs12(&der, &secret))
                }
                Some(Key::Token { certs, ca }) => {
                    if secret.is_empty() {
                        return Err("Enter the card's PIN".into());
                    }
                    let cert = certs
                        .get(self.certs.selected() as usize)
                        .ok_or("Choose a certificate")?
                        .clone();
                    let ca = ca.clone();
                    Box::new(move || token::unlock(cert, ca, &secret))
                }
                None => return Err("Choose what to sign with first".into()),
            };
            (file, data, at, unlock)
        };

        let original = name(&source);
        let suggested = if pades {
            let stem = original.strip_suffix(".pdf").unwrap_or(&original);
            format!("{stem}-signed.pdf")
        } else {
            format!("{original}.p7m")
        };
        let dialog = gtk::FileDialog::builder()
            .title("Save the signed document")
            .initial_name(suggested)
            .build();
        dialog.set_initial_folder(source.parent().as_ref());
        let Ok(target) = dialog.save_future(Some(&self.window)).await else {
            return Ok(());
        };

        // Never keep the PIN: retrying a wrong one by accident can block the card.
        self.secret.set_text("");
        self.status.set_text("Signing…");
        let signed = gio::spawn_blocking(move || {
            let signer = unlock()?;
            if pades {
                pades::sign(&data, &signer, at, &glib::DateTime::now_local()?)
            } else {
                signer.sign_enveloped(&data)
            }
        })
        .await
        .map_err(|_| "Signing failed unexpectedly")??;
        target
            .replace_contents_future(signed, None, false, gio::FileCreateFlags::NONE)
            .await
            .map_err(|(_, e)| e)?;
        self.status.set_text(&format!("Saved {}", name(&target)));
        Ok(())
    }
}
