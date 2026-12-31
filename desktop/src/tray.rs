//! The icon in the Windows tray or the Mac menu bar. A click opens the panel in a process of its own, so nothing but
//! the icon stays in memory while the panel is closed.

use crate::panel::SIZE;
use std::process::{Child, Command};
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

enum Event {
    Click { x: f64, y: f64 },
    Quit,
}

#[derive(Default)]
struct Tray {
    icon: Option<TrayIcon>,
    panel: Option<Child>,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // one icon is enough
    let lock = std::fs::File::create(crate::paths::config().join("lock"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let mut builder = EventLoop::<Event>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    let events = builder.build()?;
    events.set_control_flow(ControlFlow::Wait);
    let proxy = events.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { position, button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = proxy.send_event(Event::Click { x: position.x, y: position.y });
        }
    }));
    let proxy = events.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |_| {
        let _ = proxy.send_event(Event::Quit);
    })));
    events.run_app(&mut Tray::default())?;
    Ok(())
}

impl Tray {
    /// Opens the panel next to the click, or closes the open one.
    fn toggle(&mut self, events: &ActiveEventLoop, x: f64, y: f64) {
        if let Some(mut child) = self.panel.take()
            && let Ok(None) = child.try_wait()
        {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        let screen = events.available_monitors().find(|m| {
            let (p, s) = (m.position(), m.size());
            (p.x as f64..p.x as f64 + s.width as f64).contains(&x) && (p.y as f64..p.y as f64 + s.height as f64).contains(&y)
        });
        let mut command = Command::new(std::env::current_exe().unwrap_or_default());
        command.arg("--panel");
        if let Some(m) = screen {
            let (p, s, k) = (m.position().cast::<f64>(), m.size().cast::<f64>(), m.scale_factor());
            let at = place([x, y], [p.x, p.y, s.width, s.height], k);
            command.args(at.map(|v| v.to_string()));
        }
        self.panel = command.spawn().ok();
    }
}

/// The panel's corner in points: centered on the click, inside the screen, on the free side of the bar.
fn place(click: [f64; 2], [left, top, width, height]: [f64; 4], scale: f64) -> [f64; 2] {
    let (w, h, gap) = (SIZE[0] as f64 * scale, SIZE[1] as f64 * scale, 8.0 * scale);
    let x = (click[0] - w / 2.0).clamp(left + gap, (left + width - w - gap).max(left + gap));
    let bar = 40.0 * scale;
    let y = if click[1] > top + height / 2.0 { (click[1] - bar).min(top + height - bar) - h } else { click[1].max(top + bar) };
    [x / scale, y / scale]
}

/// A microphone in orange, which shows on light and dark taskbars. The Mac uses only its shape and picks the color.
fn icon() -> Icon {
    const N: u32 = 32;
    let inside = |x: f32, y: f32| {
        let (dx, d) = (x - 16.0, |cy: f32| ((x - 16.0).powi(2) + (y - cy).powi(2)).sqrt());
        let body = (8.0..16.0).contains(&y) && dx.abs() < 5.0 || d(8.0) < 5.0 || d(16.0) < 5.0;
        let holder = y > 15.0 && (8.0..10.5).contains(&d(16.0));
        let stand = dx.abs() < 1.25 && (26.0..30.0).contains(&y) || dx.abs() < 5.0 && (28.0..30.5).contains(&y);
        body || holder || stand
    };
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for i in 0..N * N {
        // 4 x 4 samples per pixel for smooth edges
        let hits = (0..16).filter(|s| inside((i % N) as f32 + (s % 4) as f32 / 4.0 + 0.125, (i / N) as f32 + (s / 4) as f32 / 4.0 + 0.125)).count();
        rgba.extend([0xe9, 0x54, 0x20, (hits * 255 / 16) as u8]);
    }
    Icon::from_rgba(rgba, N, N).expect("the icon has the right size")
}

impl ApplicationHandler<Event> for Tray {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.icon.is_some() {
            return;
        }
        let menu = Menu::new();
        let _ = menu.append(&MenuItem::new("Quit Ucap", true, None));
        let builder = TrayIconBuilder::new();
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(icon());
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon());
        let icon = builder
            .with_tooltip("Ucap")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build();
        match icon {
            Ok(icon) => self.icon = Some(icon),
            Err(_) => events.exit(),
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        match event {
            Event::Click { x, y } => self.toggle(events, x, y),
            Event::Quit => {
                if let Some(mut child) = self.panel.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                events.exit();
            }
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_stays_on_the_screen() {
        // Windows, taskbar at the bottom, 150% scale
        let [x, y] = place([2400.0, 1420.0], [0.0, 0.0, 2560.0, 1440.0], 1.5);
        assert!(x + SIZE[0] as f64 <= 2560.0 / 1.5 && y + SIZE[1] as f64 <= 1400.0 / 1.5 && y > 0.0, "{x} {y}");
        // Mac, menu bar at the top, second screen to the left
        let [x, y] = place([-20.0, 10.0], [-1920.0, 0.0, 1920.0, 1080.0], 1.0);
        assert!(x >= -1920.0 && x + SIZE[0] as f64 <= 0.0 && y >= 24.0, "{x} {y}");
    }
}
