#!/usr/bin/env bash
# Downloads the models into a folder and checks them: ./models.sh DIR
set -euo pipefail
dir="$1"
base="https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models"
check() { if command -v sha256sum >/dev/null; then sha256sum -c -; else shasum -a 256 -c -; fi; }

fetch() { # name, sha256 of the .gz
    [ -s "$dir/$1" ] && return
    local tmp
    tmp="$(mktemp -d)"
    curl -fL --retry 3 --progress-bar "$base/$1.gz" -o "$tmp/$1.gz"
    echo "$2  $tmp/$1.gz" | check >/dev/null
    gunzip "$tmp/$1.gz"
    mv "$tmp/$1" "$dir/$1"
    rmdir "$tmp"
}

mkdir -p "$dir"
fetch id-ms.tzf 5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac
fetch en-ru-uk.tzf 5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53
fetch silero_vad.onnx 4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13
