# Helper protocol

The extension starts `ucap-helper` when the panel opens and closes its stdin when the panel closes. The helper records with `pw-record`, runs TinyASR on the CPU, and exits when it is done.

## Arguments

`--lang id|en --models DIR [--raw FILE]`

`--raw` reads 16 kHz mono f32le audio from a file instead of the microphone. The tests use it.

## Output

One JSON object per line on stdout:

| Line | Meaning |
|---|---|
| `{"type":"level","v":0.4}` | Loudness from 0 to 1, every 50 ms |
| `{"type":"ready"}` | The model is loaded. Speech before this is queued, not lost |
| `{"type":"text","final":"...","partial":"..."}` | Text so far. `partial` can still change |
| `{"type":"done","text":"...","reason":"stop"}` | Final text. The reason is `stop`, `silence` (15 seconds without speech) or `end` (the audio ended) |
| `{"type":"error","message":"..."}` | Something failed. Exit code 1 |

## Input

`stop` on stdin finishes the text and ends the helper. If stdin closes, the helper releases the microphone and exits at once.

## Silence

TinyASR can write a phrase such as "Terima kasih." when it hears only silence. The helper drops every word that has no detected speech within half a second of it.
