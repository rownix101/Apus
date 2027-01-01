#!/bin/sh
# Requires librsvg and ImageMagick.
set -eu
cd "$(dirname "$0")"
for size in 16 24 32 48 64 128 256 512; do
    case "$size" in
        16|24) source_svg="apus-$size.svg" ;;
        *) source_svg=apus.svg ;;
    esac
    rsvg-convert -w "$size" -o "apus-$size.png" "$source_svg"
done
# winit expects straight RGBA pixels.
magick apus-64.png -depth 8 RGBA:apus-64.rgba
