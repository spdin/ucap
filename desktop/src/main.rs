//! Ucap for Windows and the Mac: a tray icon that opens a dictation panel. On Linux only the panel is built, for
//! development; use the GNOME extension there.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dictation;
mod panel;
mod paths;
#[cfg(not(target_os = "linux"))]
mod tray;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cfg!(target_os = "linux") || args.first().is_some_and(|a| a == "--panel") {
        let at = match args.get(1..3) {
            Some([x, y]) => Some([x.parse()?, y.parse()?]),
            _ => None,
        };
        return Ok(panel::run(at)?);
    }
    #[cfg(not(target_os = "linux"))]
    tray::run()?;
    Ok(())
}
