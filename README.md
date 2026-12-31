<div align="center">

<img src="packaging/appimage/network.qnets.Rustsign.svg" width="112" alt="">

# Rustsign

**Sign documents with a smart card, USB token or `.p12` file.**

[Download](#download) · [Cards and drivers](#cards-and-drivers) · [Development](#development)

<img src="docs/screenshot.png" width="820" alt="Rustsign showing a rental agreement, with the signature stamp placed on the page and the signer's name read from the card">

</div>

## Features

- 🪪 **Finds your card by itself**: insert it and your name appears
- 🖋️ **Visible signatures**: drag the "Signed digitally by" stamp into place, and its corner to resize it
- 📑 **Several signatures at once**, on any pages, with the PIN typed once
- 🖼️ **Your own image** in the stamp, such as a logo or a handwritten signature
- 📎 **Signs any file**, not only PDFs
- 🌍 **In your language**: English, Italian or German, like your system
- 📚 **Signs many at once**: open several files, enter the PIN once, and choose a folder for the signed copies
- 🔑 **No card?** Use a `.p12` certificate file

| Format | Works on | You get |
| --- | --- | --- |
| **PAdES** | PDF | a signed PDF with a visible stamp |
| **CAdES** | any file | a `.p7m` with the original inside |

## Download

Get the AppImage from the [releases page](https://git.qnets.network/Qnets-FOSS/Rustsign/releases), then:

```sh
chmod +x Rustsign-*-x86_64.AppImage
./Rustsign-*-x86_64.AppImage
```

It runs on x86_64 systems from 2025 on (glibc 2.41: Debian 13, Ubuntu 25.04, Fedora 42).
Reading cards needs `pcscd` and the card's driver, such as OpenSC, installed on the system.

Or run it from source with [Nix](https://nixos.org):

```sh
nix develop -c cargo run --release
```

## Cards and drivers

The app knows OpenSC and the common makers' drivers in the usual system folders (see [`src/token.rs`](src/token.rs)).
For a driver somewhere else, set `RUSTSIGN_DRIVERS=/path/to/driver.so`.

### Bit4id

> [!IMPORTANT]
> Legally valid signatures (*firma digitale*) with Bit4id cards and tokens need Bit4id's own driver.
> It is closed source and we cannot distribute it. On x86_64, the app offers to download it from Bit4id for you
> the first time it starts.

To install it for the whole system instead:

| System | How to install |
| --- | --- |
| **Debian, Ubuntu, Fedora** | the `.deb` or `.rpm` inside [Bit4id_Middleware.zip](https://cdn.bit4id.com/es/soporte/downloads/middleware/Bit4id_Middleware.zip) |
| **Arch** | [`bit4id-xpki`](https://aur.archlinux.org/packages/bit4id-xpki) from the AUR |
| **`nix develop`** on x86_64 | nothing to do, it downloads the driver from Bit4id |

Without it, `nix develop` can still sign with the card's login certificate, which is **not** a legal signature.
That uses an OpenSC with [unmerged support for Bit4id cards](https://github.com/OpenSC/OpenSC/pull/4025).

## Not supported yet

- [ ] Timestamps and long-term signatures (only the basic B-B level)
- [ ] Verifying signatures, and EU trusted lists

## Development

### Test

```sh
nix develop -c ./check.sh
```

This also checks the signatures with poppler, qpdf and openssl, and signs with a software smart card.

### Release

| Push | Publishes |
| --- | --- |
| any branch | an AppImage that replaces the `nightly` prerelease, on Forgejo only |
| a tag like `v1.2.3` | an AppImage as a release, on Forgejo and on GitHub |

They are built by [`.forgejo/workflows/release.yml`](.forgejo/workflows/release.yml)
and [`.github/workflows/release.yml`](.github/workflows/release.yml). Each runs when the tag reaches its own server.

To release, set `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, commit, then:

```sh
git tag v1.2.3
git push origin main v1.2.3
```

### Translate

The texts are in [`src/translate.rs`](src/translate.rs), one column per language.

## License

[MIT](LICENSE)
