# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Rustsign is a GTK4/libadwaita desktop app that signs documents (PAdES for PDFs, CAdES `.p7m` for any file) with a smart card, USB token or `.p12` file. It runs on Linux, Windows and macOS.

## Commands

The Nix dev shell supplies the libraries and sets `OPENSSL_MODULES`, `RUSTSIGN_DRIVERS` and `SOFTHSM2_MODULE`. Run everything inside it:

```sh
nix develop -c cargo run --release
nix develop -c cargo test                     # quick tests only
nix develop -c cargo test stamp_stays_on_the_page   # a single test
nix develop -c cargo clippy --all-targets
nix develop -c cargo fmt
nix develop -c ./check.sh                     # everything
```

`check.sh` also runs the `#[ignore]`d tests, which need its setup (a SoftHSM token) and network access (the Bit4id download). `check-samples.sh` then validates the PDFs and `.p7m` that `write_samples` left in `target/samples`, using poppler, qpdf and openssl. Run it after any change to signature output. A new sample must be added to the list in `check-samples.sh`.

Windows is cross-compiled on Linux and tested in Wine:

```sh
docker run --rm -v "$PWD:/src" -w /src -e WORK=/work rust:1-trixie \
    sh -c 'packaging/windows/build.sh Rustsign.zip && packaging/windows/check.sh'
```

The AppImage is built by `packaging/appimage/build.sh` in the same image, and the macOS app by `packaging/macos/build.sh` on a Mac.

## Architecture

- `signer.rs` makes the CMS signature with OpenSSL. Both formats use it: `sign_enveloped` for CAdES, `sign_detached` for PAdES. It requires OpenSSL 3.5+, which is why the AppImage is built on Debian 13.
- `pades.rs` appends an incremental update to the PDF with placeholders for `/ByteRange` and `/Contents`, then patches them in the output bytes. The original bytes must never change, or earlier signatures break. Several stamps mean several successive signatures.
- `token.rs` reaches cards through OpenSSL's store API and pkcs11-provider, with hand-written FFI for what `openssl-sys` lacks. It tries every known PKCS#11 driver to see which can read the card.
- `reader.rs` talks to PC/SC directly, only to detect a card that is inserted but does not answer.
- `ui.rs` holds the whole interface: one `Ui` with widgets and a `RefCell<State>`. User actions go through `run`, which locks the window and shows errors in a dialog. Card access, signing and downloads run in `gio::spawn_blocking`. A timer looks for a card every 3 seconds until one is found.
- `bit4id.rs` downloads the closed Bit4id driver at the user's request (x86_64 Linux only). Its license forbids shipping it with the app.

### Constraints that are easy to break

- **PIN safety**: retrying a wrong PIN blocks the card. The PIN is cleared before signing and never stored, and `sign_each` stops using the key after the first `ErrorStack` error. Wrapping OpenSSL errors in another type inside that path defeats this check.
- **OpenSSL contexts**: `with_driver` creates a separate `OSSL_LIB_CTX` per use, on the current thread, behind a global mutex. No OpenSSL object made inside may outlive it, so certificates cross the boundary as DER.
- **Certificate choice**: Italian cards also carry a login (CNS) certificate. Non-repudiation certificates are sorted first so that it is not the default.
- **Stamp geometry**: `Placement` is in points from the top-left of the page *as displayed*. `stamp_rect` converts it for page rotation. The preview in `ui.rs` (`draw_stamp`) and the PDF output (`pades::appearance`) share the layout helpers in `pades.rs`, so change them together.
- **Stamps per document**: every open document has the same number of stamps, and never zero.

### Translations

User-visible texts go through `tr("…")` or `tr_with("… {}", value)` with a string literal. English is the key, and Italian and German are columns of `TEXTS` in `translate.rs`. `every_text_is_translated` scans the sources for missing entries. It lists the files by name, so add any new module that calls `tr`. Texts in the stamp may only use Western European letters.

### Platform differences

Driver names and folders, the PC/SC bindings and the location of the bundled pkcs11-provider are chosen with `cfg` in `token.rs` and `reader.rs`. `bundle.rs` (macOS) and `packaging/appimage/AppRun` (Linux) point GTK at the bundled files.

## CI and releases

Forgejo (`.forgejo/`) builds only the AppImage: each branch push replaces the `nightly` prerelease, and a `v*.*.*` tag publishes a release. GitHub (`.github/`) builds all systems on each push, tests Windows and macOS, and publishes only on tags.

To release, set `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, commit, then push the tag.

## Conventions

- Deliberate shortcuts are marked `// shortcut: <limit>, <when to upgrade>`.
