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

## Test

```sh
nix develop -c ./check.sh
```

This also checks the signatures with poppler, qpdf and openssl, and signs with a software smart card.

## Not supported yet

- Timestamps and long-term signatures (only the basic B-B level)
- Verifying signatures, and EU trusted lists
