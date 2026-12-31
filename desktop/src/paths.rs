//! Where the helper, the models and the settings are.

use std::path::{Path, PathBuf};
use std::process::Command;

fn beside_program() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// The command that starts the helper for a language. UCAP_HELPER, UCAP_MODELS and UCAP_RAW override its parts, for
/// development.
pub fn helper(lang: &str) -> Command {
    let var = |k| std::env::var_os(k).map(PathBuf::from);
    let dir = beside_program();
    let bundled = dir.join("../Resources/models"); // Mac app
    let models = var("UCAP_MODELS").unwrap_or(if bundled.is_dir() { bundled } else { dir.join("models") });
    let mut c = Command::new(var("UCAP_HELPER").unwrap_or(dir.join(format!("ucap-helper{}", std::env::consts::EXE_SUFFIX))));
    c.args(["--lang", lang, "--models"]).arg(models);
    if let Some(raw) = var("UCAP_RAW") {
        c.arg("--raw").arg(raw);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// The folder for settings, created on first use.
pub fn config() -> PathBuf {
    let var = |k| std::env::var_os(k).map(PathBuf::from);
    let home = || var("HOME").unwrap_or_default();
    let base = if cfg!(windows) {
        var("APPDATA").unwrap_or_default()
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        var("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
    };
    let dir = base.join("ucap");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn language() -> &'static str {
    match std::fs::read_to_string(config().join("language")) {
        Ok(l) if l.trim() == "en" => "en",
        _ => "id",
    }
}

pub fn set_language(lang: &str) {
    let _ = std::fs::write(config().join("language"), lang);
}
