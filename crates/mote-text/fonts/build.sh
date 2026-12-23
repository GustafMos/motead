#!/bin/sh
# Rebuilds the embedded fonts from Inter 4.0, JetBrains Mono 2.304 and DejaVu Sans 2.37.
# Needs `pip install fonttools`. Usage: build.sh INTER_DIR JETBRAINS_DIR DEJAVU_DIR
set -e
cd "$(dirname "$0")"
TEXT="U+0020-007E,U+00A0-017F,U+0192,U+0218-021B,U+02C6-02DD,U+0300-0304,U+0306-030C,U+0327-0328,U+0370-03FF,U+0400-045F,U+0490-0493,U+04D8-04D9,U+1E80-1E85,U+1E9E,U+2010-2015,U+2018-2022,U+2026,U+2030-2033,U+2039-203A,U+2044,U+2070-2079,U+2080-2089,U+20AC,U+20BD,U+20B4,U+2116,U+2122,U+2126,U+215B-215E,U+2190-2199,U+2202-222B,U+2248,U+2260,U+2264-2265,U+25A0-25FF,U+2605-2606,U+2713,U+2717,U+FFFD"
NAMES="--name-IDs=0,1,2,3,4,5,6,13,14,16,17"
for w in Regular Italic SemiBold Bold BoldItalic; do
  pyftsubset "$1/Inter-$w.otf" --unicodes=$TEXT --layout-features=kern,mark,mkmk,ccmp,locl,tnum --no-hinting --desubroutinize $NAMES --output-file=Inter-$w.otf
done
for w in Regular Bold; do
  pyftsubset "$2/JetBrainsMono-$w.ttf" --unicodes=$TEXT,U+2500-259F --layout-features=mark,mkmk,ccmp,locl --no-hinting $NAMES --output-file=JetBrainsMono-$w.ttf
done
pyftsubset "$3/DejaVuSans.ttf" --unicodes=U+2000-2BFF,U+3000-3003 --layout-features= --no-hinting --output-file=MoteSymbols.ttf
python3 - <<'PY'
from fontTools.ttLib import TTFont
f = TTFont("MoteSymbols.ttf")
for n in f["name"].names:
    if n.nameID in (1, 3, 4, 16): n.string = "Mote Symbols"
    if n.nameID == 6: n.string = "MoteSymbols"
f.save("MoteSymbols.ttf")
PY
