#!/usr/bin/env bash
# Builds all packages into dist/: .deb, .rpm, .AppImage and a plain .tar.gz.
# Used by the Release workflow; works locally too:
#   cargo install --locked cargo-deb cargo-generate-rpm
#   scripts/package-linux.sh            # the AppImage needs appimagetool (or $APPIMAGETOOL)
# NO_BUILD=1 packages the existing target/release/reseed.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
APP=com.burningstack.Reseed

[[ -n "${NO_BUILD:-}" ]] || cargo build --release --locked -p reseed
mkdir -p dist
cargo deb -p reseed --no-build -o dist/
cargo generate-rpm -p crates/reseed-app -o dist/

STAGE="target/tarball/reseed-$VERSION"
rm -rf target/tarball && mkdir -p "$STAGE"
cp target/release/reseed LICENSE README.md assets/icons/reseed.svg "packaging/linux/$APP.desktop" "$STAGE/"
tar -C target/tarball -czf "dist/Reseed-$VERSION-linux-x86_64.tar.gz" "reseed-$VERSION"

APPDIR=target/appimage/Reseed.AppDir
rm -rf target/appimage && mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/"{applications,metainfo}
install -m755 target/release/reseed "$APPDIR/usr/bin/reseed"
install -m644 "packaging/linux/$APP.desktop" "$APPDIR/usr/share/applications/"
install -m644 "packaging/linux/$APP.metainfo.xml" "$APPDIR/usr/share/metainfo/"
for s in 16 24 32 48 64 128 256 512; do
  install -Dm644 "assets/icons/png/$s.png" "$APPDIR/usr/share/icons/hicolor/${s}x${s}/apps/$APP.png"
done
install -Dm644 assets/icons/reseed.svg "$APPDIR/usr/share/icons/hicolor/scalable/apps/$APP.svg"
# appimagetool wants the desktop file and icon at the top level, and an AppRun entry point.
cp "packaging/linux/$APP.desktop" "$APPDIR/"
cp assets/icons/png/256.png "$APPDIR/$APP.png"
ln -s "$APP.png" "$APPDIR/.DirIcon"
ln -s usr/bin/reseed "$APPDIR/AppRun"

TOOL="${APPIMAGETOOL:-appimagetool}"
if ! command -v "$TOOL" >/dev/null; then
  echo "appimagetool not found, skipping the AppImage" >&2
  # In CI a missing AppImage is an error, locally it is fine to skip.
  [[ -z "${CI:-}" ]] || exit 1
else
  # The update information says where to get new versions. AppImage update tools use it,
  # and Reseed itself when it restores a Reseed AppImage. Needs zsyncmake for the .zsync file.
  OUT="$PWD/dist/Reseed-$VERSION-x86_64.AppImage"
  TOOL="$(command -v "$TOOL")"
  (cd dist && ARCH=x86_64 "$TOOL" --no-appstream \
    --updateinformation "gh-releases-zsync|densbornp|Reseed|latest|Reseed-*-x86_64.AppImage.zsync" \
    "../$APPDIR" "$OUT")
fi
ls -l dist/
