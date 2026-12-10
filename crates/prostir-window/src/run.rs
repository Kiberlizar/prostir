//! The settings window as a program of its own: `prostir window`, a process apart
//! from the service (the service starts it), so a window that crashes takes nothing
//! else down and the service never starts the toolkit or loads the window's graphics
//! libraries (EGL, X11).
//!
//! `--mock` (or `PROSTIR_SETTINGS_MOCK=1`) shows a made-up PC with a headset instead
//! of talking to the Prostir running in the background, to try the window without one.
//!
//! On Linux the session bus gives the window its client of the service, one window per
//! person, notifications and the desktop's light or dark. Windows has none of these
//! yet: the window opens on its own and says the service cannot be reached.

use std::time::Instant;

use crate::api::Client;
#[cfg(unix)]
use crate::app::CloseNote;
use crate::app::{Starter, start_prostir};
#[cfg(unix)]
use crate::dbus;
#[cfg(unix)]
use crate::instance::{self, Start};
use crate::launch::Started;
use crate::mock::Mock;
use crate::portal::SystemScheme;
use crate::{App, NoBus, Options, theme};
use eframe::egui;

/// The window's app id: the name of Prostir's one desktop entry
/// (`io.github.prostir_app.Prostir.desktop`), so the desktop shows its name and icon.
pub const APP_ID: &str = "io.github.prostir_app.Prostir";

/// The window with the time it took to show, for the log.
struct Timed {
    app: App,
    started: Instant,
    shown: bool,
}

impl eframe::App for Timed {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.show(ui);
        if !self.shown {
            self.shown = true;
            log::info!("first frame {:?} after start", self.started.elapsed());
        }
    }
}

/// How long a window asked to close has to close by itself before its process ends.
#[cfg(unix)]
const CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(3);

/// Ends the process once the window was asked to close and has not closed within
/// [`CLOSE_GRACE`]: a window the desktop does not draw (hidden, on another workspace)
/// may never get the frame that closes it. Asleep until then.
#[cfg(unix)]
fn end_when_closed(p: &instance::Presented) {
    let closed = p.when_closed();
    let watching = std::thread::Builder::new()
        .name("closing".into())
        .spawn(move || {
            if closed.recv().is_ok() {
                std::thread::sleep(CLOSE_GRACE);
                log::info!("asked to close and still open: ending");
                std::process::exit(0);
            }
        });
    if let Err(e) = watching {
        log::warn!("the window cannot be closed by Prostir when hidden: {e}");
    }
}

/// Shows the settings window until it closes; `mock`: on a made-up PC. A second
/// window brings the first one forward and returns at once.
pub fn run(mock: bool) -> eframe::Result {
    let started = Instant::now();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let mock = mock || std::env::var_os("PROSTIR_SETTINGS_MOCK").is_some_and(|v| v == "1");

    #[cfg(unix)]
    let bus = dbus::session();
    #[cfg_attr(not(unix), expect(unused_mut, reason = "set on the session bus"))]
    let mut presented = None;
    // The window's own connection, which owns its name: held until `run` returns, as
    // the window closes.
    #[cfg(unix)]
    let _name_owner = 'claim: {
        if bus.is_err() {
            break 'claim None;
        }
        let name = if mock {
            instance::MOCK_NAME
        } else {
            instance::NAME
        };
        // The first window may be quitting (its name gone before Present arrives) or be
        // an older build that took its name before it could answer: ask again a few
        // times before opening without the name.
        for attempt in 1..=5 {
            let claimed = zbus::blocking::connection::Builder::session()
                .and_then(|b| instance::claim(b.method_timeout(dbus::CALL_TIMEOUT), name));
            match claimed {
                Ok(Start::Second) => {
                    log::info!("the settings window is open already: brought it forward");
                    return Ok(());
                }
                Ok(Start::First(p, owner)) => {
                    end_when_closed(&p);
                    presented = Some(p);
                    break 'claim Some(owner);
                }
                Err(e) if attempt == 5 => log::warn!("could not claim {name}: {e}"),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
        None
    };
    let system = SystemScheme::default();
    // The note the first time the window closes while Prostir runs on, as a desktop
    // notification; remembered next to the window's theme file.
    #[cfg(unix)]
    let close_note = match (&bus, mock) {
        (Ok(conn), false) => {
            let conn = conn.clone();
            let shown = theme::user_path().with_file_name("window-closed-note");
            Some(CloseNote {
                shown,
                notify: Box::new(move |summary, body| {
                    dbus::notify(&conn, summary, body)
                        .inspect_err(|e| log::warn!("no desktop notification: {e}"))
                        .is_ok()
                }),
            })
        }
        _ => None,
    };
    #[cfg(not(unix))]
    let close_note = None;
    let (client, start): (Box<dyn Client>, Starter) = if mock {
        let m = Mock::connected().live();
        let handle = m.handle();
        (
            Box::new(m),
            Box::new(move || {
                handle.set_running(true);
                Ok(Started::Launched)
            }),
        )
    } else {
        #[cfg(unix)]
        let client: Box<dyn Client> = match &bus {
            Ok(conn) => match dbus::DbusClient::new(conn.clone()) {
                Ok(c) => Box::new(c),
                Err(e) => Box::new(NoBus(e.to_string())),
            },
            Err(e) => Box::new(NoBus(e.to_string())),
        };
        #[cfg(not(unix))]
        let client: Box<dyn Client> = Box::new(NoBus(
            "the local API has no transport on this system yet".into(),
        ));
        (client, Box::new(start_prostir))
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([960.0, 640.0])
            .with_title("Prostir")
            // The same name as the .desktop file, so the desktop shows its icon.
            .with_app_id(APP_ID),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Prostir",
        options,
        Box::new(move |cc| {
            #[cfg(unix)]
            if let Ok(conn) = bus {
                let ctx = cc.egui_ctx.clone();
                system.follow(conn, move || ctx.request_repaint());
            }
            let app = App::new(
                &cc.egui_ctx,
                Options {
                    client,
                    threaded: true,
                    theme_file: Some(theme::user_path()),
                    lang_dirs: None,
                    language: None,
                    system,
                    start,
                    presented,
                    close_note,
                },
            );
            Ok(Box::new(Timed {
                app,
                started,
                shown: false,
            }))
        }),
    )
}
