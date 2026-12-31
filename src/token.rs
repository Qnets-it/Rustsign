//! Smart cards and USB tokens, through OpenSSL's store API and pkcs11-provider.
//! The driver is found by trying every known one and seeing which can read the card.
use crate::{
    bit4id,
    signer::{Result, Signer},
    translate::{tr, tr_with},
};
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
    sync::{Mutex, PoisonError},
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
    fn OSSL_LIB_CTX_set0_default(ctx: *mut ffi::OSSL_LIB_CTX) -> *mut ffi::OSSL_LIB_CTX;
    fn OSSL_PROVIDER_set_default_search_path(
        ctx: *mut ffi::OSSL_LIB_CTX,
        path: *const c_char,
    ) -> c_int;
    fn OSSL_PROVIDER_load_ex(
        ctx: *mut ffi::OSSL_LIB_CTX,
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
    fn UI_null() -> *const c_void;
    fn UI_set_default_method(method: *const c_void);
}

/// PKCS#11 drivers by file name. OpenSC is last: a maker's own driver knows its card better.
#[cfg(target_os = "linux")]
pub const DRIVERS: &[&str] = &[
    "libbit4xpki.so", // Bit4id: most Italian signature cards
    "libbit4ipki.so",
    "libbit4opki.so",
    "libcie-pkcs11.so",    // Italian identity card
    "libeTPkcs11.so",      // SafeNet eToken
    "libeToken.so",        // SafeNet eToken
    "libIDPrimePKCS11.so", // Thales IDPrime
    "libASEP11.so",        // Athena
    "libaetpkss.so",       // SafeSign
    "libykcs11.so",        // YubiKey
    "opensc-pkcs11.so",
];
#[cfg(target_os = "linux")]
const DRIVER_DIRS: &[&str] = &[
    "/usr/local/lib",
    "/usr/lib",
    "/usr/lib64",
    "/usr/lib/x86_64-linux-gnu",
    "/usr/lib/aarch64-linux-gnu",
    "/usr/lib/bit4id",
    "/run/current-system/sw/lib",
];

#[cfg(windows)]
pub const DRIVERS: &[&str] = &[
    "bit4xpki.dll",
    "bit4ipki.dll",
    "bit4opki.dll",
    "CIEPKI.dll",
    "eTPKCS11.dll",
    "IDPrimePKCS1164.dll",
    "asepkcs.dll",
    "aetpkss1.dll",
    "libykcs11.dll",
    "opensc-pkcs11.dll",
];
#[cfg(windows)]
const DRIVER_DIRS: &[&str] = &[
    r"C:\Windows\System32",
    r"C:\Program Files\SafeNet\Authentication\SAC\x64",
    r"C:\Program Files\Gemalto\IDGo 800 PKCS#11",
    r"C:\Program Files\Yubico\Yubico PIV Tool\bin",
    r"C:\Program Files\OpenSC Project\OpenSC",
];

#[cfg(target_os = "macos")]
pub const DRIVERS: &[&str] = &[
    "libbit4xpki.dylib",
    "libbit4ipki.dylib",
    "libbit4opki.dylib",
    "libcie-pkcs11.dylib",
    "libeTPkcs11.dylib",
    "libIDPrimePKCS11.dylib",
    "libASEP11.dylib",
    "libaetpkss.dylib",
    "libykcs11.dylib",
    "opensc-pkcs11.so",
];
#[cfg(target_os = "macos")]
const DRIVER_DIRS: &[&str] = &[
    "/usr/local/lib",
    "/opt/homebrew/lib",
    "/Library/bit4id",
    "/Applications/PKIManager-bit4id.app/Contents/Resources/etc",
    "/Library/OpenSC/lib",
];

/// Where the Windows and macOS packages keep pkcs11-provider, from the app's own folder.
/// Elsewhere OpenSSL finds it, or `OPENSSL_MODULES` tells.
const BUNDLED_PROVIDER: &str = if cfg!(target_os = "macos") {
    "../Frameworks/ossl-modules"
} else {
    "ossl-modules"
};

/// A certificate on a card, and the driver that can use its key.
#[derive(Clone)]
pub struct Identity {
    pub cert: X509,
    chain: Vec<X509>,
    driver: PathBuf,
}

/// Installed drivers, after those listed in `RUSTSIGN_DRIVERS` (separated like `PATH`).
pub fn drivers() -> Vec<PathBuf> {
    let listed = std::env::var_os("RUSTSIGN_DRIVERS").unwrap_or_default();
    let mut found: Vec<PathBuf> = std::env::split_paths(&listed)
        .filter(|p| p.is_file())
        .collect();
    let downloaded = bit4id::driver_dir();
    let mut dirs: Vec<&Path> = DRIVER_DIRS.iter().map(Path::new).collect();
    dirs.push(&downloaded);
    found.extend(find_drivers(&dirs));
    found
}

/// Whether Bit4id's own driver is among the installed ones.
pub fn has_bit4id_driver() -> bool {
    drivers().iter().any(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().contains("bit4"))
    })
}

pub fn find_drivers(dirs: &[&Path]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for name in DRIVERS {
        for dir in dirs {
            for path in [dir.join(name), dir.join("pkcs11").join(name)] {
                // Resolves links, as /usr/lib64 is often /usr/lib.
                if let Ok(path) = path.canonicalize()
                    && !found.contains(&path)
                {
                    found.push(path);
                }
            }
        }
    }
    found
}

/// Certificates that can sign on every card the drivers can read, non-repudiation ones first.
/// Italian cards also carry a CNS login certificate, which must not be the default choice.
pub fn identities(drivers: &[PathBuf]) -> Vec<Identity> {
    let mut found: Vec<Identity> = Vec::new();
    for driver in drivers {
        // A driver that fails is one for some other card.
        let Ok(certs) = certificates(driver) else {
            continue;
        };
        let (ca, signing): (Vec<_>, Vec<_>) = certs
            .into_iter()
            .partition(|c| usage(c) & KU_KEY_CERT_SIGN != 0);
        for cert in signing {
            // Two drivers can read the same card.
            if !found.iter().any(|i| i.cert == cert) {
                found.push(Identity {
                    cert,
                    chain: ca.clone(),
                    driver: driver.clone(),
                });
            }
        }
    }
    found.sort_by_key(|i| !is_for_signatures(&i.cert));
    found
}

/// Whether the certificate is meant for signatures that bind its owner, not just for logging in.
pub fn is_for_signatures(cert: &X509) -> bool {
    usage(cert) & KU_NON_REPUDIATION != 0
}

fn usage(cert: &X509) -> u32 {
    match unsafe { ffi::X509_get_key_usage(cert.as_ptr()) } {
        u32::MAX => 0, // no key usage extension
        bits => bits,
    }
}

fn certificates(driver: &Path) -> Result<Vec<X509>> {
    let ders = with_driver(driver, None, || {
        read_all(|| {
            load(c"pkcs11:type=cert", STORE_INFO_CERT, |info| unsafe {
                let cert = OSSL_STORE_INFO_get1_CERT(info);
                (!cert.is_null()).then(|| X509::from_ptr(cert).to_der())
            })
        })
    })?;
    ders.into_iter()
        .map(|der| Ok(X509::from_der(&der?)?))
        .collect()
}

/// Reads again while nothing is found. Bit4id's driver gives wrong sizes for a certificate it has
/// not read yet, which spoils the whole listing, so it takes one try more than there are certificates.
// shortcut: reads up to 9 certificates per card, raise the limit for a card with more.
pub fn read_all<T>(mut read: impl FnMut() -> Result<Vec<T>>) -> Result<Vec<T>> {
    for _ in 1..10 {
        if let Ok(found) = read()
            && !found.is_empty()
        {
            return Ok(found);
        }
    }
    read()
}

/// Logs in with `pin` and runs `sign` with the private key, which never leaves the token.
// shortcut: the PIN is offered to every token the driver lists, select by token label once
// someone uses two tokens at the same time.
pub fn unlock<T>(
    identity: &Identity,
    pin: &str,
    sign: impl FnOnce(&Signer) -> Result<T>,
) -> Result<T> {
    with_driver(&identity.driver, Some(pin), || {
        let keys: Vec<PKey<Private>> =
            load(c"pkcs11:type=private", STORE_INFO_PKEY, |info| unsafe {
                let key = OSSL_STORE_INFO_get1_PKEY(info);
                (!key.is_null()).then(|| PKey::from_ptr(key))
            })
            .map_err(|e| {
                format!(
                    "{}\n\n{e}",
                    tr(
                        "Could not unlock the card. Check that it is inserted and the PIN is right."
                    )
                )
            })?;
        if keys.is_empty() {
            return Err(tr(
                "Could not unlock the card. Check that it is inserted and the PIN is right.",
            )
            .into());
        }
        // Parsed again so that they belong to this driver's context.
        let own = |c: &X509| -> Result<X509> { Ok(X509::from_der(&c.to_der()?)?) };
        let cert = own(&identity.cert)?;
        let public = cert.public_key()?;
        let key = keys.into_iter().find(|k| public.public_eq(k));
        ErrorStack::get(); // a mismatch leaves errors queued
        sign(&Signer {
            cert,
            key: key.ok_or(tr("The card has no private key for this certificate"))?,
            chain: identity.chain.iter().map(own).collect::<Result<_>>()?,
        })
    })
}

/// OpenSSL settings of its own for one driver, as a provider's driver cannot be changed later.
struct Context {
    own: *mut ffi::OSSL_LIB_CTX,
    previous: *mut ffi::OSSL_LIB_CTX,
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            OSSL_LIB_CTX_set0_default(self.previous);
            ffi::OSSL_LIB_CTX_free(self.own);
        }
    }
}

/// Runs `action` with the driver loaded. No OpenSSL object made inside may outlive it.
/// The PIN is a setting because keys for legal signatures want it again for each signature,
/// and pkcs11-provider forgets one given with the key's address by then.
fn with_driver<T>(
    driver: &Path,
    pin: Option<&str>,
    action: impl FnOnce() -> Result<T>,
) -> Result<T> {
    // Closing a driver ends it for the whole process, so only one use at a time.
    static BUSY: Mutex<()> = Mutex::new(());
    let _busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);

    let path = CString::new(driver.as_os_str().as_encoded_bytes())?;
    let pin = pin.map(CString::new).transpose()?;
    let bundled = std::env::current_exe()?.with_file_name(BUNDLED_PROVIDER);
    let bundled = CString::new(if bundled.is_dir() {
        bundled.as_os_str().as_encoded_bytes()
    } else {
        b""
    })?;
    let text = |key: &'static CStr, value: &CStr| OsslParam {
        key: key.as_ptr(),
        data_type: OSSL_PARAM_UTF8_STRING,
        data: value.as_ptr() as *mut c_void,
        data_size: value.to_bytes().len(),
        return_size: usize::MAX,
    };
    let mut params = vec![
        text(c"pkcs11-module-path", &path),
        // Otherwise it tries to log in when it finds no certificate.
        text(c"pkcs11-module-login-behavior", c"never"),
    ];
    params.extend(pin.as_ref().map(|p| text(c"pkcs11-module-token-pin", p)));
    params.push(OsslParam {
        key: ptr::null(),
        data_type: 0,
        data: ptr::null_mut(),
        data_size: 0,
        return_size: 0,
    });
    let _context = unsafe {
        // Fail instead of waiting for a PIN in a terminal nobody may be looking at.
        UI_set_default_method(UI_null());
        let own = ffi::OSSL_LIB_CTX_new();
        if own.is_null() {
            return Err(ErrorStack::get().into());
        }
        // Applies to this thread only.
        let context = Context {
            own,
            previous: OSSL_LIB_CTX_set0_default(own),
        };
        if !bundled.is_empty() {
            OSSL_PROVIDER_set_default_search_path(own, bundled.as_ptr());
        }
        if ffi::OSSL_PROVIDER_load(own, c"default".as_ptr()).is_null()
            || OSSL_PROVIDER_load_ex(own, c"pkcs11".as_ptr(), params.as_mut_ptr()).is_null()
        {
            return Err(tr_with("Could not load the card driver ({})", ErrorStack::get()).into());
        }
        context
    };
    action()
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
            return Err(tr_with("Could not read the card ({})", ErrorStack::get()).into());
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
