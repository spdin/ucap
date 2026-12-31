#!/usr/bin/env bash
# Creates the speech samples for helper/tests/cli.rs. Needs uv, ffmpeg and internet (Google Text-to-Speech).
set -euo pipefail
cd "$(dirname "$0")/../helper/tests"
mkdir -p data
say() { # file, language, sentence
    uvx -q --from gtts gtts-cli --lang "$2" "$3" | ffmpeg -v error -y -i - -ar 16000 -ac 1 -f f32le "data/$1.f32"
}
say mixed-id id "Tolong review pull request ini ya, ada bug di retry logic-nya."
say en en "Please review this pull request before the meeting tomorrow."
