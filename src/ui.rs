use crate::{
    bit4id,
    pades::{self, Placement, STAMP_HEIGHT, STAMP_WIDTH},
    reader,
    settings::{self, Question},
    shortcut,
    signer::{Result, Signer, check_certificate, common_name, sign_each},
    token,
    translate::{tr, tr_with},
};
use gtk4::{self as gtk, gdk, gdk_pixbuf::Pixbuf, gio, glib, prelude::*};
use libadwaita::{self as adw, prelude::*};
use openssl::{asn1::Asn1Time, x509::X509};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

/// Sizes on screen, in pixels, of the square that resizes the stamp and of the area that grabs it.
const CORNER_HANDLE: f64 = 9.0;
const CORNER_REACH: f64 = 12.0;

/// Who can sign: a certificate on a card, or an already unlocked certificate file.
#[derive(Clone)]
enum Identity {
    Card(token::Identity),
    File(Signer),
}

impl Identity {
    fn cert(&self) -> &X509 {
        match self {
            Identity::Card(card) => &card.cert,
            Identity::File(signer) => &signer.cert,
        }
    }

    fn name(&self) -> String {
        common_name(self.cert().subject_name())
    }

    fn is_card(&self) -> bool {
        matches!(self, Identity::Card(_))
    }
}

struct Document {
    file: gio::File,
    /// Read when the file was opened, so what is previewed is what gets signed.
    data: glib::Bytes,
    pdf: Option<poppler::Document>,
    /// Where to sign, one signature each. Never empty, and as many in every document.
    stamps: Vec<Placement>,
}

struct State {
    documents: Vec<Document>,
    /// The stamp that the page and size rows are about. Its page is the one shown.
    current: usize,
    /// Goes in every stamp.
    image: Option<Pixbuf>,
    identities: Vec<Identity>,
    /// A card is inserted but does not answer.
    silent_card: bool,
    selected: Option<Identity>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            documents: vec![],
            current: 0,
            image: Pixbuf::from_file(settings::stamp_image()).ok(),
            identities: vec![],
            silent_card: false,
            selected: None,
        }
    }
}

impl State {
    /// The current stamp in each document.
    fn current_stamps(&mut self) -> impl Iterator<Item = &mut Placement> {
        let current = self.current;
        self.documents
            .iter_mut()
            .map(move |d| &mut d.stamps[current])
    }
}

/// What dragging on the page does.
#[derive(Clone, Copy)]
enum Drag {
    /// The stamp follows, held at this distance from its corner.
    Move(f64, f64),
    Resize,
}

struct Ui {
    window: adw::ApplicationWindow,
    title: adw::WindowTitle,
    toasts: adw::ToastOverlay,
    /// Shows "empty", "pdf" or "file".
    document: gtk::Stack,
    file_page: adw::StatusPage,
    preview: gtk::DrawingArea,
    side: gtk::Box,
    /// Chooses which of several documents is shown.
    shown: adw::ComboRow,
    format: adw::ComboRow,
    page: adw::SpinRow,
    /// In percent.
    size: adw::SpinRow,
    image: adw::ActionRow,
    remove_image: gtk::Button,
    drag: Cell<Option<Drag>>,
    /// The stamps, when there are several.
    stamps: gtk::ListBox,
    add_stamp: gtk::Button,
    identities: gtk::ListBox,
    pin: adw::PasswordEntryRow,
    pin_list: gtk::ListBox,
    sign: gtk::Button,
    sign_label: gtk::Label,
    /// An action is running.
    busy: Cell<bool>,
    state: RefCell<State>,
}

pub fn open(app: &adw::Application, files: Vec<gio::File>) {
    let sign_label = gtk::Label::builder()
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(28)
        .build();
    let pin = adw::PasswordEntryRow::builder()
        .title(tr("Card PIN"))
        .build();
    let ui = Rc::new(Ui {
        window: adw::ApplicationWindow::builder()
            .application(app)
            .title("OpenTrueSign")
            .default_width(1040)
            .default_height(840)
            .build(),
        title: adw::WindowTitle::new("OpenTrueSign", ""),
        toasts: adw::ToastOverlay::new(),
        document: gtk::Stack::builder().hexpand(true).vexpand(true).build(),
        file_page: adw::StatusPage::builder()
            .icon_name("text-x-generic-symbolic")
            .description(tr(
                "The signed copy is saved as a .p7m file, with the original inside.",
            ))
            .build(),
        preview: gtk::DrawingArea::new(),
        side: gtk::Box::new(gtk::Orientation::Vertical, 24),
        shown: adw::ComboRow::builder().title(tr("Document")).build(),
        format: adw::ComboRow::builder()
            .title(tr("Save as"))
            .model(&gtk::StringList::new(&["PDF", tr("P7M file")]))
            .build(),
        page: adw::SpinRow::with_range(1.0, 1.0, 1.0),
        size: adw::SpinRow::with_range(50.0, 300.0, 10.0),
        image: adw::ActionRow::builder()
            .title(tr("Image"))
            .subtitle(tr("Such as a logo or a handwritten signature"))
            .build(),
        remove_image: gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(tr("Remove the image"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build(),
        drag: Cell::default(),
        stamps: boxed_list(),
        add_stamp: gtk::Button::builder()
            .label(tr("Add another signature"))
            .css_classes(["flat"])
            .build(),
        identities: boxed_list(),
        pin_list: boxed_list(),
        pin,
        sign: gtk::Button::builder()
            .child(&sign_label)
            .css_classes(["suggested-action", "pill"])
            .build(),
        sign_label,
        busy: Cell::new(false),
        state: RefCell::default(),
    });
    ui.preview
        .update_property(&[gtk::accessible::Property::Label(tr("Page preview"))]);
    ui.preview.set_cursor_from_name(Some("pointer"));
    ui.page.set_title(tr("Page"));
    ui.size.set_title(tr("Size (%)"));
    ui.size.set_value(100.0);
    ui.pin_list.append(&ui.pin);

    let open = gtk::Button::with_label(tr("Open…"));
    let open_first = gtk::Button::builder()
        .label(tr("Choose documents…"))
        .halign(gtk::Align::Center)
        .css_classes(["suggested-action", "pill"])
        .build();
    let start = adw::StatusPage::builder()
        .title(tr("Sign documents"))
        .description(tr(
            "Drop one or more files here, or choose them from your computer.",
        ))
        .child(&open_first)
        .build();
    start.set_paintable(logo().as_ref());
    ui.document.add_named(&start, Some("empty"));
    ui.document.add_named(&ui.preview, Some("pdf"));
    ui.document.add_named(&ui.file_page, Some("file"));

    let pkcs12 = gtk::Button::builder()
        .label(tr("Use a certificate file…"))
        .css_classes(["flat"])
        .build();
    let who = adw::PreferencesGroup::builder()
        .title(tr("Signing as"))
        .build();
    who.add(&ui.identities);
    let look = adw::PreferencesGroup::builder()
        .title(tr("Signature"))
        .build();
    look.add(&ui.shown);
    look.add(&ui.format);
    look.add(&ui.page);
    look.add(&ui.size);
    look.add(&ui.image);
    // The hint is about the visible signature, which only a signed PDF has.
    ui.page
        .bind_property("sensitive", &look, "description")
        .transform_to(|_, on: bool| {
            Some(if on {
                tr("Drag the signature to move it, or its corner to resize it. With several documents it changes in all of them.")
            } else {
                ""
            })
        })
        .sync_create()
        .build();
    let choose_image = gtk::Button::builder()
        .label(tr("Choose…"))
        .valign(gtk::Align::Center)
        .build();
    ui.image.add_suffix(&ui.remove_image);
    ui.image.add_suffix(&choose_image);
    ui.side.append(&who);
    ui.side.append(&ui.pin_list);
    ui.side.append(&pkcs12);
    ui.side.append(&look);
    ui.side.append(&ui.stamps);
    ui.side.append(&ui.add_stamp);
    for set_margin in [
        gtk::Box::set_margin_top,
        gtk::Box::set_margin_bottom,
        gtk::Box::set_margin_start,
        gtk::Box::set_margin_end,
    ] {
        set_margin(&ui.side, 18);
    }
    // Long names wrap instead of widening the panel.
    let side = adw::Clamp::builder()
        .maximum_size(360)
        .child(&ui.side)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&side)
        .build();
    for set_margin in [
        gtk::Button::set_margin_top,
        gtk::Button::set_margin_bottom,
        gtk::Button::set_margin_start,
        gtk::Button::set_margin_end,
    ] {
        set_margin(&ui.sign, 18);
    }
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    panel.set_size_request(360, -1);
    panel.set_hexpand(false); // its rows would claim half the window
    panel.append(&scroll);
    panel.append(&ui.sign);

    let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    content.append(&ui.document);
    content.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    content.append(&panel);
    ui.toasts.set_child(Some(&content));
    let header = adw::HeaderBar::builder().title_widget(&ui.title).build();
    header.pack_start(&open);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&ui.toasts));
    ui.window.set_content(Some(&view));

    for button in [&open, &open_first] {
        on_click(button, &ui, async |ui| {
            let dialog = gtk::FileDialog::builder()
                .title(tr("Open documents"))
                .build();
            let Ok(files) = dialog.open_multiple_future(Some(&ui.window)).await else {
                return Ok(());
            };
            ui.load(files.iter().flatten().collect()).await
        });
    }
    on_click(&pkcs12, &ui, Ui::add_file_identity);
    on_click(&choose_image, &ui, Ui::choose_image);
    on_click(&ui.remove_image, &ui, Ui::remove_image);
    on_click(&ui.sign, &ui, Ui::sign);
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    drop.connect_drop(glib::clone!(
        #[weak]
        ui,
        #[upgrade_or]
        false,
        move |_, value, _, _| {
            let Ok(files) = value.get::<gdk::FileList>() else {
                return false;
            };
            if ui.busy.get() {
                return false;
            }
            run(&ui, async move |ui| ui.load(files.files()).await);
            true
        }
    ));
    view.add_controller(drop);

    ui.pin.connect_changed(glib::clone!(
        #[weak]
        ui,
        move |_| ui.refresh()
    ));
    ui.pin.connect_entry_activated(glib::clone!(
        #[weak]
        ui,
        move |_| {
            if ui.sign.is_sensitive() {
                ui.sign.emit_clicked();
            }
        }
    ));
    ui.page.connect_value_notify(glib::clone!(
        #[weak]
        ui,
        move |page| {
            let page = page.value() as u32;
            let current = {
                let mut state = ui.state.borrow_mut();
                let current = state.current;
                if let Some(document) = state.documents.get_mut(ui.shown_index()) {
                    document.stamps[current].page = page;
                }
                current
            };
            if let Some(row) = ui
                .stamps
                .row_at_index(current as i32)
                .and_downcast::<adw::ActionRow>()
            {
                row.set_subtitle(&tr_with("Page {}", page));
            }
            ui.preview.queue_draw();
        }
    ));
    ui.add_stamp.connect_clicked(glib::clone!(
        #[weak]
        ui,
        move |_| ui.add_stamp()
    ));
    ui.size.connect_value_notify(glib::clone!(
        #[weak]
        ui,
        move |size| {
            for stamp in ui.state.borrow_mut().current_stamps() {
                stamp.size = size.value() / 100.0;
            }
            ui.preview.queue_draw();
        }
    ));
    ui.shown.connect_selected_notify(glib::clone!(
        #[weak]
        ui,
        move |_| ui.show_document()
    ));
    ui.format.connect_selected_notify(glib::clone!(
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
    let drag = gtk::GestureDrag::new();
    drag.connect_drag_begin(glib::clone!(
        #[weak]
        ui,
        move |_, x, y| ui.grab_stamp(x, y)
    ));
    drag.connect_drag_update(glib::clone!(
        #[weak]
        ui,
        move |drag, dx, dy| {
            if let Some((x, y)) = drag.start_point() {
                ui.drag_stamp(x + dx, y + dy);
            }
        }
    ));
    ui.preview.add_controller(drag);

    ui.show_identities();
    ui.refresh();
    ui.window.present();
    if !files.is_empty() {
        run(&ui, async move |ui| ui.load(files).await);
    }
    watch_for_card(&ui);
    if app.windows().len() == 1 {
        glib::spawn_future_local(first_questions(ui.clone()));
    }
    // The signal handlers hold weak references, the window keeps the state alive.
    let keep = RefCell::new(Some(ui.clone()));
    ui.window.connect_destroy(move |_| {
        keep.take();
    });
}

/// Looks for a card until there is one, so that inserting it is all the user has to do.
fn watch_for_card(ui: &Rc<Ui>) {
    let ui = Rc::downgrade(ui);
    glib::spawn_future_local(async move {
        while let Some(ui) = ui.upgrade() {
            let has_card = ui.state.borrow().identities.iter().any(Identity::is_card);
            if !has_card && !ui.busy.get() {
                ui.find_cards().await;
            }
            drop(ui);
            glib::timeout_future(Duration::from_secs(3)).await;
        }
    });
}

/// Offers what makes the app easier to use, until each has been answered once.
async fn first_questions(ui: Rc<Ui>) {
    if let Err(e) = offer_shortcut(&ui).await {
        ui.show_error(&e.to_string());
    }
    if let Err(e) = offer_bit4id(&ui).await {
        ui.show_error(&e.to_string());
    }
}

/// Asks a question once. Closing it without an answer asks again next time.
async fn ask(ui: &Ui, question: Question, title: &str, text: &str, yes: &str) -> Result<bool> {
    let dialog = adw::AlertDialog::new(Some(title), Some(text));
    dialog.add_responses(&[("no", tr("No thanks")), ("yes", yes)]);
    dialog.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("yes"));
    let answer = dialog.choose_future(Some(&ui.window)).await;
    if answer == "no" {
        settings::remember(question, false)?;
    }
    Ok(answer == "yes")
}

async fn offer_shortcut(ui: &Ui) -> Result<()> {
    let Some(appimage) = shortcut::appimage() else {
        return Ok(());
    };
    match settings::answer(Question::Shortcut) {
        // The AppImage may have moved, or be a newer one with another name.
        Some(true) if shortcut::is_installed() => shortcut::install(&appimage),
        Some(_) => Ok(()),
        None => {
            let yes = ask(
                ui,
                Question::Shortcut,
                tr("Add to your applications?"),
                tr("OpenTrueSign will appear in the applications menu, and as a choice for opening PDFs."),
                tr("Add"),
            )
            .await?;
            if yes {
                shortcut::install(&appimage)?;
                settings::remember(Question::Shortcut, true)?;
            }
            Ok(())
        }
    }
}

async fn offer_bit4id(ui: &Rc<Ui>) -> Result<()> {
    if !bit4id::AVAILABLE
        || token::has_bit4id_driver()
        || settings::answer(Question::Bit4id).is_some()
    {
        return Ok(());
    }
    let yes = ask(
        ui,
        Question::Bit4id,
        tr("Do you have a Bit4id card or token?"),
        &format!(
            "{}\n\n{}",
            tr("Most Italian signature cards need Bit4id's own driver to make legal signatures. OpenTrueSign can download it from Bit4id (2 MB) and keep it in your personal folder."),
            tr("The driver belongs to Bit4id and is not free software."),
        ),
        tr("Download"),
    )
    .await?;
    if !yes {
        return Ok(());
    }
    ui.toasts
        .add_toast(adw::Toast::new(tr("Downloading the Bit4id driver…")));
    gio::spawn_blocking(bit4id::download)
        .await
        .map_err(|_| tr("The download failed unexpectedly"))??;
    ui.toasts
        .add_toast(adw::Toast::new(tr("The Bit4id driver is ready")));
    ui.show_identities(); // it may say that a driver is missing
    Ok(())
}

/// The logo, or nothing where GTK cannot read SVG images.
fn logo() -> Option<gdk::Texture> {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(shortcut::ICON));
    // Twice the size it is shown at, for sharp screens.
    let logo = Pixbuf::from_stream_at_scale(&stream, 256, 256, true, gio::Cancellable::NONE);
    Some(gdk::Texture::for_pixbuf(&logo.ok()?))
}

fn boxed_list() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build()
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

/// Runs an action with the window locked, showing any error in a dialog.
fn run(ui: &Rc<Ui>, action: impl AsyncFnOnce(Rc<Ui>) -> Result<()> + 'static) {
    let ui = ui.clone();
    glib::spawn_future_local(async move {
        let content = ui.window.content();
        ui.busy.set(true);
        if let Some(c) = &content {
            c.set_sensitive(false);
        }
        let result = action(ui.clone()).await;
        if let Some(c) = &content {
            c.set_sensitive(true);
        }
        ui.busy.set(false);
        ui.refresh();
        if let Err(e) = result {
            ui.show_error(&e.to_string());
        }
    });
}

async fn choose(ui: &Ui, title: &str, patterns: &[&str]) -> Option<gio::File> {
    let filter = gtk::FileFilter::new();
    patterns.iter().for_each(|p| filter.add_pattern(p));
    let dialog = gtk::FileDialog::builder()
        .title(title)
        .default_filter(&filter)
        .build();
    dialog.open_future(Some(&ui.window)).await.ok()
}

fn name(file: &gio::File) -> String {
    file.basename()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn signed_name(original: &str, pades: bool) -> String {
    if pades {
        let stem = original.strip_suffix(".pdf").unwrap_or(original);
        tr_with("{}-signed.pdf", stem)
    } else {
        format!("{original}.p7m")
    }
}

/// A name for the signed copy that is not taken yet, numbering it if needed.
pub fn free_name(original: &str, pades: bool, taken: impl Fn(&str) -> bool) -> String {
    let (stem, extension) = match original.rfind('.') {
        Some(dot) => original.split_at(dot),
        None => (original, ""),
    };
    let mut name = signed_name(original, pades);
    let mut number = 2;
    while taken(&name) {
        name = signed_name(&format!("{stem} ({number}){extension}"), pades);
        number += 1;
    }
    name
}

/// "Issued by … · valid until …", or why the certificate cannot be used.
fn describe(cert: &X509) -> Result<String> {
    check_certificate(cert)?;
    let left = Asn1Time::from_unix(0)?.diff(cert.not_after())?;
    let until =
        glib::DateTime::from_unix_local(i64::from(left.days) * 86400 + i64::from(left.secs))?;
    let mut text = [
        tr_with("Issued by {}", common_name(cert.issuer_name())),
        tr_with("Valid until {}", until.format(tr("%-d %B %Y"))?),
    ]
    .join("\n");
    if !token::is_for_signatures(cert) {
        text += "\n";
        text += tr("Not made for legal signatures, only for things like logging in");
    }
    Ok(text)
}

/// The image as a PDF wants it: colours and transparency apart.
fn pdf_image(pixbuf: &Pixbuf) -> pades::Image {
    let (width, height) = (pixbuf.width() as usize, pixbuf.height() as usize);
    let channels = pixbuf.n_channels() as usize;
    let bytes = pixbuf.read_pixel_bytes();
    let rows = bytes.chunks(pixbuf.rowstride() as usize).take(height);
    let pixels = rows.flat_map(|row| row[..width * channels].chunks(channels));
    let (rgb, alpha): (Vec<_>, Vec<_>) = pixels
        .map(|p| ([p[0], p[1], p[2]], p.get(3).copied().unwrap_or(255)))
        .unzip();
    pades::Image {
        width: width as u32,
        height: height as u32,
        rgb: rgb.concat(),
        alpha,
    }
}

impl Ui {
    fn show_error(&self, message: &str) {
        let dialog = adw::AlertDialog::new(Some(tr("That did not work")), Some(message));
        dialog.add_response("close", tr("Close"));
        dialog.present(Some(&self.window));
    }

    /// Replaces the open documents, all of them or none.
    async fn load(self: Rc<Self>, files: Vec<gio::File>) -> Result<()> {
        let size = self.size.value() / 100.0;
        let mut documents = Vec::new();
        for file in files {
            let data = file
                .load_bytes_future()
                .await
                .map_err(|e| format!("{}: {e}", name(&file)))?
                .0;
            let pdf = poppler::Document::from_bytes(&data, None).ok();
            let pages = pdf.as_ref().map_or(1, |d| d.n_pages());
            let height = pdf
                .as_ref()
                .and_then(|d| d.page(pages - 1))
                .map_or(0.0, |p| p.size().1);
            documents.push(Document {
                file,
                data,
                pdf,
                stamps: vec![Placement {
                    page: pages as u32,
                    x: 36.0,
                    y: height - STAMP_HEIGHT * size - 36.0,
                    size,
                }],
            });
        }
        if documents.is_empty() {
            return Ok(());
        }
        let names: Vec<_> = documents.iter().map(|d| name(&d.file)).collect();
        let title = match &names[..] {
            [name] => name.clone(),
            _ => tr_with("{} documents", names.len()),
        };
        self.window
            .set_title(Some(&format!("{title} - OpenTrueSign")));
        self.title.set_subtitle(&title);
        let any_pdf = documents.iter().any(|d| d.pdf.is_some());
        self.format.set_selected(if any_pdf { 0 } else { 1 });
        self.shown.set_visible(names.len() > 1);
        {
            let mut state = self.state.borrow_mut();
            state.documents = documents;
            state.current = 0;
        }
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        self.shown.set_model(Some(&gtk::StringList::new(&names)));
        self.show_document();
        Ok(())
    }

    fn shown_index(&self) -> usize {
        self.shown.selected() as usize
    }

    fn show_document(self: &Rc<Self>) {
        let (name, at, pages) = {
            let state = self.state.borrow();
            let Some(document) = state.documents.get(self.shown_index()) else {
                return;
            };
            let pages = document.pdf.as_ref().map(|d| d.n_pages());
            (name(&document.file), document.stamps[state.current], pages)
        };
        self.file_page.set_title(&glib::markup_escape_text(&name));
        self.document
            .set_visible_child_name(if pages.is_some() { "pdf" } else { "file" });
        // Changing the range may move the page, so the document's own comes after.
        self.page.set_range(1.0, pages.unwrap_or(1).into());
        self.page.set_value(at.page.into());
        self.size.set_value(at.size * 100.0);
        self.show_stamps();
        self.refresh();
    }

    /// Replaces the cards in the list with those inserted now.
    async fn find_cards(self: &Rc<Self>) {
        let found = gio::spawn_blocking(|| {
            let cards = token::identities(&token::drivers());
            let silent = cards.is_empty() && reader::has_silent_card();
            (cards, silent)
        });
        let (cards, silent) = found.await.unwrap_or_default();
        let cards = cards.into_iter().map(Identity::Card);
        {
            let mut state = self.state.borrow_mut();
            let had_card = state.identities.iter().any(Identity::is_card);
            if cards.len() == 0 && !had_card && silent == state.silent_card {
                return;
            }
            state.silent_card = silent;
            let files = state.identities.drain(..).filter(|i| !i.is_card());
            let all: Vec<_> = cards.chain(files).collect();
            state.selected = state
                .selected
                .take()
                .and_then(|s| all.iter().find(|i| i.cert() == s.cert()))
                .or_else(|| all.iter().find(|i| check_certificate(i.cert()).is_ok()))
                .cloned();
            state.identities = all;
        }
        self.show_identities();
        self.refresh();
    }

    /// Unlocks a certificate file right away, as its owner is unreadable before that.
    async fn add_file_identity(self: Rc<Self>) -> Result<()> {
        let Some(file) = choose(&self, tr("Choose a certificate file"), &["*.p12", "*.pfx"]).await
        else {
            return Ok(());
        };
        let der = file.load_bytes_future().await?.0;
        let mut message = tr_with("Enter the password of {}.", name(&file));
        let signer = loop {
            // A new field each time, as a reused one does not get the focus.
            let password = adw::PasswordEntryRow::builder()
                .title(tr("Password"))
                .activates_default(true)
                .build();
            let list = boxed_list();
            list.append(&password);
            let dialog = adw::AlertDialog::new(Some(tr("Unlock certificate")), Some(&message));
            dialog.add_responses(&[("cancel", tr("Cancel")), ("unlock", tr("Unlock"))]);
            dialog.set_response_appearance("unlock", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("unlock"));
            dialog.set_close_response("cancel");
            dialog.set_extra_child(Some(&list));
            dialog.set_focus(Some(&password));
            let answer = dialog.choose_future(Some(&self.window)).await;
            if answer != "unlock" {
                return Ok(());
            }
            match Signer::from_pkcs12(&der, &password.text()) {
                Ok(signer) => break signer,
                Err(e) => message = format!("{e}."),
            }
        };
        let identity = Identity::File(signer);
        {
            let mut state = self.state.borrow_mut();
            state.identities.retain(|i| i.cert() != identity.cert());
            if check_certificate(identity.cert()).is_ok() {
                state.selected = Some(identity.clone());
            }
            state.identities.push(identity);
        }
        self.show_identities();
        Ok(())
    }

    fn show_identities(self: &Rc<Self>) {
        while let Some(row) = self.identities.first_child() {
            self.identities.remove(&row);
        }
        let state = self.state.borrow();
        if state.identities.is_empty() {
            let (title, subtitle) = if state.silent_card {
                (
                    tr("The card is not responding"),
                    tr("Check which way round it is, or try another reader."),
                )
            } else if token::drivers().is_empty() {
                (
                    tr("Insert your card or USB token"),
                    tr("Your card maker's software is not installed on this computer yet."),
                )
            } else {
                (
                    tr("Insert your card or USB token"),
                    tr("Your name appears here when it is found."),
                )
            };
            let row = adw::ActionRow::builder()
                .title(title)
                .subtitle(subtitle)
                .build();
            row.add_prefix(&gtk::Spinner::builder().spinning(true).build());
            self.identities.append(&row);
        }
        let mut group: Option<gtk::CheckButton> = None;
        for identity in &state.identities {
            let name = identity.name();
            let details = describe(identity.cert());
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&name)
                .sensitive(details.is_ok())
                .subtitle(details.unwrap_or_else(|e| e.to_string()))
                .build();
            row.add_prefix(&adw::Avatar::new(40, Some(&name), true));
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .active(
                    state
                        .selected
                        .as_ref()
                        .is_some_and(|s| s.cert() == identity.cert()),
                )
                .build();
            check.set_group(group.as_ref());
            // With one identity there is nothing to choose.
            check.set_visible(state.identities.len() > 1);
            row.add_suffix(&check);
            row.set_activatable_widget(Some(&check));
            check.connect_toggled(glib::clone!(
                #[weak(rename_to = ui)]
                self,
                #[strong]
                identity,
                move |check| {
                    if check.is_active() {
                        ui.state.borrow_mut().selected = Some(identity.clone());
                        // Never offer a PIN typed for one card to another.
                        ui.pin.set_text("");
                        ui.refresh();
                    }
                }
            ));
            group.get_or_insert(check);
            self.identities.append(&row);
        }
    }

    /// Keeps a copy of the image, scaled down to what is still sharp in a large stamp on paper.
    async fn choose_image(self: Rc<Self>) -> Result<()> {
        let patterns = ["*.png", "*.jpg", "*.jpeg", "*.PNG", "*.JPG", "*.JPEG"];
        let Some(file) = choose(&self, tr("Choose an image"), &patterns).await else {
            return Ok(());
        };
        let bytes = file.load_bytes_future().await?.0;
        let stream = gio::MemoryInputStream::from_bytes(&bytes);
        let image = Pixbuf::from_stream_at_scale(&stream, 720, 456, true, gio::Cancellable::NONE)
            .map_err(|_| tr("This is not a PNG or JPEG image"))?;
        // Photos can be stored lying on their side.
        let image = image.apply_embedded_orientation().unwrap_or(image);
        let kept = settings::stamp_image();
        settings::make_parent(&kept)?;
        image.savev(&kept, "png", &[])?;
        self.state.borrow_mut().image = Some(image);
        Ok(())
    }

    async fn remove_image(self: Rc<Self>) -> Result<()> {
        self.state.borrow_mut().image = None;
        match std::fs::remove_file(settings::stamp_image()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()), // another window may have removed it
        }
    }

    /// Adds a stamp to every document, in the first free place above the current one, or else
    /// below it.
    fn add_stamp(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            for document in &mut state.documents {
                let mut at = document.stamps[state.current];
                let step = STAMP_HEIGHT * at.size + 12.0;
                let above = (1..50).map(|n| at.y - step * f64::from(n));
                let below = (1..50).map(|n| at.y + step * f64::from(n));
                let mut places = above.take_while(|y| *y >= 0.0).chain(below);
                let free = |y: &f64| {
                    let mut others = document.stamps.iter();
                    !others.any(|other| other.page == at.page && (other.y - y).abs() < step / 2.0)
                };
                at.y = places.find(free).unwrap_or(at.y);
                document.stamps.push(at);
            }
            state.current = state.documents.first().map_or(0, |d| d.stamps.len() - 1);
        }
        self.show_stamps();
        self.preview.queue_draw();
    }

    fn select_stamp(&self, index: usize) {
        let at = {
            let mut state = self.state.borrow_mut();
            state.current = index;
            let Some(document) = state.documents.get(self.shown_index()) else {
                return;
            };
            document.stamps[index]
        };
        self.page.set_value(at.page.into());
        self.size.set_value(at.size * 100.0);
        self.preview.queue_draw();
    }

    fn show_stamps(self: &Rc<Self>) {
        while let Some(row) = self.stamps.first_child() {
            self.stamps.remove(&row);
        }
        let (stamps, current) = {
            let state = self.state.borrow();
            let shown = state.documents.get(self.shown_index());
            let stamps = shown.map_or(vec![], |d| d.stamps.clone());
            (stamps, state.current)
        };
        self.stamps.set_visible(stamps.len() > 1);
        let mut group: Option<gtk::CheckButton> = None;
        for (i, at) in stamps.iter().enumerate() {
            let row = adw::ActionRow::builder()
                .title(tr_with("Signature {}", i + 1))
                .subtitle(tr_with("Page {}", at.page))
                .build();
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .active(i == current)
                .build();
            check.set_group(group.as_ref());
            check.connect_toggled(glib::clone!(
                #[weak(rename_to = ui)]
                self,
                move |check| {
                    if check.is_active() {
                        ui.select_stamp(i);
                    }
                }
            ));
            let remove = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text(tr("Remove this signature"))
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            remove.connect_clicked(glib::clone!(
                #[weak(rename_to = ui)]
                self,
                move |_| {
                    let current = {
                        let mut state = ui.state.borrow_mut();
                        for document in &mut state.documents {
                            document.stamps.remove(i);
                        }
                        let left = state.documents.first().map_or(0, |d| d.stamps.len());
                        if state.current > i || state.current == left {
                            state.current -= 1;
                        }
                        state.current
                    };
                    ui.show_stamps();
                    ui.select_stamp(current);
                }
            ));
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            row.add_suffix(&remove);
            group.get_or_insert(check);
            self.stamps.append(&row);
        }
    }

    fn signs_pdf(&self) -> bool {
        self.format.selected() == 0
    }

    fn refresh(&self) {
        let state = self.state.borrow();
        let shown = state.documents.get(self.shown_index());
        let is_pdf = shown.is_some_and(|d| d.pdf.is_some());
        let any_pdf = state.documents.iter().any(|d| d.pdf.is_some());
        let card = state.selected.as_ref().is_some_and(Identity::is_card);
        self.format.set_sensitive(any_pdf);
        for row in [&self.page, &self.size] {
            row.set_sensitive(is_pdf && self.signs_pdf());
        }
        self.image.set_sensitive(any_pdf && self.signs_pdf());
        self.remove_image.set_visible(state.image.is_some());
        self.stamps.set_sensitive(is_pdf && self.signs_pdf());
        self.add_stamp.set_visible(is_pdf && self.signs_pdf());
        self.pin_list.set_visible(card);
        self.sign_label.set_text(&match &state.selected {
            _ if state.documents.len() > 1 => tr_with("Sign {} documents", state.documents.len()),
            Some(identity) => tr_with("Sign as {}", identity.name()),
            None => tr("Sign").into(),
        });
        self.sign.set_sensitive(
            !state.documents.is_empty()
                && state.selected.is_some()
                && !(card && self.pin.text().is_empty()),
        );
        self.preview.queue_draw();
    }

    /// The current page with its scale and top-left corner inside the preview.
    fn shown_page(&self) -> Option<(poppler::Page, f64, f64, f64)> {
        let page = self
            .state
            .borrow()
            .documents
            .get(self.shown_index())?
            .pdf
            .as_ref()?
            .page(self.page.value() as i32 - 1)?;
        let (w, h) = page.size();
        let (area_w, area_h) = (self.preview.width() as f64, self.preview.height() as f64);
        let scale = ((area_w - 48.0) / w).min((area_h - 48.0) / h).max(0.01);
        Some((
            page,
            scale,
            (area_w - w * scale) / 2.0,
            (area_h - h * scale) / 2.0,
        ))
    }

    /// Starts a drag: on the stamp's corner to resize it, elsewhere to move it there.
    fn grab_stamp(self: &Rc<Self>, x: f64, y: f64) {
        self.drag.set(None);
        let Some((page, scale, left, top)) = self.shown_page() else {
            return;
        };
        if !self.signs_pdf() {
            return;
        }
        let (px, py) = ((x - left) / scale, (y - top) / scale);
        let (w, h) = page.size();
        let reach = CORNER_REACH / scale;
        let grab = |at: &Placement| {
            let at = at.fit(w, h);
            let (stamp_w, stamp_h) = (STAMP_WIDTH * at.size, STAMP_HEIGHT * at.size);
            let (dx, dy) = (px - at.x, py - at.y);
            if (dx - stamp_w).abs() <= reach && (dy - stamp_h).abs() <= reach {
                Some(Drag::Resize)
            } else if (0.0..=stamp_w).contains(&dx) && (0.0..=stamp_h).contains(&dy) {
                Some(Drag::Move(dx, dy))
            } else {
                None
            }
        };
        // The current stamp first, as it is drawn on top.
        let (current, found) = {
            let state = self.state.borrow();
            let stamps = &state.documents[self.shown_index()].stamps;
            let shown = stamps[state.current];
            let found = grab(&shown).map(|drag| (state.current, drag)).or_else(|| {
                let on_page = stamps.iter().enumerate();
                on_page
                    .filter(|(_, at)| at.page == shown.page)
                    .find_map(|(i, at)| Some((i, grab(at)?)))
            });
            (state.current, found)
        };
        let (index, drag) = found.unwrap_or((current, Drag::Move(0.0, 0.0)));
        if index != current {
            self.select_stamp(index);
            self.show_stamps();
        }
        self.drag.set(Some(drag));
        self.drag_stamp(x, y);
    }

    fn drag_stamp(&self, x: f64, y: f64) {
        let (Some(drag), Some((page, scale, left, top))) = (self.drag.get(), self.shown_page())
        else {
            return;
        };
        let (px, py) = ((x - left) / scale, (y - top) / scale);
        let (w, h) = page.size();
        let at = {
            let state = self.state.borrow();
            state.documents[self.shown_index()].stamps[state.current].fit(w, h)
        };
        match drag {
            Drag::Move(dx, dy) => {
                let to = Placement {
                    x: px - dx,
                    y: py - dy,
                    ..at
                }
                .fit(w, h);
                for stamp in self.state.borrow_mut().current_stamps() {
                    (stamp.x, stamp.y) = (to.x, to.y);
                }
                self.preview.queue_draw();
            }
            Drag::Resize => {
                let size = ((px - at.x) / STAMP_WIDTH).max((py - at.y) / STAMP_HEIGHT);
                // The other corner stays where it is.
                let room = ((w - at.x) / STAMP_WIDTH).min((h - at.y) / STAMP_HEIGHT);
                self.size.set_value(size.min(room) * 100.0); // redraws
            }
        }
    }

    fn draw(&self, cr: &gtk::cairo::Context) -> std::result::Result<(), gtk::cairo::Error> {
        let Some((page, scale, left, top)) = self.shown_page() else {
            return Ok(());
        };
        let (w, h) = page.size();
        cr.translate(left, top);
        cr.scale(scale, scale);
        // A soft shadow under the page.
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.05);
        for spread in [1.0, 2.0, 3.0, 4.0] {
            cr.rectangle(-spread, 1.0 - spread, w + 2.0 * spread, h + 2.0 * spread);
            cr.fill()?;
        }
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(0.0, 0.0, w, h);
        cr.fill()?;
        cr.save()?;
        page.render(cr);
        cr.restore()?;
        if self.signs_pdf() {
            let state = self.state.borrow();
            let stamps = &state.documents[self.shown_index()].stamps;
            let shown = stamps[state.current];
            let others = stamps.iter().enumerate();
            for (_, at) in others.filter(|(i, at)| *i != state.current && at.page == shown.page) {
                self.draw_stamp(cr, &state, at.fit(w, h), None)?;
            }
            let handle = CORNER_HANDLE / scale;
            self.draw_stamp(cr, &state, shown.fit(w, h), Some(handle))?;
        }
        Ok(())
    }

    /// Draws a stamp, with a square of size `handle` on its corner if it is the current one.
    fn draw_stamp(
        &self,
        cr: &gtk::cairo::Context,
        state: &State,
        at: Placement,
        handle: Option<f64>,
    ) -> std::result::Result<(), gtk::cairo::Error> {
        cr.save()?;
        cr.translate(at.x, at.y);
        cr.scale(at.size, at.size);
        cr.rectangle(0.0, 0.0, STAMP_WIDTH, STAMP_HEIGHT);
        cr.set_source_rgba(0.1, 0.4, 0.9, 0.12);
        cr.fill_preserve()?;
        if handle.is_some() {
            cr.set_source_rgb(0.1, 0.4, 0.9);
        } else {
            cr.set_source_rgb(0.4, 0.5, 0.6);
        }
        cr.set_line_width(1.0);
        cr.stroke()?;
        if let Some(handle) = handle {
            let side = handle / at.size;
            cr.rectangle(
                STAMP_WIDTH - side / 2.0,
                STAMP_HEIGHT - side / 2.0,
                side,
                side,
            );
            cr.fill()?;
        }
        cr.rectangle(0.0, 0.0, STAMP_WIDTH, STAMP_HEIGHT);
        cr.clip();
        let image = state.image.as_ref().map(|image| {
            let (w, h) = (image.width().into(), image.height().into());
            (image, w, pades::image_size(w, h))
        });
        if let Some((image, full_width, (width, height))) = image {
            cr.save()?;
            cr.translate(6.0, (STAMP_HEIGHT - height) / 2.0);
            cr.scale(width / full_width, width / full_width);
            cr.set_source_pixbuf(image, 0.0, 0.0);
            cr.paint()?;
            cr.restore()?;
        }
        let left = pades::text_left(image.map(|(_, _, (width, _))| width));
        let name = state
            .selected
            .as_ref()
            .map_or(tr("Your name").into(), Identity::name);
        let now = glib::DateTime::now_local().and_then(|now| {
            pades::stamp_lines(&name, &now).map_err(|_| glib::bool_error!("no time"))
        });
        for (line, up) in now.iter().flatten().zip([35.0, 21.0, 8.0]) {
            cr.set_font_size(pades::font_size(line, left));
            cr.move_to(left, STAMP_HEIGHT - up);
            cr.show_text(line)?;
        }
        cr.restore()
    }

    async fn sign(self: Rc<Self>) -> Result<()> {
        let pin = self.pin.text();
        // Name, content and, for a signed PDF, where its stamps go.
        let (jobs, first, image, identity) = {
            let state = self.state.borrow();
            let jobs: Vec<_> = state
                .documents
                .iter()
                .map(|d| {
                    let pades = d.pdf.is_some() && self.signs_pdf();
                    let stamps = pades.then(|| d.stamps.clone());
                    (name(&d.file), d.data.clone(), stamps)
                })
                .collect();
            let first = state.documents.first().ok_or(tr("Open a document first"))?;
            let identity = state.selected.clone().ok_or(tr("Choose who signs first"))?;
            let image = state.image.as_ref().map(pdf_image);
            (jobs, first.file.clone(), image, identity)
        };

        let bulk = jobs.len() > 1;
        let dialog = gtk::FileDialog::new();
        dialog.set_initial_folder(first.parent().as_ref());
        // The file to save to, or the folder for several.
        let target = if bulk {
            dialog.set_title(tr("Choose a folder for the signed documents"));
            dialog.select_folder_future(Some(&self.window)).await
        } else {
            dialog.set_title(tr("Save the signed document"));
            dialog.set_initial_name(Some(&signed_name(&jobs[0].0, jobs[0].2.is_some())));
            dialog.save_future(Some(&self.window)).await
        };
        let Ok(target) = target else {
            return Ok(());
        };

        // Never keep the PIN: retrying a wrong one by accident can block the card.
        self.pin.set_text("");
        self.sign_label.set_text(tr("Signing…"));
        let is_card = identity.is_card();
        let (jobs, signed) = gio::spawn_blocking(move || {
            let sign = |signer: &Signer| {
                Ok(sign_each(&jobs, |(_, data, stamps)| match stamps {
                    Some(stamps) => pades::sign_all(
                        data,
                        signer,
                        stamps,
                        image.as_ref(),
                        &glib::DateTime::now_local()?,
                    ),
                    None => signer.sign_enveloped(data),
                }))
            };
            let signed = match &identity {
                Identity::Card(card) => token::unlock(card, &pin, sign),
                Identity::File(signer) => sign(signer),
            };
            (jobs, signed)
        })
        .await
        .map_err(|_| tr("Signing failed unexpectedly"))?;
        let failed = signed
            .as_ref()
            .map_or(true, |s| s.iter().any(Result::is_err));
        if failed && is_card {
            self.find_cards().await; // it may have been taken out
        }

        let mut problems = Vec::new();
        for ((original, _, stamps), signed) in jobs.iter().zip(signed?) {
            let file = if bulk {
                target.child(free_name(original, stamps.is_some(), |name| {
                    target.child(name).query_exists(gio::Cancellable::NONE)
                }))
            } else {
                target.clone()
            };
            if let Err(e) = save(&file, signed).await {
                if !bulk {
                    return Err(e);
                }
                problems.push(format!("{original}: {e}"));
            }
        }
        let saved = jobs.len() - problems.len();
        if !problems.is_empty() {
            let summary = tr_with("Saved {} of {} documents. These did not work:", saved).replacen(
                "{}",
                &jobs.len().to_string(),
                1,
            );
            return Err(format!("{summary}\n\n{}", problems.join("\n")).into());
        }
        let toast = adw::Toast::new(&if bulk {
            tr_with("Saved {} documents in {}", saved).replacen("{}", &name(&target), 1)
        } else {
            tr_with("Saved {}", name(&target))
        });
        toast.set_use_markup(false);
        self.toasts.add_toast(toast);
        Ok(())
    }
}

async fn save(file: &gio::File, signed: Result<Vec<u8>>) -> Result<()> {
    file.replace_contents_future(signed?, None, false, gio::FileCreateFlags::NONE)
        .await
        .map_err(|(_, e)| e)?;
    Ok(())
}
