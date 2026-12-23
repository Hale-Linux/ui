#!/bin/bash
# Regenerates the font subsets embedded in hale-ui: fonts.sh INTER_DIR MONO_DIR SCHIBSTED_DIR OUT
# Needs pyftsubset (fonttools). Scripts outside the subset are drawn with the system's fonts.
set -euo pipefail
inter=$1 mono=$2 heading=$3 out=$4
ranges="U+0020-007E,U+00A0-017F,U+018F,U+0192,U+01A0-01A1,U+01AF-01B0,U+01CD-01DC,U+01E6-01E7,U+0218-021B"
ranges+=",U+0259,U+02C6-02C7,U+02D8-02DD,U+0300-0304,U+0306-030C,U+0323,U+0327-0328,U+1E80-1E85,U+1E9E,U+1EF2-1EF3"
ranges+=",U+2007-200B,U+2010-2015,U+2018-201E,U+2020-2022,U+2026,U+202F,U+2030,U+2032-2033,U+2039-203A,U+2044"
ranges+=",U+2070,U+2074-2079,U+2080-2089,U+20AC,U+20BA,U+2116,U+2122,U+2190-2193,U+21A9,U+21B5,U+21E7,U+2212"
ranges+=",U+2248,U+2260,U+2264-2265,U+221E,U+2318,U+232B,U+23CE,U+2713,U+25CF,U+FFFD"
subset() { # in out features
  pyftsubset "$1" --output-file="$2" --unicodes="$ranges" --layout-features="$3" --layout-scripts='*' \
    --no-hinting --desubroutinize --name-IDs='0,1,2,3,4,5,6,13,14' --notdef-outline --drop-tables+=DSIG
}
for w in Regular Medium SemiBold; do subset "$inter/Inter-$w.ttf" "$out/Inter-$w.ttf" kern,mark,mkmk,ccmp,locl,calt,case,tnum,zero; done
for w in Regular Bold; do subset "$mono/JetBrainsMono-$w.otf" "$out/JetBrainsMono-$w.otf" kern,mark,mkmk,ccmp,locl,zero; done
for w in Medium SemiBold; do subset "$heading/SchibstedGrotesk-$w.ttf" "$out/SchibstedGrotesk-$w.ttf" kern,mark,mkmk,ccmp,locl,liga,calt,tnum,case; done
ls -l "$out"
