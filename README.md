# Ucap

Dictation for the GNOME top bar, the Windows tray and the Mac menu bar. Click the microphone, talk, copy the text.

![The Ucap panel, listening and showing live text](docs/screenshot.png)

*Ucap* is Indonesian for "say". I built it to dictate in Indonesian with English words mixed in. It also has an English mode.

- **Private.** Speech is recognized on your computer with [TinyASR](https://github.com/dkaraush/tinyasr). Audio and text are never written to disk. Only `install.sh` uses the internet, to download the models.
- **Light.** On GNOME nothing runs in the background. On Windows and the Mac only the icon does. The recorder and the model start when you open the panel and exit when you close it. While recording, the helper used about 90 MB of RAM and 0.4 of a CPU core on a Core Ultra 7 155H, with no GPU.
- **Live.** Words appear as you speak, with punctuation and capital letters.

## Install

### Ubuntu 24.04

Download the `.deb` from [Releases](https://github.com/spdin/ucap/releases), then run this in the folder it is in:

```bash
sudo apt install ./ucap_*_amd64.deb
```

Log out and back in, then turn it on:

```bash
gnome-extensions enable ucap@spdin
```

### Windows and Mac (preview)

Download the zip from [Releases](https://github.com/spdin/ucap/releases). The models are inside, and there is nothing else to install.

These apps are new. Automated tests recognize recorded speech on both systems, but nobody has tried them with a real microphone yet. Please [open an issue](https://github.com/spdin/ucap/issues) with what you find.

The apps are not signed with a paid certificate, so both systems warn you the first time.

- **Windows 10 or 11 (64-bit):** extract the whole zip and run `ucap.exe`. If SmartScreen appears, choose **More info**, then **Run anyway**. The icon may be hidden behind the **^** in the taskbar.
- **macOS 12 or later (Intel and Apple silicon):** open the zip, move `Ucap.app` to Applications and open it. When macOS blocks it, go to **System Settings > Privacy & Security** and choose **Open Anyway**. Allow the microphone when asked.

Click the icon to open or close the panel. Right-click it to quit.

### From source, for GNOME

You need GNOME Shell 46 (Ubuntu 24.04), [Rust](https://rustup.rs), a C linker (`build-essential` on Ubuntu) and `pw-record` (`pipewire-bin`).

```bash
git clone https://github.com/spdin/ucap.git
cd ucap
./install.sh
```

The installer builds the helper, downloads about 65 MB of models and checks their checksums. It does not use sudo.

Log out and back in to see the icon. On Wayland, GNOME only finds new extensions at login. To try it first, `./try.sh` opens a small GNOME desktop in a window.

## Use

- Recording starts when the panel opens and stops after 15 seconds without speech.
- **Copy** stops recording and copies the final text.
- **Continue** records again and adds to the text you have.
- **ID / EN** picks the main language, and your choice is remembered. ID mode also writes English words inside Indonesian sentences. EN mode is for English only.
- Closing the panel turns off the microphone and discards the text. Press Esc, or click outside it on GNOME.

## Limits

- On Linux, only GNOME Shell 46 has been tested.
- English terms inside Indonesian speech can be misspelled: "pull request" may come out as "pool request".
- Ucap copies text. It does not type into other apps.

TinyASR supports 75 languages. To add one, put its model in `models.sh` and its code in `helper/src/main.rs`, then add it to the panels in `extension/` and `desktop/`.

## Uninstall

On Windows and the Mac, quit Ucap and delete it. The Ubuntu package goes with `sudo apt remove ucap`. After `install.sh`:

```bash
gnome-extensions disable ucap@spdin
rm -r ~/.local/share/ucap ~/.local/share/gnome-shell/extensions/ucap@spdin
```

## Development

```bash
gjs -m tests/dictation.test.js                 # extension logic
tests/make-audio.sh                            # speech samples, needs uv and ffmpeg
(cd helper && cargo test --release)            # helper, needs the installed models
(cd desktop && cargo test)                     # Windows and Mac app
```

`extension/` holds the GNOME panel and `desktop/` the Windows and Mac app. `helper/` is the Rust program that records and recognizes speech. They talk over the [helper protocol](docs/protocol.md).

## License

Ucap is [MIT](LICENSE) licensed. `helper/vendor/tinyasr` is an unmodified copy of TinyASR at commit `c2e03f26`, under [Apache 2.0](helper/vendor/tinyasr/LICENSE). Ucap uses the [TinyASR models](https://huggingface.co/TelegramMessenger/TinyASR) (Apache 2.0) and Silero VAD (MIT).
