use pulseboard_core::core::paths::{cache_dir, log_event, write_atomic};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::Path;
use tauri::{
    App, LogicalSize, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

type Size = PhysicalSize<u32>;
type Point = PhysicalPosition<i32>;

/// Store normal client size and outer offsets in logical pixels, relative to
/// the chosen monitor's work area. Desktop coordinates can be negative.
#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    monitor: Option<String>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    maximized: bool,
}

fn load(path: &Path) -> Option<Saved> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            log_event("window_read_failed");
            return None;
        }
    };
    serde_json::from_slice::<Saved>(&bytes)
        .ok()
        .filter(|s| s.width > 0.0 && s.height > 0.0)
        .or_else(|| {
            log_event("window_state_invalid");
            None
        })
}

#[derive(Debug, PartialEq)]
struct Screen {
    name: Option<String>,
    origin: Point,
    work: Size,
    scale: f64,
}

impl Screen {
    fn from_monitor(monitor: Monitor) -> Option<Self> {
        let area = monitor.work_area();
        (area.size.width > 0 && area.size.height > 0 && monitor.scale_factor() > 0.0).then(|| {
            Self {
                name: monitor.name().cloned(),
                origin: area.position,
                work: area.size,
                scale: monitor.scale_factor(),
            }
        })
    }

    fn record(&self, pos: Point, size: Size) -> Saved {
        Saved {
            monitor: self.name.clone(),
            x: (f64::from(pos.x) - f64::from(self.origin.x)) / self.scale,
            y: (f64::from(pos.y) - f64::from(self.origin.y)) / self.scale,
            width: f64::from(size.width) / self.scale,
            height: f64::from(size.height) / self.scale,
            maximized: false,
        }
    }

    fn fit(
        &self,
        frame: Size,
        minimum: LogicalSize<f64>,
        default: LogicalSize<f64>,
        saved: Option<&Saved>,
    ) -> (Size, Size, Point) {
        let available = Size::new(
            self.work.width.saturating_sub(frame.width).max(1),
            self.work.height.saturating_sub(frame.height).max(1),
        );
        let mut min = minimum.to_physical::<u32>(self.scale);
        min.width = min.width.min(available.width);
        min.height = min.height.min(available.height);
        let mut size = saved
            .map(|s| LogicalSize::new(s.width, s.height))
            .unwrap_or(default)
            .to_physical::<u32>(self.scale);
        size.width = size.width.clamp(min.width, available.width);
        size.height = size.height.clamp(min.height, available.height);

        let offset = |gap: u32, value: Option<f64>| {
            value
                .map(|v| (v * self.scale).round().clamp(0.0, f64::from(gap)) as i32)
                .unwrap_or((gap / 2) as i32)
        };
        let same = saved.filter(|s| s.monitor == self.name);
        let pos = Point::new(
            self.origin
                .x
                .saturating_add(offset(available.width - size.width, same.map(|s| s.x))),
            self.origin
                .y
                .saturating_add(offset(available.height - size.height, same.map(|s| s.y))),
        );
        (min, size, pos)
    }
}

/// Measure the native title bar and borders after Windows applies the target DPI.
fn frame(window: &WebviewWindow, inner: Size) -> tauri::Result<Size> {
    let outer = window.outer_size()?;
    Ok(Size::new(
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    ))
}

struct Tracking {
    screen: Screen,
    normal: Saved,
    minimum: LogicalSize<f64>,
}

impl Tracking {
    fn update(&mut self, window: &WebviewWindow) -> tauri::Result<()> {
        if window.is_minimized()? || window.is_fullscreen()? {
            return Ok(());
        }
        if window.is_maximized()? {
            self.normal.maximized = true;
            return Ok(());
        }
        let Some(screen) = window.current_monitor()?.and_then(Screen::from_monitor) else {
            return Ok(());
        };
        let size = window.inner_size()?;
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let pos = window.outer_position()?;
        self.normal = screen.record(pos, size);
        // Respond to a monitor or DPI change without constraining normal drags.
        // set_min_size also unmaximizes a Windows window, so update it only here.
        if screen != self.screen {
            let (min, fitted, visible) = screen.fit(
                frame(window, size)?,
                self.minimum,
                size.to_logical(screen.scale),
                Some(&self.normal),
            );
            self.screen = screen;
            window.set_min_size(Some(min))?;
            if fitted != size {
                window.set_size(fitted)?;
            }
            if visible != pos {
                window.set_position(visible)?;
            }
            self.normal = self.screen.record(visible, fitted);
        }
        Ok(())
    }
}

pub fn create(app: &App) -> tauri::Result<()> {
    let path = cache_dir().join("window-state.json");
    let saved = load(&path);
    let preferred = saved.as_ref().and_then(|s| s.monitor.as_ref());
    let screen = app
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .filter_map(Screen::from_monitor)
        .find(|m| preferred.is_some() && m.name.as_ref() == preferred)
        .or_else(|| {
            app.primary_monitor()
                .ok()
                .flatten()
                .and_then(Screen::from_monitor)
        });

    let mut config = app.config().app.windows[0].clone();
    let default = LogicalSize::new(config.width, config.height);
    let minimum = LogicalSize::new(
        config.min_width.unwrap_or(1100.0),
        config.min_height.unwrap_or(700.0),
    );
    if screen.is_some() {
        // A small hidden window can switch to a lower-resolution monitor before
        // asking Windows for its frame dimensions and enforcing the minimum.
        config.min_width = None;
        config.min_height = None;
        config.width = 320.0;
        config.height = 200.0;
    }
    let builder = WebviewWindowBuilder::from_config(app.handle(), &config)?
        .data_directory(cache_dir().join("webview"))
        .visible(false);
    #[cfg(feature = "e2e")]
    let builder = match std::env::var("PULSEBOARD_WEBVIEW_ARGS") {
        Ok(args) if !args.trim().is_empty() => builder.additional_browser_args(&format!(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required {args}"
        )),
        _ => builder,
    };
    let window = builder.build()?;
    let Some(screen) = screen else {
        log_event("window_monitor_unavailable");
        return window.show();
    };
    window.set_position(screen.origin)?;
    let (min, size, pos) = screen.fit(
        frame(&window, window.inner_size()?)?,
        minimum,
        default,
        saved.as_ref(),
    );
    window.set_min_size(Some(min))?;
    window.set_size(size)?;
    window.set_position(pos)?;
    let tracking = RefCell::new(Tracking {
        normal: screen.record(pos, size),
        screen,
        minimum,
    });
    let current = window.clone();
    window.on_window_event(move |event| {
        let mut state = tracking.borrow_mut();
        if matches!(
            event,
            WindowEvent::Moved(_)
                | WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::CloseRequested { .. }
        ) && state.update(&current).is_err()
        {
            log_event("window_measure_failed");
        }
        if let WindowEvent::CloseRequested { .. } = event {
            if serde_json::to_vec(&state.normal)
                .map_err(std::io::Error::other)
                .and_then(|bytes| write_atomic(&path, &bytes))
                .is_err()
            {
                log_event("window_save_failed");
            }
        }
    });
    if saved.is_some_and(|s| s.maximized) {
        window.maximize()?;
    }
    window.show()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: LogicalSize<f64> = LogicalSize::new(1100.0, 700.0);
    const DEFAULT: LogicalSize<f64> = LogicalSize::new(1440.0, 900.0);
    const FRAME: Size = Size::new(16, 39);

    fn primary() -> Screen {
        Screen {
            name: Some("primary".into()),
            origin: Point::new(0, 0),
            work: Size::new(1920, 1040),
            scale: 1.0,
        }
    }

    #[test]
    fn centers_defaults_and_restores_normal_geometry() {
        let screen = primary();
        assert_eq!(
            screen.fit(FRAME, MIN, DEFAULT, None),
            (
                Size::new(1100, 700),
                Size::new(1440, 900),
                Point::new(232, 50)
            )
        );
        let pos = Point::new(90, 60);
        let size = Size::new(1212, 756);
        let mut saved = screen.record(pos, size);
        saved.maximized = true;
        let decoded: Saved = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(decoded.maximized);
        assert_eq!(
            screen.fit(FRAME, MIN, DEFAULT, Some(&decoded)),
            (Size::new(1100, 700), size, pos)
        );
    }

    #[test]
    fn preserves_logical_bounds_on_negative_coordinate_monitor_across_dpi_changes() {
        let mut screen = Screen {
            origin: Point::new(-1920, 40),
            ..primary()
        };
        let saved = screen.record(Point::new(-1840, 90), Size::new(1200, 740));
        screen.scale = 1.5;
        screen.work = Size::new(2560, 1400);
        screen.origin.x = -2560;
        assert_eq!(
            screen.fit(FRAME, MIN, DEFAULT, Some(&saved)),
            (
                Size::new(1650, 1050),
                Size::new(1800, 1110),
                Point::new(-2440, 115)
            )
        );
    }

    #[test]
    fn adapts_minimum_to_taskbar_frame_and_small_high_dpi_display() {
        let screen = Screen {
            origin: Point::new(0, 48),
            work: Size::new(1366, 720),
            scale: 1.25,
            ..primary()
        };
        let bounds = Size::new(1346, 672);
        assert_eq!(
            screen.fit(Size::new(20, 48), MIN, DEFAULT, None),
            (bounds, bounds, screen.origin)
        );
    }

    #[test]
    fn recenters_missing_monitor_and_clamps_invalid_offsets() {
        let screen = primary();
        let mut saved = screen.record(Point::new(i32::MAX, i32::MIN), Size::new(50, 20));
        let (_, size, pos) = screen.fit(FRAME, MIN, DEFAULT, Some(&saved));
        assert_eq!(size, Size::new(1100, 700));
        assert_eq!(pos, Point::new(804, 0));
        saved.monitor = Some("disconnected".into());
        assert_eq!(
            screen.fit(FRAME, MIN, DEFAULT, Some(&saved)).2,
            Point::new(402, 150)
        );
    }
}
