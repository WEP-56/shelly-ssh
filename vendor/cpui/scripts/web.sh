#!/bin/sh
# Builds for the browser:
#   scripts/web.sh hello   # an example, into target/web/hello/ (index.html, JS glue, .wasm)
#   python3 -m http.server -d target/web/hello 8000   # then open http://localhost:8000/
#   scripts/web.sh site    # the site's live examples and their license notices, into
#                          # ../cpui-frontend/public/live/
# The site is its own repository, expected beside this one; `CPUI_SITE` names another place.
# Needs `rustup target add wasm32-unknown-unknown` and `wasm-bindgen` of the version in Cargo.lock
# (`cargo install wasm-bindgen-cli --version <version>`). Runs `wasm-opt` (binaryen) if installed.
# An example must list its fonts as `FontSpec::Bytes`: a browser has no system fonts.
set -eu
cd "$(dirname "$0")/.."
name=${1:?usage: scripts/web.sh <example>|site}
# `cargo install` puts wasm-bindgen here, which may not be on PATH.
PATH=$PATH:${CARGO_HOME:-$HOME/.cargo}/bin
built=target/wasm32-unknown-unknown/release

if [ "$name" = site ]; then
    site=${CPUI_SITE:-../cpui-frontend}
    [ -d "$site/public" ] || { echo "no site at $site: set CPUI_SITE" >&2; exit 1; }
    out=$site/public/live
    name=cpui_site
    cargo build --release --target wasm32-unknown-unknown -p cpui-site-live
    wasm=$built/$name.wasm
else
    site=
    out=target/web/$name
    cargo build --release --target wasm32-unknown-unknown -p cpui --example "$name"
    wasm=$built/examples/$name.wasm
fi
rm -rf "$out"
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name "$name" "$wasm"
if command -v wasm-opt >/dev/null; then
    # The features rustc enables for this target; wasm-opt rejects them unless told.
    wasm-opt -O3 --enable-bulk-memory --enable-sign-ext --enable-mutable-globals \
        --enable-nontrapping-float-to-int --enable-multivalue --enable-reference-types \
        "$out/${name}_bg.wasm" -o "$out/${name}_bg.wasm"
else
    echo "wasm-opt not found: the .wasm is not optimized further" >&2
fi
if [ -z "$site" ]; then
    sed "s/__EXAMPLE__/$name/g" scripts/web.html > "$out/index.html"
else
    # The module carries third-party crates and fonts whose licenses require their notices.
    # Needs `cargo install --locked cargo-about --features cli`.
    licenses=$out/THIRD-PARTY-LICENSES.html
    cargo about generate -m tools/site-live/Cargo.toml --target wasm32-unknown-unknown \
        scripts/about.hbs > "$licenses"
    fonts=$(mktemp)
    for file in assets/fonts/*-LICENSE.txt; do
        printf '<pre>' >> "$fonts"
        sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' "$file" >> "$fonts"
        printf '</pre>\n' >> "$fonts"
    done
    sed -e "/<!-- fonts -->/r $fonts" -e '/<!-- fonts -->/d' "$licenses" > "$licenses.tmp"
    mv "$licenses.tmp" "$licenses"
    rm "$fonts"
fi
ls -l "$out"
