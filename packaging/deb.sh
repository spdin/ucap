#!/usr/bin/env bash
# Builds ucap_VERSION_amd64.deb in the current folder: packaging/deb.sh VERSION MODELS_DIR
# The helper must be built first: (cd helper && cargo build --release)
set -euo pipefail
version="$1"
models="$2"
repo="$(cd "$(dirname "$0")/.." && pwd)"
root="$(mktemp -d)"
chmod 755 "$root"
ext="$root/usr/share/gnome-shell/extensions/ucap@spdin"
lib="$root/usr/lib/ucap"
doc="$root/usr/share/doc/ucap"

install -Dm755 "$repo/helper/target/release/ucap-helper" "$lib/bin/ucap-helper"
install -Dm644 -t "$lib/models" "$models"/{id-ms.tzf,en-ru-uk.tzf,silero_vad.onnx}
install -Dm644 -t "$ext" "$repo"/extension/{metadata.json,extension.js,dictation.js,stylesheet.css}
install -Dm644 -t "$ext/schemas" "$repo"/extension/schemas/*.xml
glib-compile-schemas --strict "$ext/schemas"
chmod 644 "$ext/schemas/gschemas.compiled"

# the extension looks for "ucap" in the data folders
ln -s ../lib/ucap "$root/usr/share/ucap"

install -Dm644 "$repo/LICENSE" "$doc/copyright"
install -Dm644 "$repo/helper/vendor/tinyasr/LICENSE" "$doc/LICENSE-TinyASR"

mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: ucap
Version: $version
Architecture: amd64
Section: gnome
Priority: optional
Maintainer: spdin <6064772+spdin@users.noreply.github.com>
Homepage: https://github.com/spdin/ucap
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: gnome-shell (>= 46~), gnome-shell (<< 47~), pipewire-bin, libc6 (>= 2.39)
Description: Dictation for the GNOME top bar
 Click the microphone, talk, copy the text. Speech is recognized on your
 computer with TinyASR, in Indonesian with English words mixed in, or in
 English. Nothing runs in the background while the panel is closed.
CONTROL
cat > "$root/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
if [ "$1" = configure ] && [ -z "$2" ]; then
    echo "Ucap: log out and back in, then run: gnome-extensions enable ucap@spdin"
fi
POSTINST
chmod 755 "$root/DEBIAN/postinst"

dpkg-deb --root-owner-group --build "$root" "ucap_${version}_amd64.deb"
rm -r "${root:?}"
