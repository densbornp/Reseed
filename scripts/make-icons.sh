#!/usr/bin/env bash
# Renders assets/icons/reseed.svg into the PNG sizes that are committed next to it.
# Needs ImageMagick with librsvg.
set -euo pipefail
cd "$(dirname "$0")/../assets/icons"
mkdir -p png
for s in 16 24 32 48 64 128 256 512; do
  magick -background none -density 384 reseed.svg -resize "${s}x${s}" -strip -depth 8 \
    -define png:compression-level=9 "PNG32:png/${s}.png"
done
