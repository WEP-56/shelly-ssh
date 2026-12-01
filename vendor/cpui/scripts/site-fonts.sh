#!/bin/sh
# Cuts the fonts the browser examples carry for Chinese, Arabic and Hebrew down to the characters
# those examples use, into assets/fonts/:
#   scripts/site-fonts.sh
# A browser has no system fonts, so every character an example shows must come with it. Run this
# after changing such text in the catalog, the gallery, the icon browser or the Chinese locale, then
# `scripts/web.sh site`. Needs python3 with fonttools (`pip install fonttools`) and curl.
set -eu
cd "$(dirname "$0")/.."
cache=target/site-fonts
out=assets/fonts
source=https://raw.githubusercontent.com/google/fonts/main/ofl
mkdir -p $cache

# What the examples say outside ASCII.
python3 - > $cache/characters.txt <<'PY'
files = [
    "crates/cpui/examples/common/catalog.rs",
    "crates/cpui/examples/common/gallery.rs",
    "crates/cpui/examples/common/icons.rs",
    "crates/cpui/src/locale.rs",
]
used = {c for name in files for c in open(name, encoding="utf-8").read() if ord(c) > 0x7F}
print("".join(sorted(used)))
PY

# Family directory, file there, and the name here. All are variable in weight, which CPUI
# follows for bold text.
subset() {
    [ -f "$cache/$2" ] || curl -fsSL -o "$cache/$2" "$source/$1/$(echo "$2" | sed 's/\[/%5B/; s/\]/%5D/')"
    [ -f "$out/$3-LICENSE.txt" ] || curl -fsSL -o "$out/$3-LICENSE.txt" "$source/$1/OFL.txt"
    # The width axis, where there is one, is left at normal.
    python3 -m fontTools.varLib.instancer -q "$cache/$2" wdth=100 -o "$cache/$3.ttf" 2>/dev/null \
        || cp "$cache/$2" "$cache/$3.ttf"
    python3 -m fontTools.subset "$cache/$3.ttf" --text-file=$cache/characters.txt \
        --layout-features='*' --output-file="$out/$3-Subset.ttf"
}
subset notosanssc 'NotoSansSC[wght].ttf' NotoSansSC
subset notosansarabic 'NotoSansArabic[wdth,wght].ttf' NotoSansArabic
subset notosanshebrew 'NotoSansHebrew[wdth,wght].ttf' NotoSansHebrew
ls -l $out
