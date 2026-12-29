# OpenTrueSign

Signs documents with a smart card, USB token or `.p12` file.

- **PAdES**: a PDF with a visible "Signed digitally by" stamp
- **CAdES**: any file, saved as `.p7m`

## Run

```sh
nix develop -c cargo run --release
```

For a card, choose the PKCS#11 driver (`.so`) from its vendor.

## Test

```sh
nix develop -c ./check.sh
```

This also checks the signatures with poppler, qpdf and openssl, and signs with a software smart card.

## Not supported yet

- Timestamps and long-term signatures (only the basic B-B level)
- Verifying signatures, and EU trusted lists
