//! Downloads Bit4id's own card driver, the only one that makes legal signatures with its cards.
//! It is "All rights reserved", so each user gets it from Bit4id and we never ship it.
use crate::{signer::Result, translate::tr};
use gtk4::glib;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

// The link always serves the latest version. These describe 1.4.11.836: once Bit4id replaces it
// the download fails its check, and all of them need updating (and the hash in flake.nix).
const URL: &str = "https://cdn.bit4id.com/es/soporte/downloads/middleware/Bit4id_Middleware.zip";
/// Where the compressed .deb starts in the zip. The driver is at its start, so 2 MB do instead of 222.
const DEB_IN_ZIP: u64 = 126_436_032;
const DATA_IN_DEB: u64 = 2742;
/// The start of the .deb's data.tar, up to the last file of the driver.
const DRIVER_SIZE: u64 = 2_222_080;
const DRIVER_SHA256: &str = "a81d9859145113cd243849c308abe7421b58571338de22d88f4afccadc1b7432";

fn folder() -> PathBuf {
    glib::user_data_dir().join("opentruesign/bit4id")
}

/// The folder with the downloaded driver, if there is one.
pub fn driver_dir() -> PathBuf {
    folder().join("usr/lib/bit4id")
}

/// Whether the driver exists for this kind of computer.
pub const AVAILABLE: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));

pub fn download() -> Result<()> {
    install(&folder())
}

pub fn install(folder: &Path) -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .tls_config(
            // OpenSSL, which the app has anyway.
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .build(),
        )
        .build()
        .into();
    let response = agent
        .get(URL)
        .header("Range", format!("bytes={DEB_IN_ZIP}-"))
        .call()?;
    let tar = driver_tar(response.into_body().into_reader())
        .ok()
        .filter(|tar| hex(&openssl::sha::sha256(tar)) == DRIVER_SHA256)
        .ok_or(tr("Bit4id's download was interrupted, or has changed. Try again, or install the driver from Bit4id's website"))?;

    // Moved into place whole, so that a half-written driver is never loaded.
    let partial = folder.with_extension("partial");
    let _ = fs::remove_dir_all(&partial); // left by an interrupted try
    fs::create_dir_all(&partial)?;
    tar::Archive::new(tar.as_slice()).unpack(&partial)?;
    let _ = fs::remove_dir_all(folder);
    fs::rename(partial, folder)?;
    Ok(())
}

/// Reads only as much of the zip as it needs.
fn driver_tar(zip: impl Read) -> io::Result<Vec<u8>> {
    let mut deb = flate2::read::DeflateDecoder::new(zip);
    io::copy(&mut deb.by_ref().take(DATA_IN_DEB), &mut io::sink())?;
    let mut tar = vec![];
    lzma_rust2::XzReader::new(deb, false)
        .take(DRIVER_SIZE)
        .read_to_end(&mut tar)?;
    Ok(tar)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
