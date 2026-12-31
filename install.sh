#!/usr/bin/env bash
# Builds the helper, downloads the models, installs the GNOME extension. No sudo.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$data/ucap"
uuid="ucap@spdin"
ext="$data/gnome-shell/extensions/$uuid"
base="https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models"

command -v cargo >/dev/null || { echo "Rust is missing. Install it from https://rustup.rs" >&2; exit 1; }
command -v pw-record >/dev/null || { echo "pw-record is missing: sudo apt install pipewire-bin" >&2; exit 1; }

(cd helper && cargo build --release --locked)
mkdir -p "$app/bin" "$app/models"
install -m 755 helper/target/release/ucap-helper "$app/bin/"

fetch() { # name, sha256 of the .gz
    [ -s "$app/models/$1" ] && return
    local tmp
    tmp="$(mktemp -d)"
    curl -fL --progress-bar "$base/$1.gz" -o "$tmp/$1.gz"
    echo "$2  $tmp/$1.gz" | sha256sum -c --quiet
    gunzip "$tmp/$1.gz"
    mv "$tmp/$1" "$app/models/$1"
    rmdir "$tmp"
}
fetch id-ms.tzf 5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac
fetch en-ru-uk.tzf 5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53
fetch silero_vad.onnx 4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13

mkdir -p "$ext/schemas"
cp extension/{metadata.json,extension.js,dictation.js,stylesheet.css} "$ext/"
cp extension/schemas/*.xml "$ext/schemas/"
glib-compile-schemas --strict "$ext/schemas"

# the running shell does not know a new extension yet, so enable it through its settings
python3 - "$uuid" <<'PY'
import ast, subprocess, sys

def change(key, edit):
    raw = subprocess.check_output(["gsettings", "get", "org.gnome.shell", key], text=True).strip().removeprefix("@as ")
    old = ast.literal_eval(raw)
    new = edit(old)
    if new != old:
        subprocess.check_call(["gsettings", "set", "org.gnome.shell", key, str(new)])

uuid = sys.argv[1]
change("enabled-extensions", lambda l: l if uuid in l else l + [uuid])
change("disabled-extensions", lambda l: [x for x in l if x != uuid])
PY
echo "Installed in $ext"
echo "Log out and back in to see the icon, or run ./try.sh to try it in a window."
