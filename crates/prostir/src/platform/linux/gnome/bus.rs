//! Mutter's private D-Bus interfaces, as Prostir uses them: `ScreenCast` makes virtual
//! monitors (`RecordVirtual`) and streams displays (`RecordMonitor`), `DisplayConfig`
//! lays them out; gnome-shell's `ScreenSaver` says when the screen is locked.
//!
//! A session of `ScreenCast` belongs to the D-Bus connection that made it (another
//! one is refused), and Mutter closes them all when that connection goes: one
//! connection serves the desktop for its whole life, and nothing is left after a
//! crash. Calls time out after 5 s.
//!
//! What the desktop's logic asks of Mutter is the trait [`Mutter`], so that logic is
//! tested on a Mutter of the tests' own (`tests.rs`).

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use log::{debug, info, warn};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, Value};

use super::config::{Config, RawState, State};
use super::events::Events;
use crate::platform::linux::pipewire::hold::Holder;

pub const SCREENCAST: &str = "org.gnome.Mutter.ScreenCast";
const SCREENCAST_PATH: &str = "/org/gnome/Mutter/ScreenCast";
pub const SESSION: &str = "org.gnome.Mutter.ScreenCast.Session";
pub const STREAM: &str = "org.gnome.Mutter.ScreenCast.Stream";
pub const DISPLAY_CONFIG: &str = "org.gnome.Mutter.DisplayConfig";
const DISPLAY_CONFIG_PATH: &str = "/org/gnome/Mutter/DisplayConfig";
pub const SCREEN_SAVER: &str = "org.gnome.ScreenSaver";
const SCREEN_SAVER_PATH: &str = "/org/gnome/ScreenSaver";

/// How long a call may take.
const CALL_LIMIT: Duration = Duration::from_secs(5);
/// How long Mutter may take to say a new stream's PipeWire node.
const NODE_WITHIN: Duration = Duration::from_secs(3);

/// `ApplyMonitorsConfig`'s method that lasts until the session ends, and is not
/// written to `monitors.xml` (where monitors of ours would stay with serial numbers
/// used once).
const TEMPORARY: u32 = 1;

/// How the pointer goes in a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorMode {
    /// Drawn into the frames.
    Embedded = 1,
    /// In each buffer's metadata (`SPA_META_Cursor`), as KWin does.
    Metadata = 2,
}

/// A started session of `ScreenCast` with one stream: its object path and the
/// PipeWire node of its stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cast {
    pub session: String,
    pub node: u32,
}

/// What the desktop asks of Mutter. Every method may block (5 s at most for a call).
pub trait Mutter: Send + Sync {
    /// `GetCurrentState`.
    fn state(&self) -> Result<State>;
    /// `ApplyMonitorsConfig`, for this session only.
    fn apply(&self, config: &Config) -> Result<()>;
    /// A new session with a virtual monitor's stream, started.
    fn record_virtual(&self, cursor: CursorMode) -> Result<Cast>;
    /// A new session with a stream of monitor `connector`, started.
    fn record_monitor(&self, connector: &str, cursor: CursorMode) -> Result<Cast>;
    /// Stops session `session` (its monitor goes, if it made one).
    fn stop(&self, session: &str);
    /// Reads node `node` at `w`x`h` while what it gives lives (see `pipewire::hold`).
    fn hold(&self, node: u32, w: u32, h: u32) -> Result<Box<dyn Send>>;
    /// Whether the screen is locked now, asked (none: nobody says).
    fn locked_now(&self) -> Option<bool>;
    /// What Mutter said since it was connected.
    fn events(&self) -> &Arc<Events>;
}

/// Whether this session's bus has Mutter's `ScreenCast` and `DisplayConfig`.
pub fn present(conn: &Connection) -> bool {
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(conn) else {
        return false;
    };
    [SCREENCAST, DISPLAY_CONFIG].into_iter().all(|name| {
        zbus::names::BusName::try_from(name)
            .ok()
            .and_then(|n| dbus.name_has_owner(n).ok())
            .unwrap_or(false)
    })
}

/// Mutter over this session's bus.
pub struct Bus {
    conn: Connection,
    events: Arc<Events>,
}

impl Bus {
    /// Connects, and starts hearing what Mutter says.
    pub fn connect() -> Result<Self> {
        let conn = zbus::blocking::connection::Builder::session()?
            .method_timeout(CALL_LIMIT)
            .build()
            .context("the session bus")?;
        if !present(&conn) {
            bail!("Mutter's ScreenCast and DisplayConfig are not on the session bus");
        }
        let version: i32 =
            zbus::blocking::Proxy::new(&conn, SCREENCAST, SCREENCAST_PATH, SCREENCAST)
                .and_then(|p| p.get_property("Version"))
                .context("Mutter's ScreenCast version")?;
        info!(
            "GNOME: Mutter's ScreenCast version {version}{}",
            shell_version(&conn)
        );
        let events = Events::start(&conn)?;
        let bus = Self { conn, events };
        if let Some(locked) = bus.locked_now() {
            bus.events.set_locked(locked);
        }
        Ok(bus)
    }

    fn call<B, R>(&self, path: &str, iface: &str, method: &str, body: &B) -> Result<R>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        let dest = if iface.starts_with(DISPLAY_CONFIG) {
            DISPLAY_CONFIG
        } else {
            SCREENCAST
        };
        let reply = self
            .conn
            .call_method(Some(dest), path, Some(iface), method, body)
            .with_context(|| format!("Mutter's {method}"))?;
        Ok(reply.body().deserialize()?)
    }

    /// A new session of `ScreenCast` whose stream `record` makes, started, with its
    /// node; stopped again when anything fails.
    fn cast(&self, record: impl FnOnce(&str) -> Result<OwnedObjectPath>) -> Result<Cast> {
        let session: OwnedObjectPath = self.call(
            SCREENCAST_PATH,
            SCREENCAST,
            "CreateSession",
            &(HashMap::<&str, Value<'_>>::new(),),
        )?;
        let session = session.as_str().to_owned();
        let started = (|| {
            let stream = record(&session)?;
            self.events.await_node(stream.as_str());
            self.call::<_, ()>(&session, SESSION, "Start", &())?;
            self.events
                .node_of(stream.as_str(), NODE_WITHIN)
                .with_context(|| {
                    format!(
                        "Mutter gave no PipeWire node in {} s",
                        NODE_WITHIN.as_secs()
                    )
                })
        })();
        match started {
            Ok(node) => {
                debug!("GNOME: session {session}, PipeWire node {node}");
                Ok(Cast { session, node })
            }
            Err(e) => {
                self.stop(&session);
                Err(e)
            }
        }
    }
}

/// `, GNOME Shell 49.2` where gnome-shell says its version.
fn shell_version(conn: &Connection) -> String {
    zbus::blocking::Proxy::new(
        conn,
        "org.gnome.Shell",
        "/org/gnome/Shell",
        "org.gnome.Shell",
    )
    .and_then(|p| p.get_property::<String>("ShellVersion"))
    .map(|v| format!(", GNOME Shell {v}"))
    .unwrap_or_default()
}

/// Options of a stream with pointer mode `cursor`.
fn stream_options(cursor: CursorMode) -> HashMap<&'static str, Value<'static>> {
    HashMap::from([("cursor-mode", Value::from(cursor as u32))])
}

impl Mutter for Bus {
    fn state(&self) -> Result<State> {
        let raw: RawState =
            self.call(DISPLAY_CONFIG_PATH, DISPLAY_CONFIG, "GetCurrentState", &())?;
        Ok(State::from_raw(raw))
    }

    fn apply(&self, config: &Config) -> Result<()> {
        self.call::<_, ()>(
            DISPLAY_CONFIG_PATH,
            DISPLAY_CONFIG,
            "ApplyMonitorsConfig",
            &(config.serial, TEMPORARY, &config.logical, &config.props),
        )
    }

    fn record_virtual(&self, cursor: CursorMode) -> Result<Cast> {
        self.cast(|session| {
            self.call(
                session,
                SESSION,
                "RecordVirtual",
                &(stream_options(cursor),),
            )
        })
    }

    fn record_monitor(&self, connector: &str, cursor: CursorMode) -> Result<Cast> {
        self.cast(|session| {
            self.call(
                session,
                SESSION,
                "RecordMonitor",
                &(connector, stream_options(cursor)),
            )
        })
    }

    fn stop(&self, session: &str) {
        self.events.stopping(session);
        if let Err(e) = self.call::<_, ()>(session, SESSION, "Stop", &()) {
            // Closed already (the lock screen, the panel's Stop).
            debug!("GNOME: {session}: {e:#}");
        }
    }

    fn hold(&self, node: u32, w: u32, h: u32) -> Result<Box<dyn Send>> {
        Ok(Box::new(Holder::start(node, w, h)?))
    }

    fn locked_now(&self) -> Option<bool> {
        let reply = self.conn.call_method(
            Some(SCREEN_SAVER),
            SCREEN_SAVER_PATH,
            Some(SCREEN_SAVER),
            "GetActive",
            &(),
        );
        match reply {
            Ok(r) => r.body().deserialize().ok(),
            Err(e) => {
                debug!("GNOME: no screen saver to ask: {e}");
                None
            }
        }
    }

    fn events(&self) -> &Arc<Events> {
        &self.events
    }
}

impl Drop for Bus {
    /// The events' thread ends with the connection.
    fn drop(&mut self) {
        self.events.leaving();
        if let Err(e) = self.conn.clone().close() {
            warn!("GNOME: closing the connection to Mutter: {e}");
        }
    }
}

/// A node said for a stream, waited for (see [`Events::node_of`]).
pub(super) fn wait_for<T: Clone>(
    map: &Mutex<HashMap<String, T>>,
    said: &Condvar,
    key: &str,
    within: Duration,
) -> Option<T> {
    let until = Instant::now() + within;
    let mut map = map.lock().unwrap();
    loop {
        if let Some(v) = map.remove(key) {
            return Some(v);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        map = said.wait_timeout(map, left).unwrap().0;
    }
}
