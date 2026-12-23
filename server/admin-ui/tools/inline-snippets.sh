#!/usr/bin/env bash
# Setzt die von wasm-bindgen erzeugten JS-Snippets (inline_js) in dist/admin.js ein
# und entfernt danach dist/snippets. Aufruf: tools/inline-snippets.sh <dist-dir>
set -euo pipefail

if [ "$#" -ne 1 ]; then
    echo "Aufruf: $0 <dist-dir>" >&2
    exit 2
fi

DIST="$1"
ADMIN="$DIST/admin.js"
if [ ! -f "$ADMIN" ]; then
    echo "Fehler: $ADMIN nicht gefunden." >&2
    exit 1
fi

TMP="$DIST/admin.js.inline-tmp"
trap 'rm -f "$TMP"' EXIT

awk -v dist="$DIST" '
function fehler(msg) {
    print "inline-snippets: " msg > "/dev/stderr"
    exit 1
}
function trim(s) {
    sub(/^[ \t\r]+/, "", s)
    sub(/[ \t\r]+$/, "", s)
    return s
}
function extract_path(after, line,   quote, restpath, qend, rawpath) {
    quote = substr(after, 1, 1)
    if (quote != sq && quote != "\"") fehler("Import nicht lesbar: " line)
    restpath = substr(after, 2)
    qend = index(restpath, quote)
    if (qend == 0) fehler("Import nicht lesbar: " line)
    rawpath = substr(restpath, 1, qend - 1)
    return rawpath
}
# Snippet-Inhalt einmal in admin.js ausgeben, Exportnamen fuer Namespace-Importe merken.
function load_snippet(rel, file,   r, sl, t, exps, name) {
    if (rel in seen) return
    seen[rel] = 1
    snippet_count++
    # Mehrere Snippet-Dateien landen im selben Modul-Scope; gleichnamige Top-Level-Namen
    # waeren erst beim Laden im Browser ein SyntaxError. Darum hier abbrechen.
    if (snippet_count > 1) fehler("Mehr als eine Snippet-Datei importiert (" rel "); inline-snippets unterstuetzt nur eine.")
    exps = ""
    r = (getline sl < file)
    if (r < 0) fehler("Snippet-Datei fehlt: " file)
    while (r > 0) {
        t = sl
        if (t ~ /^[ \t]*export[ \t]+/) {
            sub(/^[ \t]*export[ \t]+/, "", t)
            sub(/^async[ \t]+/, "", t)
            if (t ~ /^(function|const|class)[ \t]+[A-Za-z_$][A-Za-z0-9_$]*([^A-Za-z0-9_$]|$)/) {
                sub(/^[A-Za-z]+[ \t]+/, "", t)
                match(t, /^[A-Za-z_$][A-Za-z0-9_$]*/)
                name = substr(t, RSTART, RLENGTH)
                if (name in exp_seen) fehler("Exportname doppelt: " name)
                exp_seen[name] = 1
                exps = exps (exps == "" ? "" : ", ") name
            }
        }
        if (sl ~ /^[ \t]*export[ \t]+((async[ \t]+)?function|const|class)([^A-Za-z0-9_$]|$)/) {
            sub(/^[ \t]*export[ \t]+/, "", sl)
        }
        print sl
        r = (getline sl < file)
    }
    close(file)
    exports[rel] = exps
}
BEGIN {
    sq = sprintf("%c", 39)
    snippet_count = 0
}
{
    line = $0
    if (line ~ /^[ \t]*import[ \t]+\{[^}]*\}[ \t]+from[ \t]+/) {
        # import { a, b as c } from "./snippets/..."
        rest = line
        sub(/^[ \t]*import[ \t]+\{/, "", rest)
        rbrace = index(rest, "}")
        names = substr(rest, 1, rbrace - 1)
        after = substr(rest, rbrace + 1)
        sub(/^[ \t]+/, "", after)
        sub(/^from[ \t]+/, "", after)
        rawpath = extract_path(after, line)
        if (rawpath !~ /^\.\/snippets\//) {
            print line
            next
        }
        rel = substr(rawpath, 3)
        load_snippet(rel, dist "/" rel)
        # Aliase (x as y) als const anlegen.
        n = split(names, parts, ",")
        for (i = 1; i <= n; i++) {
            p = trim(parts[i])
            if (p == "") fehler("Leerer Importname in: " line)
            if (match(p, /[ \t]+as[ \t]+/)) {
                from = trim(substr(p, 1, RSTART - 1))
                to = trim(substr(p, RSTART + RLENGTH))
                if (from == "" || to == "") fehler("Alias nicht lesbar: " p)
                print "const " to " = " from ";"
            }
        }
        next
    }
    if (line ~ /^[ \t]*import[ \t]+\*[ \t]+as[ \t]+[A-Za-z_$][A-Za-z0-9_$]*[ \t]+from[ \t]+/) {
        # import * as importN from "./snippets/..." -> Namespace-Objekt
        rest = line
        sub(/^[ \t]*import[ \t]+\*[ \t]+as[ \t]+/, "", rest)
        match(rest, /^[A-Za-z_$][A-Za-z0-9_$]*/)
        ns = substr(rest, 1, RLENGTH)
        rest = substr(rest, RLENGTH + 1)
        sub(/^[ \t]+from[ \t]+/, "", rest)
        rawpath = extract_path(rest, line)
        if (rawpath !~ /^\.\/snippets\//) {
            print line
            next
        }
        rel = substr(rawpath, 3)
        load_snippet(rel, dist "/" rel)
        if (exports[rel] == "") {
            print "const " ns " = {};"
        } else {
            print "const " ns " = { " exports[rel] " };"
        }
        next
    }
    if (line ~ /^[ \t]*"\.\/snippets\/[^"]*"[ \t]*:/) {
        # Import-Tabelle: Schluessel enthaelt den Snippet-Pfad, ohne Literal "snippets/"
        match(line, /"\.\/snippets\/[^"]*"/)
        key = substr(line, RSTART + 1, RLENGTH - 2)
        idx = index(key, "snippets/")
        part1 = substr(key, 1, idx + 2)
        part2 = substr(key, idx + 3)
        newkey = "[\"" part1 "\" + \"" part2 "\"]"
        print substr(line, 1, RSTART - 1) newkey substr(line, RSTART + RLENGTH)
        next
    }
    print line
}
' "$ADMIN" > "$TMP"

if grep -q 'snippets/' "$TMP"; then
    echo "Fehler: admin.js enthaelt nach dem Einsetzen noch 'snippets/'." >&2
    exit 1
fi

mv "$TMP" "$ADMIN"
rm -rf "$DIST/snippets"
trap - EXIT

if grep -q 'snippets/' "$ADMIN"; then
    echo "Fehler: admin.js enthaelt noch 'snippets/'." >&2
    exit 1
fi
