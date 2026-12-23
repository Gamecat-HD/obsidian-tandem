#!/usr/bin/env bash
# Baut die Tandem-Admin-Oberfläche (Lumivy/WASM) nach dist/.
# Pfade sind relativ zu diesem Skript (Aufruf aus beliebigem Verzeichnis ok).
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

# Voraussetzungen früh prüfen, statt erst nach dem Build abzubrechen.
if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "Fehler: wasm-bindgen nicht gefunden." >&2
    echo "Installieren mit: cargo install wasm-bindgen-cli --version 0.2.130" >&2
    exit 1
fi
wb_version="$(wasm-bindgen --version)"
wb_version="${wb_version##* }"
if [ "$wb_version" != "0.2.130" ]; then
    echo "Fehler: wasm-bindgen Version '$wb_version' gefunden, benötigt wird 0.2.130." >&2
    echo "Installieren mit: cargo install wasm-bindgen-cli --version 0.2.130" >&2
    exit 1
fi

fehlend=()
[ -f index.html ] || fehlend+=(index.html)
[ -f boot.js ] || fehlend+=(boot.js)
if [ "${#fehlend[@]}" -ne 0 ]; then
    echo "Fehler: Datei(en) fehlen im Crate-Verzeichnis: ${fehlend[*]}" >&2
    echo "index.html und boot.js werden separat erstellt und müssen neben build.sh liegen." >&2
    exit 1
fi

mkdir -p dist

echo "==> cargo build (wasm32, release)"
cargo build --lib --release --target wasm32-unknown-unknown

echo "==> wasm-bindgen"
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir dist --out-name admin target/wasm32-unknown-unknown/release/tandem_admin_ui.wasm

echo "==> JS-Snippets einsetzen"
bash tools/inline-snippets.sh dist

echo "==> Syntaxprüfung admin.js (optional)"
if command -v node >/dev/null 2>&1; then
    if ! node --input-type=module --check < dist/admin.js; then
        echo "Fehler: dist/admin.js hat Syntaxfehler." >&2
        exit 1
    fi
else
    echo "node nicht vorhanden, Syntaxprüfung wird übersprungen."
fi

echo "==> wasm-opt (optional)"
if command -v wasm-opt >/dev/null 2>&1; then
    wasm-opt -Oz dist/admin_bg.wasm -o dist/admin_bg.wasm.tmp
    mv dist/admin_bg.wasm.tmp dist/admin_bg.wasm
else
    echo "wasm-opt nicht vorhanden, Optimierung wird übersprungen."
fi

echo "==> CSS zusammenstellen"
: > dist/app.css
for css in styles/*.css; do
    [ -e "$css" ] || continue
    cat -- "$css" >> dist/app.css
done

cp index.html boot.js dist/

# Nur Info: gzip-Größe der WASM-Datei ausgeben, falls gzip vorhanden ist.
if command -v gzip >/dev/null 2>&1; then
    gzip_groesse="$(gzip -c dist/admin_bg.wasm | wc -c | tr -d ' ')"
    echo "gzip-Größe von dist/admin_bg.wasm: ${gzip_groesse} Bytes (nur Info)"
fi

echo "Fertig. Ergebnis in dist/:"
ls -lh dist
