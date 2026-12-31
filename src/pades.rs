//! PAdES B-B: appends a visible signature to a PDF without touching its existing bytes.
use crate::{
    signer::{Result, Signer, common_name},
    translate::tr,
};
use gtk4::glib::DateTime;
use lopdf::{
    Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream, StringFormat,
    content::{Content, Operation},
    dictionary,
};

pub const STAMP_WIDTH: f64 = 200.0;
pub const STAMP_HEIGHT: f64 = 50.0;
const SIGNATURE_BYTES: usize = 16384;
const RANGE_PLACEHOLDER: i64 = 9_999_999_999;

/// Top-left corner of the stamp, in points from the top-left of the page as displayed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub page: u32, // from 1
    pub x: f64,
    pub y: f64,
    pub size: f64, // 1 is STAMP_WIDTH x STAMP_HEIGHT
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            page: 1,
            x: 0.0,
            y: 0.0,
            size: 1.0,
        }
    }
}

impl Placement {
    /// Moved, and shrunk if it must be, to lie inside a page of this size.
    pub fn fit(self, page_width: f64, page_height: f64) -> Self {
        let size = self
            .size
            .min(page_width / STAMP_WIDTH)
            .min(page_height / STAMP_HEIGHT);
        Self {
            page: self.page,
            x: self.x.min(page_width - STAMP_WIDTH * size).max(0.0),
            y: self.y.min(page_height - STAMP_HEIGHT * size).max(0.0),
            size,
        }
    }
}

/// An image for the stamp, one byte per channel and no padding between rows.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub alpha: Vec<u8>,
}

/// The size in the stamp of an image with these proportions. It goes at the left, 6 points in.
pub fn image_size(width: f64, height: f64) -> (f64, f64) {
    let scale = (60.0 / width).min((STAMP_HEIGHT - 12.0) / height);
    (width * scale, height * scale)
}

/// Where the text starts, next to an image of this width in the stamp.
pub fn text_left(image_width: Option<f64>) -> f64 {
    image_width.map_or(6.0, |width| width + 12.0)
}

/// 0.7 em is wider than the average Helvetica capital, so long names still fit.
pub fn font_size(line: &str, left: f64) -> f64 {
    let widest = 0.7 * line.chars().count().max(1) as f64;
    ((STAMP_WIDTH - left - 6.0) / widest).min(10.0)
}

pub fn stamp_lines(name: &str, when: &DateTime) -> Result<[String; 3]> {
    Ok([
        tr("Signed digitally by").into(),
        name.into(),
        when.format("%Y-%m-%d %H:%M:%S %:z")?.into(),
    ])
}

/// One signature per stamp, each covering those before it.
pub fn sign_all(
    pdf: &[u8],
    signer: &Signer,
    stamps: &[Placement],
    image: Option<&Image>,
    when: &DateTime,
) -> Result<Vec<u8>> {
    let mut signed = pdf.to_vec();
    for at in stamps {
        signed = sign(&signed, signer, *at, image, when)?;
    }
    Ok(signed)
}

pub fn sign(
    pdf: &[u8],
    signer: &Signer,
    at: Placement,
    image: Option<&Image>,
    when: &DateTime,
) -> Result<Vec<u8>> {
    let prev = Document::load_mem(pdf)?;
    if prev.is_encrypted() || prev.was_encrypted() {
        return Err(tr("Password-protected PDFs cannot be signed").into());
    }
    if prev.xref_start == 0 {
        return Err(tr("This PDF is damaged. Repair it before signing").into());
    }
    if forbids_changes(&prev) {
        return Err(tr("This PDF is certified and does not allow further signatures").into());
    }
    let page_id = *prev
        .get_pages()
        .get(&at.page)
        .ok_or(tr("The PDF has no such page"))?;
    let (rect, rotation) = stamp_rect(&prev, page_id, at)?;
    let root_id = prev.trailer.get(b"Root")?.as_reference()?;
    let mut page = prev.get_dictionary(page_id)?.clone();
    let mut catalog = prev.catalog()?.clone();
    let mut annots = array(&prev, &page, b"Annots");
    let form_id = catalog.get(b"AcroForm").and_then(Object::as_reference).ok();
    let mut form = dict(&prev, &catalog, b"AcroForm")
        .cloned()
        .unwrap_or_default();
    let mut fields = array(&prev, &form, b"Fields");

    let mut update = IncrementalDocument::create_from(pdf.to_vec(), prev);
    let doc = &mut update.new_document;
    let signature = doc.add_object(dictionary! {
        "Type" => "Sig",
        "Filter" => "Adobe.PPKLite",
        "SubFilter" => "ETSI.CAdES.detached",
        "M" => Object::string_literal(when.to_utc()?.format("D:%Y%m%d%H%M%SZ")?.as_str()),
        "ByteRange" => vec![0.into(), RANGE_PLACEHOLDER.into(), RANGE_PLACEHOLDER.into(), RANGE_PLACEHOLDER.into()],
        "Contents" => Object::String(vec![0; SIGNATURE_BYTES], StringFormat::Hexadecimal),
    });
    let image = image
        .map(|image| -> Result<_> {
            let (w, h) = image_size(image.width.into(), image.height.into());
            Ok((add_image(doc, image)?, w, h))
        })
        .transpose()?;
    let appearance = appearance(
        &stamp_lines(&common_name(signer.cert.subject_name()), when)?,
        rotation,
        image,
    )?;
    let appearance = doc.add_object(appearance);
    let field = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Widget",
        "FT" => "Sig",
        "T" => Object::string_literal(format!("Signature{}", signature.0)),
        "V" => signature,
        "F" => 132, // printed and locked
        "P" => page_id,
        "Rect" => rect.map(Object::from).to_vec(),
        "AP" => dictionary! { "N" => appearance },
    });
    annots.push(field.into());
    page.set("Annots", annots);
    doc.set_object(page_id, page);
    fields.push(field.into());
    form.set("Fields", fields);
    form.set("SigFlags", 3); // has signatures, append only
    match form_id {
        Some(id) => doc.set_object(id, form),
        None => {
            catalog.set("AcroForm", form);
            doc.set_object(root_id, catalog);
        }
    }

    let mut out = Vec::new();
    update.save_to(&mut out)?;
    embed_signature(&mut out, pdf.len(), signer)?;
    Ok(out)
}

/// Fills in the ByteRange, signs everything outside /Contents and stores the result there.
fn embed_signature(out: &mut [u8], update_start: usize, signer: &Signer) -> Result<()> {
    let p = RANGE_PLACEHOLDER;
    let range = format!("[0 {p} {p} {p}]");
    let range_at = find(out, update_start, range.as_bytes())?;
    let contents = format!("<{}>", "00".repeat(SIGNATURE_BYTES));
    let start = find(out, update_start, contents.as_bytes())?;
    let end = start + contents.len();

    let actual = format!("[0 {start} {end} {}]", out.len() - end);
    let padded = format!("{actual:<width$}", width = range.len());
    out[range_at..range_at + range.len()].copy_from_slice(padded.as_bytes());

    let cms = signer.sign_detached(&[&out[..start], &out[end..]].concat())?;
    if cms.len() > SIGNATURE_BYTES {
        return Err(tr("The certificate chain is too large for the PDF signature").into());
    }
    let hex: String = cms.iter().map(|b| format!("{b:02x}")).collect();
    out[start + 1..start + 1 + hex.len()].copy_from_slice(hex.as_bytes());
    Ok(())
}

fn find(haystack: &[u8], from: usize, needle: &[u8]) -> Result<usize> {
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| from + i)
        .ok_or_else(|| tr("Could not reserve space for the signature").into())
}

fn dict<'a>(doc: &'a Document, parent: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    doc.dereference(parent.get(key).ok()?)
        .ok()?
        .1
        .as_dict()
        .ok()
}

fn array(doc: &Document, parent: &Dictionary, key: &[u8]) -> Vec<Object> {
    parent
        .get(key)
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_array())
        .cloned()
        .unwrap_or_default()
}

fn forbids_changes(doc: &Document) -> bool {
    let level = || {
        let perms = dict(doc, doc.catalog().ok()?, b"Perms")?;
        let signature = dict(doc, perms, b"DocMDP")?;
        let reference = array(doc, signature, b"Reference");
        let reference = doc.dereference(reference.first()?).ok()?.1.as_dict().ok()?;
        dict(doc, reference, b"TransformParams")?
            .get(b"P")
            .ok()?
            .as_i64()
            .ok()
    };
    level() == Some(1)
}

/// Looks a page attribute up through its parents, as PDF inheritance requires.
fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut node = doc.get_dictionary(page).ok()?;
    for _ in 0..64 {
        if let Ok(value) = node.get(key) {
            return doc.dereference(value).ok().map(|(_, o)| o);
        }
        node = dict(doc, node, b"Parent")?;
    }
    None
}

fn page_box(doc: &Document, page: ObjectId, key: &[u8]) -> Option<[f64; 4]> {
    let mut v = [0.0f64; 4];
    let values = inherited(doc, page, key)?.as_array().ok()?;
    for (slot, value) in v.iter_mut().zip(values) {
        *slot = doc.dereference(value).ok()?.1.as_float().ok()?.into();
    }
    Some([
        v[0].min(v[2]),
        v[1].min(v[3]),
        v[0].max(v[2]),
        v[1].max(v[3]),
    ])
}

/// Converts the on-screen position to PDF coordinates, honouring crop box and page rotation.
fn stamp_rect(doc: &Document, page: ObjectId, at: Placement) -> Result<([f32; 4], i64)> {
    let media = page_box(doc, page, b"MediaBox").ok_or(tr("The page has no size"))?;
    let crop = page_box(doc, page, b"CropBox").unwrap_or(media);
    let (left, bottom) = (crop[0].max(media[0]), crop[1].max(media[1]));
    let (w, h) = (crop[2].min(media[2]) - left, crop[3].min(media[3]) - bottom);
    let rotation = inherited(doc, page, b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0)
        .rem_euclid(360);
    let (shown_w, shown_h) = if rotation % 180 == 0 { (w, h) } else { (h, w) };
    let Placement { x, y, size, .. } = at.fit(shown_w, shown_h);
    let to_page = |x: f64, y: f64| match rotation {
        90 => (y, x),
        180 => (w - x, y),
        270 => (w - y, h - x),
        _ => (x, h - y),
    };
    let (a, b) = (
        to_page(x, y),
        to_page(x + STAMP_WIDTH * size, y + STAMP_HEIGHT * size),
    );
    let rect = [
        left + a.0.min(b.0),
        bottom + a.1.min(b.1),
        left + a.0.max(b.0),
        bottom + a.1.max(b.1),
    ];
    Ok((rect.map(|v| v as f32), rotation))
}

fn add_image(doc: &mut Document, image: &Image) -> Result<ObjectId> {
    let mut stream = |space: &str, data: &[u8], mask: Option<ObjectId>| -> Result<ObjectId> {
        let mut dict = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => i64::from(image.width),
            "Height" => i64::from(image.height),
            "ColorSpace" => space,
            "BitsPerComponent" => 8,
        };
        if let Some(mask) = mask {
            dict.set("SMask", mask);
        }
        let mut stream = Stream::new(dict, data.to_vec());
        stream.compress()?;
        Ok(doc.add_object(stream))
    };
    let mask = stream("DeviceGray", &image.alpha, None)?;
    stream("DeviceRGB", &image.rgb, Some(mask))
}

/// `image` is an image object and its size in the stamp.
// shortcut: Helvetica is not embedded and covers Western European letters only, embed a font
// for PDF/A output or for names in other scripts.
fn appearance(
    lines: &[String; 3],
    rotation: i64,
    image: Option<(ObjectId, f64, f64)>,
) -> Result<Stream> {
    let (w, h) = (STAMP_WIDTH as f32, STAMP_HEIGHT as f32);
    let mut ops = vec![
        Operation::new(
            "re",
            [0.5, 0.5, w - 1.0, h - 1.0].map(Object::from).to_vec(),
        ),
        Operation::new("S", vec![]),
    ];
    let left = text_left(image.map(|(_, w, _)| w));
    let mut resources = dictionary! { "Font" => dictionary! { "F" => dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    } } };
    if let Some((id, w, h)) = image {
        let bottom = (STAMP_HEIGHT - h) / 2.0;
        let place = [w, 0.0, 0.0, h, 6.0, bottom].map(|v| Object::from(v as f32));
        ops.extend([
            Operation::new("q", vec![]),
            Operation::new("cm", place.to_vec()),
            Operation::new("Do", vec!["I".into()]),
            Operation::new("Q", vec![]),
        ]);
        resources.set("XObject", dictionary! { "I" => id });
    }
    for (line, y) in lines.iter().zip([35.0f32, 21.0, 8.0]) {
        let text: Vec<u8> = line
            .chars()
            .map(|c| match c as u32 {
                n @ (0x20..=0x7e | 0xa0..=0xff) => n as u8,
                _ => b'?',
            })
            .collect();
        let size = font_size(line, left) as f32;
        ops.extend([
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F".into(), size.into()]),
            Operation::new("Td", vec![(left as f32).into(), y.into()]),
            Operation::new("Tj", vec![Object::String(text, StringFormat::Literal)]),
            Operation::new("ET", vec![]),
        ]);
    }
    let matrix: [i64; 6] = match rotation {
        90 => [0, 1, -1, 0, 0, 0],
        180 => [-1, 0, 0, -1, 0, 0],
        270 => [0, -1, 1, 0, 0, 0],
        _ => [1, 0, 0, 1, 0, 0],
    };
    Ok(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "Matrix" => matrix.map(Object::from).to_vec(),
            "Resources" => resources,
        },
        Content { operations: ops }.encode()?,
    ))
}
