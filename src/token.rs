//! Smart cards and USB tokens, through OpenSSL's store API and pkcs11-provider.
use crate::signer::{Result, Signer};
use foreign_types_shared::ForeignType;
use openssl::{
    error::ErrorStack,
    pkey::{PKey, Private},
    x509::X509,
};
use openssl_sys as ffi;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    path::{Path, PathBuf},
    ptr,
    sync::Mutex,
};

#[repr(C)]
struct OsslParam {
    key: *const c_char,
    data_type: c_uint,
    data: *mut c_void,
    data_size: usize,
    return_size: usize,
}
const OSSL_PARAM_UTF8_STRING: c_uint = 4;
const STORE_INFO_PKEY: c_int = 4;
const STORE_INFO_CERT: c_int = 5;
const KU_NON_REPUDIATION: u32 = 0x40;
const KU_KEY_CERT_SIGN: u32 = 0x04;

unsafe extern "C" {
    fn OSSL_PROVIDER_load_ex(
        ctx: *mut c_void,
        name: *const c_char,
        params: *mut OsslParam,
    ) -> *mut c_void;
    fn OSSL_STORE_open(
        uri: *const c_char,
        ui: *const c_void,
        ui_data: *mut c_void,
        post: *const c_void,
        post_data: *mut c_void,
    ) -> *mut c_void;
    fn OSSL_STORE_expect(ctx: *mut c_void, kind: c_int) -> c_int;
    fn OSSL_STORE_load(ctx: *mut c_void) -> *mut c_void;
    fn OSSL_STORE_eof(ctx: *mut c_void) -> c_int;
    fn OSSL_STORE_close(ctx: *mut c_void) -> c_int;
    fn OSSL_STORE_INFO_get1_PKEY(info: *const c_void) -> *mut ffi::EVP_PKEY;
    fn OSSL_STORE_INFO_get1_CERT(info: *const c_void) -> *mut ffi::X509;
    fn OSSL_STORE_INFO_free(info: *mut c_void);
}

/// Certificates on the token that can sign, non-repudiation ones first, plus its CA certificates.
/// Italian cards also carry a CNS login certificate, which must not be the default choice.
pub fn certificates(module: &Path) -> Result<(Vec<X509>, Vec<X509>)> {
    load_provider(module)?;
    let certs = load(c"pkcs11:type=cert", STORE_INFO_CERT, |info| unsafe {
        let cert = OSSL_STORE_INFO_get1_CERT(info);
        (!cert.is_null()).then(|| X509::from_ptr(cert))
    })?;
    let usage = |c: &X509| match unsafe { ffi::X509_get_key_usage(c.as_ptr()) } {
        u32::MAX => 0, // no key usage extension
        bits => bits,
    };
    let (ca, mut signing): (Vec<_>, Vec<_>) = certs
        .into_iter()
        .partition(|c| usage(c) & KU_KEY_CERT_SIGN != 0);
    signing.sort_by_key(|c| usage(c) & KU_NON_REPUDIATION == 0);
    if signing.is_empty() {
        return Err("No signing certificate found. Is the card inserted?".into());
    }
    Ok((signing, ca))
}

/// Logs in with `pin` and pairs `cert` with its private key, which never leaves the token.
// shortcut: the PIN is offered to every token the driver lists, select by token label once
// someone uses two tokens at the same time.
pub fn unlock(cert: X509, chain: Vec<X509>, pin: &str) -> Result<Signer> {
    let pin: String = pin.bytes().map(|b| format!("%{b:02X}")).collect();
    let uri = CString::new(format!("pkcs11:type=private?pin-value={pin}"))?;
    let keys: Vec<PKey<Private>> = load(&uri, STORE_INFO_PKEY, |info| unsafe {
        let key = OSSL_STORE_INFO_get1_PKEY(info);
        (!key.is_null()).then(|| PKey::from_ptr(key))
    })
    .map_err(|e| format!("Could not unlock the card, check the PIN ({e})"))?;
    if keys.is_empty() {
        return Err("Could not unlock the card, check the PIN".into());
    }
    let public = cert.public_key()?;
    let key = keys.into_iter().find(|k| public.public_eq(k));
    ErrorStack::get(); // a mismatch leaves errors queued
    Ok(Signer {
        cert,
        key: key.ok_or("The card has no private key for this certificate")?,
        chain,
    })
}

fn load_provider(module: &Path) -> Result<()> {
    static LOADED: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut loaded = LOADED.lock().unwrap();
    match &*loaded {
        Some(path) if path == module => return Ok(()),
        Some(_) => return Err("Restart the app to use a different card driver".into()),
        None => {}
    }
    let path = CString::new(
        module
            .to_str()
            .ok_or("The driver path is not valid UTF-8")?,
    )?;
    let mut params = [
        OsslParam {
            key: c"pkcs11-module-path".as_ptr(),
            data_type: OSSL_PARAM_UTF8_STRING,
            data: path.as_ptr() as *mut c_void,
            data_size: path.as_bytes().len(),
            return_size: usize::MAX,
        },
        OsslParam {
            key: ptr::null(),
            data_type: 0,
            data: ptr::null_mut(),
            data_size: 0,
            return_size: 0,
        },
    ];
    // Loading any provider by hand turns off the automatic default one, so load it as well.
    // Both stay loaded until the process ends.
    unsafe {
        if ffi::OSSL_PROVIDER_load(ptr::null_mut(), c"default".as_ptr()).is_null()
            || OSSL_PROVIDER_load_ex(ptr::null_mut(), c"pkcs11".as_ptr(), params.as_mut_ptr())
                .is_null()
        {
            return Err(format!("Could not load pkcs11-provider ({})", ErrorStack::get()).into());
        }
    }
    *loaded = Some(module.to_owned());
    Ok(())
}

fn load<T>(uri: &CStr, kind: c_int, take: impl Fn(*const c_void) -> Option<T>) -> Result<Vec<T>> {
    let mut found = Vec::new();
    unsafe {
        let store = OSSL_STORE_open(
            uri.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            ptr::null_mut(),
        );
        if store.is_null() {
            return Err(format!("Could not read the card ({})", ErrorStack::get()).into());
        }
        OSSL_STORE_expect(store, kind);
        while OSSL_STORE_eof(store) == 0 {
            let info = OSSL_STORE_load(store);
            if info.is_null() {
                break;
            }
            found.extend(take(info));
            OSSL_STORE_INFO_free(info);
        }
        OSSL_STORE_close(store);
    }
    let errors = ErrorStack::get();
    if found.is_empty() && !errors.errors().is_empty() {
        return Err(errors.into());
    }
    Ok(found)
}
