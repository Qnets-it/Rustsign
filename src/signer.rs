//! Produces the CMS signature that both CAdES (.p7m) and PAdES (PDF) are built on.
use crate::translate::{tr, tr_with};
use openssl::{
    asn1::Asn1Time,
    cms::{CMSOptions, CmsContentInfo},
    error::ErrorStack,
    nid::Nid,
    pkcs12::Pkcs12,
    pkey::{PKey, Private},
    stack::Stack,
    x509::{X509, X509NameRef, X509Ref},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

// Flags from openssl/cms.h that the openssl crate does not name.
const CMS_CADES: u32 = 0x10_0000;
const CMS_NO_SIGNING_TIME: u32 = 0x40_0000; // OpenSSL 3.5+

#[derive(Clone)]
pub struct Signer {
    pub cert: X509,
    pub key: PKey<Private>,
    pub chain: Vec<X509>,
}

impl Signer {
    pub fn from_pkcs12(der: &[u8], password: &str) -> Result<Self> {
        let p12 = Pkcs12::from_der(der)
            .map_err(|_| tr("This is not a .p12/.pfx certificate file"))?
            .parse2(password)
            .map_err(|_| tr("Wrong password, or an unsupported kind of certificate file"))?;
        Ok(Self {
            cert: p12.cert.ok_or(tr("The file contains no certificate"))?,
            key: p12.pkey.ok_or(tr("The file contains no private key"))?,
            chain: p12.ca.into_iter().flatten().collect(),
        })
    }

    /// CAdES B-B with the document embedded: the content of a .p7m file.
    pub fn sign_enveloped(&self, data: &[u8]) -> Result<Vec<u8>> {
        self.sign(data, CMSOptions::empty())
    }

    /// Detached signature for PAdES, which forbids the signing-time attribute (the PDF has /M).
    pub fn sign_detached(&self, data: &[u8]) -> Result<Vec<u8>> {
        self.sign(
            data,
            CMSOptions::DETACHED | CMSOptions::from_bits_retain(CMS_NO_SIGNING_TIME),
        )
    }

    fn sign(&self, data: &[u8], flags: CMSOptions) -> Result<Vec<u8>> {
        check_certificate(&self.cert)?;
        let mut chain = Stack::new()?;
        for cert in &self.chain {
            chain.push(cert.clone())?;
        }
        // The digest is OpenSSL's default for the key, SHA-256 for RSA and EC.
        let flags = flags
            | CMSOptions::BINARY
            | CMSOptions::NOSMIMECAP
            | CMSOptions::from_bits_retain(CMS_CADES);
        let cms = CmsContentInfo::sign(
            Some(&self.cert),
            Some(&self.key),
            Some(&chain),
            Some(data),
            flags,
        )?;
        Ok(cms.to_der()?)
    }
}

/// Signs documents one after another, with a result for each. A document that cannot be signed is
/// skipped, but a failing key is not tried again: repeating a refused PIN blocks the card.
pub fn sign_each<T>(
    documents: &[T],
    mut sign: impl FnMut(&T) -> Result<Vec<u8>>,
) -> Vec<Result<Vec<u8>>> {
    let mut key_failed = false;
    documents
        .iter()
        .map(|document| {
            if key_failed {
                return Err(tr("Not tried, as the key failed on an earlier document").into());
            }
            let signed = sign(document);
            // Only OpenSSL, which holds the key, reports errors of this type.
            key_failed = matches!(&signed, Err(e) if e.is::<ErrorStack>());
            signed
        })
        .collect()
}

/// Why the certificate cannot sign right now, if so.
pub fn check_certificate(cert: &X509Ref) -> Result<()> {
    let now = Asn1Time::days_from_now(0)?;
    if cert.not_after() < now {
        return Err(tr_with("The certificate expired on {}", cert.not_after()).into());
    }
    if cert.not_before() > now {
        return Err(tr_with("The certificate is not valid until {}", cert.not_before()).into());
    }
    let key = cert.public_key()?;
    if key.rsa().is_ok() && key.bits() < 2048 {
        return Err(tr("The certificate's RSA key is shorter than 2048 bits").into());
    }
    Ok(())
}

/// The name of a certificate's owner (`subject_name`) or of who vouches for it (`issuer_name`).
/// Italian CNS cards hold a tax code and card number as common name, so a person's own name wins.
pub fn common_name(name: &X509NameRef) -> String {
    let text = |nid| {
        let entry = name.entries_by_nid(nid).next()?;
        Some(entry.data().to_string().ok()?.to_string())
    };
    if let (Some(given), Some(family)) = (text(Nid::GIVENNAME), text(Nid::SURNAME)) {
        return format!("{given} {family}");
    }
    text(Nid::COMMONNAME)
        .or_else(|| Some(name.entries().next()?.data().to_string().ok()?.to_string()))
        .unwrap_or_else(|| "Unknown".into())
}
