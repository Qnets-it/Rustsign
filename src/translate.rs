//! Italian and German texts, chosen by the system's language. English is the text in the code.
use gtk4::glib;
use std::sync::OnceLock;

/// The text in the user's language.
pub fn tr(english: &'static str) -> &'static str {
    if cfg!(test) {
        return english; // whatever the language of who runs the tests
    }
    static COLUMN: OnceLock<Option<usize>> = OnceLock::new();
    let column = COLUMN.get_or_init(|| {
        let languages = glib::language_names();
        column(languages.iter().map(|name| name.as_str()))
    });
    column.map_or(english, |column| lookup(english, column))
}

/// The same with `{}` replaced.
pub fn tr_with(english: &'static str, value: impl std::fmt::Display) -> String {
    tr(english).replacen("{}", &value.to_string(), 1)
}

/// The column of the first language we have, in the user's order of preference.
pub fn column<'a>(languages: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    let known = languages.into_iter().find_map(|name| {
        match name.split(['_', '.', '@']).next().unwrap_or_default() {
            "en" => Some(None),
            "it" => Some(Some(1)),
            "de" => Some(Some(2)),
            _ => None,
        }
    });
    known.flatten()
}

pub fn lookup(english: &'static str, column: usize) -> &'static str {
    let row = TEXTS.iter().find(|row| row[0] == english);
    row.map_or(english, |row| row[column])
}

pub const TEXTS: &[[&str; 3]] = &[
    // The stamp. Western European letters only, see pades::appearance.
    [
        "Signed digitally by",
        "Firmato digitalmente da",
        "Digital signiert von",
    ],
    ["Your name", "Il tuo nome", "Ihr Name"],
    // The window
    ["Open…", "Apri…", "Öffnen…"],
    ["Open documents", "Apri documenti", "Dokumente öffnen"],
    [
        "Choose documents…",
        "Scegli documenti…",
        "Dokumente auswählen…",
    ],
    ["Sign documents", "Firma documenti", "Dokumente signieren"],
    [
        "Drop one or more files here, or choose them from your computer.",
        "Trascina qui uno o più file, o sceglili dal computer.",
        "Ziehen Sie eine oder mehrere Dateien hierher oder wählen Sie sie von Ihrem Computer.",
    ],
    ["Document", "Documento", "Dokument"],
    ["{} documents", "{} documenti", "{} Dokumente"],
    [
        "The signed copy is saved as a .p7m file, with the original inside.",
        "La copia firmata viene salvata come file .p7m, con l'originale all'interno.",
        "Die signierte Kopie wird als .p7m-Datei gespeichert, die das Original enthält.",
    ],
    ["Page preview", "Anteprima della pagina", "Seitenvorschau"],
    ["Save as", "Salva come", "Speichern als"],
    ["P7M file", "File P7M", "P7M-Datei"],
    ["Signature", "Firma", "Signatur"],
    [
        "Drag the signature to move it, or its corner to resize it. With several documents it changes in all of them.",
        "Trascina la firma per spostarla, o il suo angolo per ridimensionarla. Con più documenti cambia in tutti.",
        "Ziehen Sie die Signatur, um sie zu verschieben, oder ihre Ecke, um die Größe zu ändern. Bei mehreren Dokumenten ändert sie sich in allen.",
    ],
    ["Page", "Pagina", "Seite"],
    ["Size (%)", "Dimensione (%)", "Größe (%)"],
    ["Image", "Immagine", "Bild"],
    [
        "Such as a logo or a handwritten signature",
        "Ad esempio un logo o una firma autografa",
        "Zum Beispiel ein Logo oder eine handschriftliche Unterschrift",
    ],
    ["Choose…", "Scegli…", "Auswählen…"],
    ["Choose an image", "Scegli un'immagine", "Bild auswählen"],
    ["Remove the image", "Rimuovi l'immagine", "Bild entfernen"],
    [
        "This is not a PNG or JPEG image",
        "Questa non è un'immagine PNG o JPEG",
        "Das ist kein PNG- oder JPEG-Bild",
    ],
    [
        "Add another signature",
        "Aggiungi un'altra firma",
        "Weitere Signatur hinzufügen",
    ],
    ["Signature {}", "Firma {}", "Signatur {}"],
    ["Page {}", "Pagina {}", "Seite {}"],
    [
        "Remove this signature",
        "Rimuovi questa firma",
        "Diese Signatur entfernen",
    ],
    // Who signs
    ["Signing as", "Firma come", "Signieren als"],
    ["Card PIN", "PIN della carta", "Karten-PIN"],
    ["Sign", "Firma", "Signieren"],
    ["Sign as {}", "Firma come {}", "Als {} signieren"],
    [
        "Sign {} documents",
        "Firma {} documenti",
        "{} Dokumente signieren",
    ],
    ["Signing…", "Firma in corso…", "Wird signiert…"],
    [
        "Insert your card or USB token",
        "Inserisci la carta o il token USB",
        "Karte oder USB-Token einstecken",
    ],
    [
        "Your card maker's software is not installed on this computer yet.",
        "Il software del produttore della carta non è ancora installato su questo computer.",
        "Die Software des Kartenherstellers ist auf diesem Computer noch nicht installiert.",
    ],
    [
        "Your name appears here when it is found.",
        "Il tuo nome appare qui quando viene trovata.",
        "Ihr Name erscheint hier, sobald sie erkannt wird.",
    ],
    [
        "The card is not responding",
        "La carta non risponde",
        "Die Karte antwortet nicht",
    ],
    [
        "Check which way round it is, or try another reader.",
        "Controlla il verso in cui è inserita o prova un altro lettore.",
        "Prüfen Sie, ob sie richtig herum steckt, oder versuchen Sie ein anderes Lesegerät.",
    ],
    ["Issued by {}", "Rilasciato da {}", "Ausgestellt von {}"],
    ["Valid until {}", "Valido fino al {}", "Gültig bis {}"],
    ["%-d %B %Y", "%-d %B %Y", "%-d. %B %Y"],
    [
        "Not made for legal signatures, only for things like logging in",
        "Non adatto alle firme con valore legale, solo ad esempio per l'accesso ai servizi",
        "Nicht für rechtsgültige Signaturen, nur zum Beispiel zum Anmelden",
    ],
    [
        "Use a certificate file…",
        "Usa un file di certificato…",
        "Zertifikatsdatei verwenden…",
    ],
    [
        "Choose a certificate file",
        "Scegli un file di certificato",
        "Zertifikatsdatei auswählen",
    ],
    [
        "Unlock certificate",
        "Sblocca il certificato",
        "Zertifikat entsperren",
    ],
    [
        "Enter the password of {}.",
        "Inserisci la password di {}.",
        "Geben Sie das Passwort von {} ein.",
    ],
    ["Password", "Password", "Passwort"],
    ["Cancel", "Annulla", "Abbrechen"],
    ["Unlock", "Sblocca", "Entsperren"],
    // Saving
    [
        "Save the signed document",
        "Salva il documento firmato",
        "Signiertes Dokument speichern",
    ],
    ["{}-signed.pdf", "{}-firmato.pdf", "{}-signiert.pdf"],
    ["Saved {}", "{} salvato", "{} gespeichert"],
    [
        "Choose a folder for the signed documents",
        "Scegli una cartella per i documenti firmati",
        "Ordner für die signierten Dokumente auswählen",
    ],
    [
        "Saved {} documents in {}",
        "{} documenti salvati in {}",
        "{} Dokumente gespeichert in {}",
    ],
    [
        "Saved {} of {} documents. These did not work:",
        "Salvati {} documenti su {}. Questi non hanno funzionato:",
        "{} von {} Dokumenten gespeichert. Diese haben nicht geklappt:",
    ],
    [
        "Not tried, as the key failed on an earlier document",
        "Non tentato, perché la chiave ha dato errore su un documento precedente",
        "Nicht versucht, da der Schlüssel bei einem früheren Dokument versagt hat",
    ],
    // Questions at the first start
    ["No thanks", "No, grazie", "Nein, danke"],
    [
        "Add to your applications?",
        "Aggiungere alle applicazioni?",
        "Zu den Anwendungen hinzufügen?",
    ],
    [
        "OpenTrueSign will appear in the applications menu, and as a choice for opening PDFs.",
        "OpenTrueSign apparirà nel menu delle applicazioni e tra le scelte per aprire i PDF.",
        "OpenTrueSign erscheint dann im Anwendungsmenü und als Auswahl zum Öffnen von PDFs.",
    ],
    ["Add", "Aggiungi", "Hinzufügen"],
    [
        "Do you have a Bit4id card or token?",
        "Hai una carta o un token Bit4id?",
        "Haben Sie eine Karte oder einen Token von Bit4id?",
    ],
    [
        "Most Italian signature cards need Bit4id's own driver to make legal signatures. OpenTrueSign can download it from Bit4id (2 MB) and keep it in your personal folder.",
        "Quasi tutte le carte di firma italiane richiedono il driver di Bit4id per apporre firme con valore legale. OpenTrueSign può scaricarlo da Bit4id (2 MB) e conservarlo nella tua cartella personale.",
        "Die meisten italienischen Signaturkarten brauchen den Treiber von Bit4id für rechtsgültige Signaturen. OpenTrueSign kann ihn von Bit4id herunterladen (2 MB) und in Ihrem persönlichen Ordner ablegen.",
    ],
    [
        "The driver belongs to Bit4id and is not free software.",
        "Il driver appartiene a Bit4id e non è software libero.",
        "Der Treiber gehört Bit4id und ist keine freie Software.",
    ],
    ["Download", "Scarica", "Herunterladen"],
    [
        "Downloading the Bit4id driver…",
        "Scaricamento del driver Bit4id…",
        "Der Bit4id-Treiber wird heruntergeladen…",
    ],
    [
        "The Bit4id driver is ready",
        "Il driver Bit4id è pronto",
        "Der Bit4id-Treiber ist bereit",
    ],
    [
        "The download failed unexpectedly",
        "Lo scaricamento è fallito in modo imprevisto",
        "Das Herunterladen ist unerwartet fehlgeschlagen",
    ],
    [
        "Bit4id's download was interrupted, or has changed. Try again, or install the driver from Bit4id's website",
        "Lo scaricamento da Bit4id si è interrotto, o il file è cambiato. Riprova, o installa il driver dal sito di Bit4id",
        "Das Herunterladen von Bit4id wurde unterbrochen, oder die Datei hat sich geändert. Versuchen Sie es erneut oder installieren Sie den Treiber von der Bit4id-Website",
    ],
    [
        "The app's folder has an unusual name",
        "La cartella dell'app ha un nome insolito",
        "Der Ordner der App hat einen ungewöhnlichen Namen",
    ],
    // Errors
    [
        "That did not work",
        "Qualcosa è andato storto",
        "Das hat nicht geklappt",
    ],
    ["Close", "Chiudi", "Schließen"],
    [
        "Open a document first",
        "Prima apri un documento",
        "Öffnen Sie zuerst ein Dokument",
    ],
    [
        "Choose who signs first",
        "Prima scegli chi firma",
        "Wählen Sie zuerst, wer signiert",
    ],
    [
        "Signing failed unexpectedly",
        "La firma è fallita in modo imprevisto",
        "Das Signieren ist unerwartet fehlgeschlagen",
    ],
    [
        "Password-protected PDFs cannot be signed",
        "I PDF protetti da password non si possono firmare",
        "Passwortgeschützte PDFs können nicht signiert werden",
    ],
    [
        "This PDF is damaged. Repair it before signing",
        "Questo PDF è danneggiato. Riparalo prima di firmarlo",
        "Dieses PDF ist beschädigt. Reparieren Sie es vor dem Signieren",
    ],
    [
        "This PDF is certified and does not allow further signatures",
        "Questo PDF è certificato e non ammette altre firme",
        "Dieses PDF ist zertifiziert und erlaubt keine weiteren Signaturen",
    ],
    [
        "The PDF has no such page",
        "Il PDF non ha questa pagina",
        "Das PDF hat diese Seite nicht",
    ],
    [
        "The certificate chain is too large for the PDF signature",
        "La catena di certificati è troppo grande per la firma nel PDF",
        "Die Zertifikatskette ist zu groß für die PDF-Signatur",
    ],
    [
        "Could not reserve space for the signature",
        "Non è stato possibile riservare lo spazio per la firma",
        "Für die Signatur konnte kein Platz reserviert werden",
    ],
    [
        "The page has no size",
        "La pagina non ha dimensioni",
        "Die Seite hat keine Größe",
    ],
    [
        "This is not a .p12/.pfx certificate file",
        "Questo non è un file di certificato .p12/.pfx",
        "Das ist keine .p12/.pfx-Zertifikatsdatei",
    ],
    [
        "Wrong password, or an unsupported kind of certificate file",
        "Password errata, o tipo di file di certificato non supportato",
        "Falsches Passwort oder nicht unterstützte Art von Zertifikatsdatei",
    ],
    [
        "The file contains no certificate",
        "Il file non contiene alcun certificato",
        "Die Datei enthält kein Zertifikat",
    ],
    [
        "The file contains no private key",
        "Il file non contiene alcuna chiave privata",
        "Die Datei enthält keinen privaten Schlüssel",
    ],
    [
        "The certificate expired on {}",
        "Il certificato è scaduto il {}",
        "Das Zertifikat ist abgelaufen am {}",
    ],
    [
        "The certificate is not valid until {}",
        "Il certificato non è valido prima del {}",
        "Das Zertifikat ist erst gültig ab {}",
    ],
    [
        "The certificate's RSA key is shorter than 2048 bits",
        "La chiave RSA del certificato è più corta di 2048 bit",
        "Der RSA-Schlüssel des Zertifikats ist kürzer als 2048 Bit",
    ],
    [
        "Could not unlock the card. Check that it is inserted and the PIN is right.",
        "Impossibile sbloccare la carta. Controlla che sia inserita e che il PIN sia giusto.",
        "Die Karte konnte nicht entsperrt werden. Prüfen Sie, ob sie eingesteckt und die PIN richtig ist.",
    ],
    [
        "The card has no private key for this certificate",
        "La carta non ha una chiave privata per questo certificato",
        "Die Karte hat keinen privaten Schlüssel für dieses Zertifikat",
    ],
    [
        "Could not load the card driver ({})",
        "Impossibile caricare il driver della carta ({})",
        "Der Kartentreiber konnte nicht geladen werden ({})",
    ],
    [
        "Could not read the card ({})",
        "Impossibile leggere la carta ({})",
        "Die Karte konnte nicht gelesen werden ({})",
    ],
];
