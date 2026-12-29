# OpenTrueSign

Signs documents with a smart card, USB token or `.p12` file.

- **PAdES**: a PDF with a visible "Signed digitally by" stamp
- **CAdES**: any file, saved as `.p7m`

## Run

```sh
nix develop -c cargo run --release
```

Insert your card and your name appears: the app finds the card's driver by itself.
It knows OpenSC and the common makers' drivers in the usual system folders (see `src/token.rs`).
For a driver somewhere else, set `OPENTRUESIGN_DRIVERS=/path/to/driver.so`.

### Bit4id cards and tokens need Bit4id's driver

Legally valid signatures (*firma digitale*) with these cards need the maker's own driver.
It is closed source and we cannot distribute it, so install it yourself:

- **Debian, Ubuntu, Fedora**: the `.deb` or `.rpm` inside
  [Bit4id_Middleware.zip](https://cdn.bit4id.com/es/soporte/downloads/middleware/Bit4id_Middleware.zip)
- **Arch**: [`bit4id-xpki`](https://aur.archlinux.org/packages/bit4id-xpki) from the AUR
- **`nix develop`** on x86_64: nothing to do, it downloads the driver from Bit4id

Without it, `nix develop` can still sign with the card's login certificate, which is not a legal signature.
That uses an OpenSC with [unmerged support for Bit4id cards](https://github.com/OpenSC/OpenSC/pull/4025).

## Release

Every push to a branch builds the AppImage and replaces the `nightly` prerelease.
Pushing a tag like `v1.2.3` publishes it as a release instead (`.forgejo/workflows/release.yml`).
It runs on x86_64 systems from 2025 on (glibc 2.41: Debian 13, Ubuntu 25.04, Fedora 42).
Reading cards needs `pcscd` and the card's driver, such as OpenSC, installed on the system.
Bit4id cards need Bit4id's driver, see above.

## Test

```sh
nix develop -c ./check.sh
```

This also checks the signatures with poppler, qpdf and openssl, and signs with a software smart card.

## Not supported yet

- Timestamps and long-term signatures (only the basic B-B level)
- Verifying signatures, and EU trusted lists
