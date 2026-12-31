use crate::{
    bit4id,
    pades::{self, Placement},
    reader, shortcut,
    signer::{Signer, common_name, sign_each},
    token, translate, ui,
};
use gtk4::glib::DateTime;
use lopdf::{Document, Object, Stream, dictionary};
use openssl::{
    asn1::Asn1Time, bn::BigNum, cms::CMSOptions, cms::CmsContentInfo, error::ErrorStack,
    hash::MessageDigest, nid::Nid, pkcs12::Pkcs12, pkey::PKey, rsa::Rsa, x509::extension::KeyUsage,
    x509::*,
};
use std::{ffi::CString, fs, path::Path, process::Command};

const NAME: &str = "Nicolò (Test) Rossi";

fn signer(bits: u32, days_ago: i64, days_valid: u32) -> Signer {
    let key = PKey::from_rsa(Rsa::generate(bits).unwrap()).unwrap();
    let mut name = X509Name::builder().unwrap();
    name.append_entry_by_nid(Nid::COMMONNAME, NAME).unwrap();
    let name = name.build();
    let now = DateTime::now_utc().unwrap().to_unix();
    let start = now - days_ago * 86400;
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    b.set_serial_number(&BigNum::from_u32(7).unwrap().to_asn1_integer().unwrap())
        .unwrap();
    b.set_subject_name(&name).unwrap();
    b.set_issuer_name(&name).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::from_unix(start).unwrap())
        .unwrap();
    b.set_not_after(&Asn1Time::from_unix(start + i64::from(days_valid) * 86400).unwrap())
        .unwrap();
    b.append_extension(KeyUsage::new().non_repudiation().build().unwrap())
        .unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    Signer {
        cert: b.build(),
        key,
        chain: vec![],
    }
}

/// A one-page PDF whose size and rotation are inherited, with a crop box away from the origin.
fn pdf(rotate: i64) -> Vec<u8> {
    let mut out = vec![];
    document(rotate).save_to(&mut out).unwrap();
    out
}

/// The same with object and cross-reference streams, as most current software writes.
fn compressed_pdf() -> Vec<u8> {
    let mut out = vec![];
    document(0).save_modern(&mut out).unwrap();
    out
}

fn document(rotate: i64) -> Document {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let content = doc.add_object(Stream::new(
        dictionary! {},
        b"0 0 1 RG 60 60 80 80 re S".to_vec(),
    ));
    let page =
        doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => content });
    doc.set_object(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1, "Rotate" => rotate,
            "Resources" => dictionary! {},
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "CropBox" => vec![50.into(), 50.into(), 545.into(), 792.into()],
        },
    );
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", root);
    doc
}

fn sign_pdf(pdf: &[u8], signer: &Signer, y: f64) -> Vec<u8> {
    let at = Placement {
        page: 1,
        x: 20.0,
        y,
        ..Default::default()
    };
    pades::sign(pdf, signer, at, None, &DateTime::now_local().unwrap()).unwrap()
}

fn verify(cms: &[u8], detached: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut content = vec![];
    CmsContentInfo::from_der(cms)
        .ok()?
        .verify(
            None,
            None,
            detached,
            Some(&mut content),
            CMSOptions::BINARY | CMSOptions::NO_SIGNER_CERT_VERIFY,
        )
        .ok()?;
    Some(content)
}

/// Checks every signature in the PDF, returning one result per signature.
fn verify_pdf(pdf: &[u8]) -> Vec<bool> {
    let doc = Document::load_mem(pdf).unwrap();
    let signatures = doc.objects.values().filter_map(|o| o.as_dict().ok());
    signatures
        .filter(|d| d.has(b"ByteRange"))
        .map(|d| {
            let r: Vec<usize> = d
                .get(b"ByteRange")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|o| o.as_i64().unwrap() as usize)
                .collect();
            let signed = [&pdf[..r[1]], &pdf[r[2]..r[2] + r[3]]].concat();
            let Object::String(cms, _) = d.get(b"Contents").unwrap() else {
                panic!()
            };
            verify(cms, Some(&signed)).is_some()
        })
        .collect()
}

#[test]
fn cades_round_trip_and_tampering() {
    let data = b"line\nbinary\0\xff\r\n";
    let mut p7m = signer(2048, 1, 10).sign_enveloped(data).unwrap();
    assert_eq!(verify(&p7m, None).unwrap(), data);
    let at = p7m.windows(6).position(|w| w == b"binary").unwrap();
    p7m[at] ^= 1;
    assert!(verify(&p7m, None).is_none());
}

#[test]
fn pades_keeps_original_bytes_and_earlier_signatures() {
    let (original, signer) = (pdf(0), signer(2048, 1, 10));
    let once = sign_pdf(&original, &signer, 100.0);
    assert!(once.starts_with(&original));
    let mut twice = sign_pdf(&once, &signer, 200.0);
    assert!(twice.starts_with(&once));
    assert_eq!(verify_pdf(&twice), [true, true]);
    twice[20] ^= 1;
    assert_eq!(verify_pdf(&twice), [false, false]);
}

#[test]
fn signs_once_per_stamp() {
    let stamps = [100.0, 200.0, 300.0].map(|y| Placement {
        y,
        ..Default::default()
    });
    let when = DateTime::now_local().unwrap();
    let signed = pades::sign_all(&pdf(0), &signer(2048, 1, 10), &stamps, None, &when).unwrap();
    assert_eq!(verify_pdf(&signed), [true; 3]);
}

#[test]
fn stamp_stays_on_the_page() {
    let fit = |x, y, size| {
        let at = Placement {
            page: 1,
            x,
            y,
            size,
        }
        .fit(500.0, 400.0);
        (at.x, at.y, at.size)
    };
    assert_eq!(fit(10.0, 20.0, 1.0), (10.0, 20.0, 1.0));
    assert_eq!(fit(900.0, 900.0, 2.0), (100.0, 300.0, 2.0));
    assert_eq!(fit(-5.0, -5.0, 9.0), (0.0, 0.0, 2.5));
}

#[test]
fn stamp_size_reaches_the_pdf() {
    for (rotate, expected) in [(0, [300.0, 75.0]), (90, [75.0, 300.0])] {
        let at = Placement {
            size: 1.5,
            ..Default::default()
        };
        let when = DateTime::now_local().unwrap();
        let signed = pades::sign(&pdf(rotate), &signer(2048, 1, 10), at, None, &when).unwrap();
        let doc = Document::load_mem(&signed).unwrap();
        let mut fields = doc.objects.values().filter_map(|o| o.as_dict().ok());
        let field = fields.find(|d| d.has(b"Rect")).unwrap();
        let rect = field.get(b"Rect").unwrap().as_array().unwrap();
        let r: Vec<f32> = rect.iter().map(|v| v.as_float().unwrap()).collect();
        assert_eq!([r[2] - r[0], r[3] - r[1]], expected);
    }
}

#[test]
fn rejects_unusable_certificates() {
    let error = |s: Signer| s.sign_enveloped(b"x").unwrap_err().to_string();
    assert!(error(signer(2048, 10, 5)).contains("expired"));
    assert!(error(signer(2048, -5, 10)).contains("not valid until"));
    assert!(error(signer(1024, 1, 10)).contains("2048"));
}

#[test]
fn pkcs12_password() {
    let s = signer(2048, 1, 10);
    let p12 = Pkcs12::builder()
        .pkey(&s.key)
        .cert(&s.cert)
        .build2("right")
        .unwrap()
        .to_der()
        .unwrap();
    assert!(Signer::from_pkcs12(&p12, "right").is_ok());
    assert!(Signer::from_pkcs12(&p12, "wrong").is_err());
}

/// Writes samples to target/samples for pdfsig, qpdf and openssl to judge.
#[test]
#[ignore = "run by check.sh"]
fn write_samples() {
    let dir = Path::new("target/samples");
    fs::create_dir_all(dir).unwrap();
    let s = signer(2048, 1, 10);
    for rotate in [0, 90, 180, 270] {
        fs::write(
            dir.join(format!("r{rotate}.pdf")),
            sign_pdf(&pdf(rotate), &s, 100.0),
        )
        .unwrap();
    }
    fs::write(
        dir.join("twice.pdf"),
        sign_pdf(&sign_pdf(&pdf(0), &s, 100.0), &s, 200.0),
    )
    .unwrap();
    let compressed = sign_pdf(&sign_pdf(&compressed_pdf(), &s, 100.0), &s, 200.0);
    fs::write(dir.join("compressed.pdf"), compressed).unwrap();
    // Half see-through red, wider than tall.
    let image = pades::Image {
        width: 4,
        height: 2,
        rgb: [255, 0, 0].repeat(8),
        alpha: vec![128; 8],
    };
    let at = Placement {
        size: 2.0,
        ..Default::default()
    };
    let when = DateTime::now_local().unwrap();
    let with_image = pades::sign_all(&pdf(90), &s, &[at], Some(&image), &when).unwrap();
    fs::write(dir.join("image.pdf"), with_image).unwrap();
    fs::write(dir.join("plain.pdf"), pdf(0)).unwrap();
    fs::write(dir.join("doc.p7m"), s.sign_enveloped(b"hello\n").unwrap()).unwrap();
    fs::write(dir.join("cert.pem"), s.cert.to_pem().unwrap()).unwrap();
    let p12 = Pkcs12::builder()
        .name("t")
        .pkey(&s.key)
        .cert(&s.cert)
        .build2("test")
        .unwrap();
    fs::write(dir.join("test.p12"), p12.to_der().unwrap()).unwrap();
}

/// Signs with SoftHSM standing in for a smart card. check.sh prepares the token.
#[test]
#[ignore = "run by check.sh"]
fn signs_with_token() {
    let module = std::env::var("SOFTHSM2_MODULE").unwrap();
    let s = signer(2048, 1, 10);
    let dir = std::env::var("TOKEN_DIR").unwrap();
    let (key, cert) = (format!("{dir}/key.der"), format!("{dir}/cert.der"));
    fs::write(&key, s.key.private_key_to_der().unwrap()).unwrap();
    fs::write(&cert, s.cert.to_der().unwrap()).unwrap();
    for (kind, file) in [("privkey", &key), ("cert", &cert)] {
        let ok = Command::new("pkcs11-tool")
            .args([
                "--module", &module, "--login", "--pin", "1234", "--id", "01",
            ])
            .args(["--write-object", file, "--type", kind])
            // Keys for legal signatures want the PIN again for each one.
            .args((kind == "privkey").then_some("--always-auth"))
            .status()
            .unwrap()
            .success();
        assert!(ok);
    }
    // Repeated, as every use loads the driver again.
    let drivers = [module.into()];
    let found = token::identities(&drivers);
    assert_eq!(found.len(), 1);
    assert_eq!(token::identities(&drivers).len(), 1);
    let card = &found[0];
    assert!(token::unlock(card, "9999", |_| Ok(())).is_err());
    let (p7m, pdf) = token::unlock(card, "1234", |token| {
        assert!(
            token.key.private_key_to_der().is_err(),
            "the key must stay on the token"
        );
        Ok((
            token.sign_enveloped(b"hi")?,
            sign_pdf(&sign_pdf(&pdf(0), token, 100.0), token, 200.0),
        ))
    })
    .unwrap();
    assert_eq!(verify(&p7m, None).unwrap(), b"hi");
    assert_eq!(verify_pdf(&pdf), [true, true]);
}

#[test]
fn finds_drivers_makers_first() {
    let dir = std::env::temp_dir().join(format!("rustsign-{}", std::process::id()));
    fs::create_dir_all(dir.join("pkcs11")).unwrap();
    let dir = dir.canonicalize().unwrap();
    let opensc = dir.join("pkcs11").join(token::DRIVERS.last().unwrap());
    let maker = dir.join(token::DRIVERS[0]);
    for file in [&opensc, &maker, &dir.join("unrelated.so")] {
        fs::write(file, "").unwrap();
    }
    assert_eq!(token::find_drivers(&[&dir, &dir]), [maker, opensc]);
    fs::remove_dir_all(dir).unwrap();
}

/// GLib reads the entry the way desktops do.
/// With a stand-in for the system's library: two readers, the second with the given state.
#[test]
#[cfg(unix)]
fn notices_a_silent_card() {
    let dir = std::env::temp_dir().join(format!("rustsign-reader-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("pcsc.c");
    fs::write(
        &source,
        r#"#include <string.h>
        #ifdef __APPLE__
        typedef int LONG; typedef unsigned DWORD;
        #pragma pack(1)
        #else
        typedef long LONG; typedef unsigned long DWORD;
        #endif
        struct state { const char *reader; void *data; DWORD current, event, size; unsigned char atr[33]; };
        LONG SCardEstablishContext(DWORD s, void *a, void *b, LONG *c) { *c = 7; return s != 2; }
        LONG SCardListReaders(LONG c, char *g, char *names, DWORD *size) {
            memcpy(names, "One\0Two 00\0", 12); *size = 12; return c != 7; }
        LONG SCardGetStatusChange(LONG c, DWORD t, struct state *s, DWORD n) {
            s->event = strcmp(s->reader, "Two 00") ? 0x12 : STATE; return c != 7 || n != 1; }
        LONG SCardReleaseContext(LONG c) { return 0; }"#,
    )
    .unwrap();
    for (state, silent) in [("0x222", true), ("0x22", false)] {
        let library = dir.join(format!("{state}.so"));
        let built = Command::new("cc")
            .args(["-shared", "-fPIC", &format!("-DSTATE={state}"), "-o"])
            .args([&library, &source])
            .status();
        assert!(built.unwrap().success());
        let library = CString::new(library.to_str().unwrap()).unwrap();
        assert_eq!(reader::has_silent_card_in(&library), silent);
    }
    assert!(!reader::has_silent_card_in(c"no-such-library.so"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shortcut_starts_the_appimage() {
    let dir = std::env::temp_dir().join(format!("rustsign-shortcut-{}", std::process::id()));
    let app = Path::new(r#"/home/a b/100% "$HOME" `x` \y/Open.AppImage"#);
    shortcut::install_in(&dir, app).unwrap();
    let entry = gtk4::glib::KeyFile::new();
    let path = dir.join("applications/network.qnets.Rustsign.desktop");
    entry
        .load_from_file(path, gtk4::glib::KeyFileFlags::NONE)
        .unwrap();
    let exec = entry.string("Desktop Entry", "Exec").unwrap();
    let args = gtk4::glib::shell_parse_argv(exec.as_str()).unwrap();
    assert_eq!(
        args[0].to_str().unwrap().replace("%%", "%"),
        app.to_str().unwrap()
    );
    assert_eq!(args[1], "%F");
    assert!(
        dir.join("icons/hicolor/scalable/apps/network.qnets.Rustsign.svg")
            .exists()
    );
    fs::remove_dir_all(dir).unwrap();
}

/// Fails when Bit4id publishes a new version: update the constants in bit4id.rs then.
#[test]
#[ignore = "run by check.sh, downloads from Bit4id"]
fn downloads_the_bit4id_driver() {
    let dir = std::env::temp_dir().join(format!("rustsign-bit4id-{}", std::process::id()));
    // Twice, as a second download replaces the first.
    for _ in 0..2 {
        bit4id::install(&dir.join("bit4id")).unwrap();
    }
    let driver = dir.join("bit4id/usr/lib/bit4id/libbit4xpki.so");
    assert_eq!(fs::metadata(&driver).unwrap().len(), 2_207_317);
    // It loads, and finds no card here or a real one.
    token::identities(&[driver]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn every_text_is_translated() {
    let sources = [
        include_str!("bit4id.rs"),
        include_str!("pades.rs"),
        include_str!("shortcut.rs"),
        include_str!("signer.rs"),
        include_str!("token.rs"),
        include_str!("ui.rs"),
    ]
    .concat()
    .replace("push_str(", "");
    let calls = sources
        .split("tr(")
        .chain(sources.split("tr_with("))
        .skip(1);
    let used: Vec<&str> = calls
        .filter_map(|after| after.trim_start().strip_prefix('"')?.split('"').next())
        .collect();
    assert!(used.len() > 80);
    for text in used {
        let row = translate::TEXTS.iter().find(|row| row[0] == text);
        let row = row.unwrap_or_else(|| panic!("no translation of {text:?}"));
        for translated in row {
            let holes = translated.matches("{}").count();
            assert_eq!(holes, text.matches("{}").count(), "{translated}");
        }
    }
}

#[test]
fn speaks_the_first_known_language() {
    assert_eq!(translate::column(["it_IT.UTF-8", "it", "C"]), Some(1));
    assert_eq!(translate::column(["fr_FR", "de_AT", "en"]), Some(2));
    assert_eq!(translate::column(["en_US", "it"]), None);
    assert_eq!(translate::column(["C"]), None);
    assert_eq!(translate::lookup("Close", 1), "Chiudi");
}

#[test]
fn names_people_not_card_numbers() {
    let name = |entries: &[(Nid, &str)]| {
        let mut b = X509Name::builder().unwrap();
        for (nid, text) in entries {
            b.append_entry_by_nid(*nid, text).unwrap();
        }
        common_name(&b.build())
    };
    let cn = (Nid::COMMONNAME, "TAXCODE/7430.2/hash=");
    let person = [cn, (Nid::SURNAME, "ROSSI"), (Nid::GIVENNAME, "ANNA")];
    assert_eq!(name(&person), "ANNA ROSSI");
    assert_eq!(name(&[cn]), cn.1);
    assert_eq!(name(&[(Nid::ORGANIZATIONNAME, "Org")]), "Org");
}

/// Bit4id's driver lists nothing until it has read every certificate once.
#[test]
fn reads_certificates_of_a_hesitant_driver() {
    let mut tries = 0;
    let found = token::read_all(|| {
        tries += 1;
        match tries {
            1 => Err("buffer too small".into()),
            2 => Ok(vec![]),
            _ => Ok(vec![1, 2]),
        }
    });
    assert_eq!(found.unwrap(), [1, 2]);
    assert!(token::read_all(|| Err::<Vec<()>, _>("no card".into())).is_err());
}

#[test]
fn a_bad_document_does_not_stop_the_others() {
    let s = signer(2048, 1, 10);
    let signed = sign_each(&[pdf(0), b"not a pdf".to_vec(), pdf(90)], |data| {
        let at = Placement::default();
        pades::sign(data, &s, at, None, &DateTime::now_local().unwrap())
    });
    assert_eq!(signed.len(), 3);
    assert_eq!(verify_pdf(signed[0].as_ref().unwrap()), [true]);
    assert!(signed[1].is_err());
    assert_eq!(verify_pdf(signed[2].as_ref().unwrap()), [true]);
}

/// Every try with a PIN the key refuses brings the card closer to being blocked.
#[test]
fn a_failing_key_is_not_tried_again() {
    let mut tries = 0;
    let signed = sign_each(&[1, 2, 3], |n| {
        tries += 1;
        if *n == 2 {
            return Err(ErrorStack::get().into());
        }
        Ok(vec![])
    });
    assert_eq!(tries, 2);
    assert!(signed[0].is_ok() && signed[1].is_err() && signed[2].is_err());
}

#[test]
fn bulk_names_never_overwrite() {
    let free = |original, pades, taken: &[&str]| {
        ui::free_name(original, pades, |name| taken.contains(&name))
    };
    assert_eq!(free("a.pdf", true, &[]), "a-signed.pdf");
    assert_eq!(
        free("a.pdf", true, &["a-signed.pdf", "a (2)-signed.pdf"]),
        "a (3)-signed.pdf"
    );
    assert_eq!(free("a.docx", false, &["a.docx.p7m"]), "a (2).docx.p7m");
    assert_eq!(free("README", false, &["README.p7m"]), "README (2).p7m");
}
