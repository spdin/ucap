#!/usr/bin/env bash
# Builds the helper, downloads the models, installs the GNOME extension. No sudo.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$data/ucap"
uuid="ucap@spdin"
ext="$data/gnome-shell/extensions/$uuid"

command -v cargo >/dev/null || { echo "Rust is missing. Install it from https://rustup.rs" >&2; exit 1; }
command -v pw-record >/dev/null || { echo "pw-record is missing: sudo apt install pipewire-bin" >&2; exit 1; }

(cd helper && cargo build --release --locked)
mkdir -p "$app/bin"
install -m 755 helper/target/release/ucap-helper "$app/bin/"

./models.sh "$app/models"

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
