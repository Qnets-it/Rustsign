#!/usr/bin/env bash
# Judges the signatures that the tests left in a folder with poppler, qpdf and openssl.
# Usage: ./check-samples.sh <folder>
set -euo pipefail
cd "$1"
for f in r0 r90 r180 r270 twice image compressed; do
    qpdf --check $f.pdf >/dev/null
    report=$(pdfsig -nocert $f.pdf)
    signatures=$(grep -c '^Signature #' <<<"$report")
    [ "$(grep -c 'Signature is Valid' <<<"$report")" = "$signatures" ]
    [ "$(grep -c 'ETSI.CAdES.detached' <<<"$report")" = "$signatures" ]
    echo "$f.pdf: $signatures valid"
done
grep -q 'Total document signed' <<<"$report"
openssl cms -verify -cades -binary -inform DER -in doc.p7m -CAfile cert.pem -purpose any -out /dev/null
