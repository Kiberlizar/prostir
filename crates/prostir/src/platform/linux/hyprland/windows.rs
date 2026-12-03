//! Hyprland's windows, over its IPC socket: the active one, moving it, the mouse.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Result, bail};
use log::warn;
use serde_json::Value;

use super::request;
use crate::platform::linux::wlroots;
use crate::platform::{ActiveWindow, AppWindow, OutputKey, Pointer, WindowList, Windows};

/// Hyprland's windows and mouse, for the core.
pub struct HyprWindows {
    list: Arc<HyprWindowList>,
    dispatch: Dispatcher,
}

impl HyprWindows {
    pub fn new() -> Self {
        Self {
            list: Arc::new(HyprWindowList),
            dispatch: Dispatcher::new(),
        }
    }
}

/// Every window, asked of Hyprland from any thread.
struct HyprWindowList;

/// Only adapts the core's types to the Hyprland calls below.
impl Windows for HyprWindows {
    fn active(&mut self) -> Option<ActiveWindow> {
        active_window()
    }

    /// Hyprland's focused monitor: the one with the mouse.
    fn active_output(&mut self) -> Option<OutputKey> {
        super::focused().map(OutputKey::new)
    }

    fn move_to(&mut self, w: &ActiveWindow, output: &OutputKey, fill: bool) -> Result<()> {
        move_window(&mut |c| self.dispatch.send(c), w, output.as_str(), fill)
    }

    fn put_back(&mut self, w: &ActiveWindow, output: &OutputKey) -> Result<()> {
        put_window_back(&mut |c| self.dispatch.send(c), w, output.as_str())
    }

    /// Hyprland is asked directly which panels have no window left.
    fn vacated(&mut self, panels: &[OutputKey]) -> Vec<OutputKey> {
        let names: Vec<String> = panels.iter().map(OutputKey::to_string).collect();
        vacated_panels(&names)
            .into_iter()
            .map(OutputKey::new)
            .collect()
    }

    fn screenshot(&mut self, output: Option<&OutputKey>) -> Result<PathBuf> {
        wlroots::screenshot(output)
    }

    fn list(&self) -> Arc<dyn WindowList> {
        self.list.clone()
    }
}

/// Only adapts the core's types to the Hyprland calls below.
impl Pointer for HyprWindows {
    fn position(&mut self) -> Option<(i32, i32)> {
        cursor()
    }
}

impl WindowList for HyprWindowList {
    fn all(&self) -> Option<Vec<AppWindow>> {
        all_windows()
    }
}

fn active_window() -> Option<ActiveWindow> {
    let json = request("j/activewindow").ok()?;
    active_of(&serde_json::from_str(&json).ok()?, &monitors())
}

/// The active window as `j/activewindow` says it, on one of `monitors` (id, name,
/// scale).
fn active_of(v: &Value, monitors: &[(i64, String, f64)]) -> Option<ActiveWindow> {
    let size = v.get("size")?.as_array()?;
    let monitor = v.get("monitor").and_then(Value::as_i64);
    let on = monitors.iter().find(|(id, _, _)| Some(*id) == monitor);
    Some(ActiveWindow {
        id: v.get("address")?.as_str()?.to_owned(),
        width: size.first()?.as_i64()? as i32,
        height: size.get(1)?.as_i64()? as i32,
        scale: on.map_or(1.0, |m| m.2),
        output: on.map(|m| OutputKey::new(m.1.clone())),
        fullscreen: fullscreen(v.get("fullscreen")),
    })
}

/// Where the mouse is on the desktop (logical pixels).
fn cursor() -> Option<(i32, i32)> {
    let json = request("j/cursorpos").ok()?;
    let v: Value = serde_json::from_str(&json).ok()?;
    Some((v.get("x")?.as_i64()? as i32, v.get("y")?.as_i64()? as i32))
}

/// Every window, the most recently focused first (Hyprland has no order of layers);
/// `None` when Hyprland did not answer.
fn all_windows() -> Option<Vec<AppWindow>> {
    let monitors = monitor_list()?;
    let json = request("j/clients").ok()?;
    let Ok(Value::Array(clients)) = serde_json::from_str::<Value>(&json) else {
        return None;
    };
    Some(by_focus(&clients, &monitors))
}

/// The windows of `clients`, the most recently focused first. A window with no focus
/// history (or a negative one) goes last; windows that tie keep Hyprland's order.
fn by_focus(clients: &[Value], monitors: &[(i64, String, f64)]) -> Vec<AppWindow> {
    let mut found: Vec<(i64, AppWindow)> =
        clients.iter().filter_map(|c| client(c, monitors)).collect();
    // A stable sort: that is what keeps Hyprland's order among ties.
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, w)| w).collect()
}

/// One client of `j/clients` as a window, with its place in the focus history (0 is
/// the most recently focused; `i64::MAX` where it has none or a negative one). `None`
/// for a client that has no process, class or known monitor.
fn client(c: &Value, monitors: &[(i64, String, f64)]) -> Option<(i64, AppWindow)> {
    let pid = c.get("pid")?.as_i64()? as u32;
    let class = c.get("class")?.as_str()?.to_owned();
    let monitor = c.get("monitor")?.as_i64()?;
    let output = monitors.iter().find(|m| m.0 == monitor)?.1.clone();
    let rank = match c.get("focusHistoryID").and_then(Value::as_i64) {
        Some(n) if n >= 0 => n,
        _ => i64::MAX,
    };
    Some((
        rank,
        AppWindow {
            // Hyprland gives every window an address; empty only keeps a client that
            // has none from being skipped, as before.
            id: c
                .get("address")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            pid,
            class,
            output: OutputKey::new(output),
            fullscreen: fullscreen(c.get("fullscreen")),
            // Hyprland has no minimised windows.
            minimised: false,
        },
    ))
}

/// Whether a client's `fullscreen` says real full screen. Newer Hyprland sends a number
/// with a bit for each kind (1: maximised, 2: full screen, so 2 and 3 count), older
/// a boolean.
fn fullscreen(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(on)) => *on,
        Some(n) => n.as_i64().is_some_and(|n| n >= 0 && n & 2 != 0),
        None => false,
    }
}

/// Sends one dispatcher call ([`Dispatcher::send`]): whether Hyprland took it.
type Send<'s> = dyn FnMut(&Cmd<'_>) -> bool + 's;

/// Focuses window `w`: the dispatchers act on the active window. An error where
/// Hyprland refused (the window is gone), so no other window is moved instead.
fn focus(send: &mut Send<'_>, w: &ActiveWindow) -> Result<()> {
    if !send(&Cmd::Focus(&w.id)) {
        bail!("Hyprland did not focus the window (closed?)");
    }
    Ok(())
}

/// Moves window `w` to `output`; `fill`: full screen there (a window panel).
fn move_window(send: &mut Send<'_>, w: &ActiveWindow, output: &str, fill: bool) -> Result<()> {
    focus(send, w)?;
    if !send(&Cmd::MoveWindow(output)) {
        bail!("Hyprland did not move the window");
    }
    if fill {
        // `fullscreen` toggles: out first, so a window that was full screen already
        // ends full screen too.
        send(&Cmd::ExitFullscreen);
        send(&Cmd::Fullscreen);
    }
    Ok(())
}

/// Puts window `w` back on `output` as it was when taken: an ordinary window, or full
/// screen where `w.fullscreen`.
fn put_window_back(send: &mut Send<'_>, w: &ActiveWindow, output: &str) -> Result<()> {
    focus(send, w)?;
    send(&Cmd::ExitFullscreen);
    move_window(send, w, output, w.fullscreen)
}

/// Panel outputs (of `panels`) with no window left on them.
fn vacated_panels(panels: &[String]) -> Vec<String> {
    if panels.is_empty() {
        return Vec::new();
    }
    let Ok(json) = request("j/clients") else {
        return Vec::new();
    };
    let Ok(Value::Array(clients)) = serde_json::from_str::<Value>(&json) else {
        return Vec::new();
    };
    let monitors = monitors();
    panels
        .iter()
        .filter(|name| {
            let Some(id) = monitors.iter().find(|m| &m.1 == *name).map(|m| m.0) else {
                return true;
            };
            !clients.iter().any(|c| {
                c.get("monitor").and_then(Value::as_i64) == Some(id)
                    && c.get("mapped").and_then(Value::as_bool) != Some(false)
            })
        })
        .cloned()
        .collect()
}

/// (id, name, scale) of every Hyprland output.
fn monitors() -> Vec<(i64, String, f64)> {
    monitor_list().unwrap_or_default()
}

/// [`monitors`], `None` when Hyprland did not answer.
fn monitor_list() -> Option<Vec<(i64, String, f64)>> {
    let json = request("j/monitors all").ok()?;
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(&json) else {
        return None;
    };
    Some(
        all.iter()
            .filter_map(|m| {
                Some((
                    m.get("id")?.as_i64()?,
                    m.get("name")?.as_str()?.to_owned(),
                    m.get("scale").and_then(Value::as_f64).unwrap_or(1.0),
                ))
            })
            .collect(),
    )
}

/// How Hyprland spells its dispatchers: the Lua config (0.55 and later) or the classic one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dialect {
    Lua,
    Classic,
}

impl Dialect {
    fn other(self) -> Self {
        match self {
            Self::Lua => Self::Classic,
            Self::Classic => Self::Lua,
        }
    }
}

/// The dialects to try, in order: the known one first, else the newer one first.
fn order(known: Option<Dialect>) -> [Dialect; 2] {
    let first = known.unwrap_or(Dialect::Lua);
    [first, first.other()]
}

/// A dispatcher call, spelled only once the dialect is known.
enum Cmd<'a> {
    Focus(&'a str),
    MoveWindow(&'a str),
    Fullscreen,
    ExitFullscreen,
}

/// Writes `cmd` in `dialect` into `buf` (cleared first), as an IPC request.
fn write_cmd(buf: &mut String, dialect: Dialect, cmd: &Cmd<'_>) {
    buf.clear();
    buf.push_str("dispatch ");
    let _ = match (dialect, cmd) {
        (Dialect::Lua, Cmd::Focus(address)) => {
            write!(buf, "hl.dsp.focus({{window = \"address:{address}\"}})")
        }
        (Dialect::Classic, Cmd::Focus(address)) => write!(buf, "focuswindow address:{address}"),
        (Dialect::Lua, Cmd::MoveWindow(output)) => {
            write!(buf, "hl.dsp.window.move({{monitor = \"{output}\"}})")
        }
        (Dialect::Classic, Cmd::MoveWindow(output)) => write!(buf, "movewindow mon:{output}"),
        (Dialect::Lua, Cmd::Fullscreen) => {
            write!(buf, "hl.dsp.window.fullscreen({{mode = \"fullscreen\"}})")
        }
        (Dialect::Classic, Cmd::Fullscreen) => write!(buf, "fullscreen 0"),
        (Dialect::Lua, Cmd::ExitFullscreen) => {
            write!(
                buf,
                "hl.dsp.window.fullscreen_state({{internal = 0, client = 0}})"
            )
        }
        (Dialect::Classic, Cmd::ExitFullscreen) => write!(buf, "fullscreenstate 0 0"),
    };
}

/// Sends Hyprland's dispatchers in the one dialect it understands, found on first use.
struct Dispatcher {
    /// Reused for every request.
    buf: String,
    /// The dialect that worked, with the Hyprland instance it worked on.
    known: Option<(Option<OsString>, Dialect)>,
    /// Whether the refusal in progress was already logged.
    warned: bool,
}

impl Dispatcher {
    fn new() -> Self {
        Self {
            buf: String::new(),
            known: None,
            warned: false,
        }
    }

    /// Runs `cmd` on the real Hyprland; whether it took it.
    fn send(&mut self, cmd: &Cmd<'_>) -> bool {
        let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE");
        self.send_with(instance, cmd, &mut |c| request(c))
    }

    /// Runs `cmd` through `ask`. The dialect that worked last is tried first, and the
    /// other one only after a refusal. A different Hyprland instance (it restarted)
    /// forgets the dialect, so it is found again.
    fn send_with(
        &mut self,
        instance: Option<OsString>,
        cmd: &Cmd<'_>,
        ask: &mut dyn FnMut(&str) -> Result<String>,
    ) -> bool {
        let known = match &self.known {
            Some((seen, dialect)) if *seen == instance => Some(*dialect),
            _ => None,
        };
        for dialect in order(known) {
            write_cmd(&mut self.buf, dialect, cmd);
            match ask(&self.buf) {
                Ok(reply) if reply.trim() == "ok" => {
                    self.known = Some((instance, dialect));
                    self.warned = false;
                    return true;
                }
                // The socket itself is gone: the other dialect would fail the same way.
                Err(_) => break,
                Ok(_) => {}
            }
        }
        if !self.warned {
            self.warned = true;
            write_cmd(&mut self.buf, Dialect::Classic, cmd);
            let spelled = self.buf.trim_start_matches("dispatch ");
            warn!("Hyprland refused {spelled:?}");
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    /// A pretend Hyprland that understands one dialect and records every request.
    struct Fake {
        speaks: Dialect,
        seen: Vec<String>,
    }

    impl Fake {
        fn new(speaks: Dialect) -> Self {
            Self {
                speaks,
                seen: Vec::new(),
            }
        }

        fn ask(&mut self, command: &str) -> Result<String> {
            self.seen.push(command.to_owned());
            let lua = command.starts_with("dispatch hl.");
            let ok = lua == (self.speaks == Dialect::Lua);
            Ok(if ok { "ok\n" } else { "unknown dispatcher" }.to_owned())
        }
    }

    fn monitors_of_test() -> Vec<(i64, String, f64)> {
        vec![(0, "DP-1".into(), 1.0), (1, "HDMI-A-1".into(), 1.0)]
    }

    fn one(json: &str) -> Option<(i64, AppWindow)> {
        client(&serde_json::from_str(json).unwrap(), &monitors_of_test())
    }

    #[test]
    fn a_client_is_read_with_either_form_of_fullscreen() {
        let (rank, w) = one(r#"{"address":"0xabc","pid":42,"class":"mpv","monitor":1,
                "fullscreen":2,"focusHistoryID":3}"#)
        .unwrap();
        assert_eq!(rank, 3);
        assert_eq!(
            (w.id.as_str(), w.pid, w.class.as_str()),
            ("0xabc", 42, "mpv")
        );
        assert_eq!(w.output.as_str(), "HDMI-A-1");
        assert!(w.fullscreen && !w.minimised);
        // Newer Hyprland: bit 2 is full screen, so 0 and 1 (maximised) are not, 2 and 3 are.
        for (value, expected) in [(0, false), (1, false), (2, true), (3, true)] {
            let json = format!(
                r#"{{"address":"0x1","pid":1,"class":"a","monitor":0,"fullscreen":{value}}}"#
            );
            assert_eq!(one(&json).unwrap().1.fullscreen, expected, "{value}");
        }
        // Older Hyprland: a boolean.
        for (value, expected) in [("true", true), ("false", false)] {
            let json = format!(
                r#"{{"address":"0x1","pid":1,"class":"a","monitor":0,"fullscreen":{value}}}"#
            );
            assert_eq!(one(&json).unwrap().1.fullscreen, expected, "{value}");
        }
        // Not there, or not a number: not full screen.
        assert!(!fullscreen(None));
        assert!(!fullscreen(Some(&Value::Null)));
        assert!(!fullscreen(Some(&Value::String("2".into()))));
    }

    #[test]
    fn a_client_with_a_missing_field_is_kept_or_skipped_as_before() {
        // Without focusHistoryID, address and fullscreen it is still a window, last in
        // line, with an empty id and not in full screen.
        let (rank, w) = one(r#"{"pid":7,"class":"a","monitor":0}"#).unwrap();
        assert_eq!(rank, i64::MAX);
        assert_eq!(w.id, "");
        assert!(!w.fullscreen);
        // A negative focus history goes last too.
        let (rank, _) = one(r#"{"pid":7,"class":"a","monitor":0,"focusHistoryID":-1}"#).unwrap();
        assert_eq!(rank, i64::MAX);
        // What was skipped before still is: no pid, no class, no monitor, a monitor
        // that is not known.
        assert!(one(r#"{"class":"a","monitor":0}"#).is_none());
        assert!(one(r#"{"pid":7,"monitor":0}"#).is_none());
        assert!(one(r#"{"pid":7,"class":"a"}"#).is_none());
        assert!(one(r#"{"pid":7,"class":"a","monitor":9}"#).is_none());
    }

    #[test]
    fn windows_come_most_recently_focused_first_and_ties_keep_their_order() {
        let clients: Vec<Value> = serde_json::from_str(
            r#"[
              {"address":"0xa","pid":1,"class":"a","monitor":0},
              {"address":"0xb","pid":2,"class":"b","monitor":0,"focusHistoryID":2},
              {"address":"0xc","pid":3,"class":"c","monitor":1,"focusHistoryID":0},
              {"address":"0xd","pid":4,"class":"d","monitor":1,"focusHistoryID":-1},
              {"address":"0xe","pid":5,"class":"e","monitor":0,"focusHistoryID":1},
              {"address":"0xf","pid":6,"class":"f","monitor":7,"focusHistoryID":0}
            ]"#,
        )
        .unwrap();
        let ids: Vec<_> = by_focus(&clients, &monitors_of_test())
            .into_iter()
            .map(|w| w.id)
            .collect();
        // 0xf is on a monitor nobody knows, so it is gone; 0xa and 0xd have no usable
        // history and keep the order they came in.
        assert_eq!(ids, ["0xc", "0xe", "0xb", "0xa", "0xd"]);
    }

    fn sig(name: &str) -> Option<OsString> {
        Some(name.into())
    }

    /// A window taken into a panel full screen goes back full screen; an ordinary one
    /// goes back ordinary. Filling a panel takes it out of full screen first, since
    /// `fullscreen` toggles.
    #[test]
    fn a_window_goes_back_as_it_was_taken() {
        let window = |fullscreen| ActiveWindow {
            id: "0xab".into(),
            width: 800,
            height: 600,
            scale: 1.0,
            output: Some(OutputKey::new("DP-1")),
            fullscreen,
        };
        let sent = |act: &dyn Fn(&mut Send<'_>) -> Result<()>| {
            let mut fake = Fake::new(Dialect::Classic);
            let mut d = Dispatcher::new();
            act(&mut |c| d.send_with(sig("a"), c, &mut |s| fake.ask(s))).unwrap();
            // Only what Hyprland took: the first request of a dialect is refused once.
            fake.seen
                .into_iter()
                .filter(|c| !c.starts_with("dispatch hl."))
                .map(|c| c.trim_start_matches("dispatch ").to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sent(&|s| put_window_back(s, &window(true), "DP-1")),
            [
                "focuswindow address:0xab",
                "fullscreenstate 0 0",
                "focuswindow address:0xab",
                "movewindow mon:DP-1",
                "fullscreenstate 0 0",
                "fullscreen 0",
            ]
        );
        assert_eq!(
            sent(&|s| put_window_back(s, &window(false), "DP-1")),
            [
                "focuswindow address:0xab",
                "fullscreenstate 0 0",
                "focuswindow address:0xab",
                "movewindow mon:DP-1",
            ]
        );
        assert_eq!(
            sent(&|s| move_window(s, &window(true), "HEADLESS-2", true)),
            [
                "focuswindow address:0xab",
                "movewindow mon:HEADLESS-2",
                "fullscreenstate 0 0",
                "fullscreen 0",
            ]
        );
    }

    /// A window that is gone (Hyprland refuses to focus it) is not put back: whatever
    /// window is active stays where it is.
    #[test]
    fn a_window_that_is_gone_is_not_put_back() {
        let w = ActiveWindow {
            id: "0xgone".into(),
            width: 800,
            height: 600,
            scale: 1.0,
            output: Some(OutputKey::new("DP-1")),
            fullscreen: true,
        };
        let mut seen = Vec::new();
        let mut d = Dispatcher::new();
        let mut hyprland = |c: &str| {
            seen.push(c.to_owned());
            Ok(if c.contains("focus") {
                "No such window"
            } else {
                "ok"
            }
            .to_owned())
        };
        let mut send = |c: &Cmd<'_>| d.send_with(sig("a"), c, &mut hyprland);
        assert!(put_window_back(&mut send, &w, "DP-1").is_err());
        assert!(move_window(&mut send, &w, "HEADLESS-2", true).is_err());
        assert!(seen.iter().all(|c| c.contains("focus")), "{seen:?}");
    }

    #[test]
    fn the_active_window_says_whether_it_is_full_screen() {
        let active = |json: &str| {
            active_of(&serde_json::from_str(json).unwrap(), &monitors_of_test()).unwrap()
        };
        let w = active(r#"{"address":"0xab","size":[800,600],"monitor":1,"fullscreen":2}"#);
        assert!(w.fullscreen);
        assert_eq!(w.output.unwrap().as_str(), "HDMI-A-1");
        assert!(
            !active(r#"{"address":"0xab","size":[800,600],"monitor":0,"fullscreen":1}"#).fullscreen
        );
        assert!(!active(r#"{"address":"0xab","size":[800,600],"monitor":0}"#).fullscreen);
        assert!(active_of(&serde_json::from_str("{}").unwrap(), &monitors_of_test()).is_none());
    }

    #[test]
    fn newer_dialect_is_tried_first_when_nothing_is_known() {
        assert_eq!(order(None), [Dialect::Lua, Dialect::Classic]);
        assert_eq!(
            order(Some(Dialect::Classic)),
            [Dialect::Classic, Dialect::Lua]
        );
    }

    #[test]
    fn spells_each_dialect() {
        let mut buf = String::from("stale");
        write_cmd(&mut buf, Dialect::Lua, &Cmd::MoveWindow("DP-1"));
        assert_eq!(buf, "dispatch hl.dsp.window.move({monitor = \"DP-1\"})");
        write_cmd(&mut buf, Dialect::Classic, &Cmd::Focus("0xab"));
        assert_eq!(buf, "dispatch focuswindow address:0xab");
    }

    #[test]
    fn old_hyprland_costs_one_extra_request_only_once() {
        let mut fake = Fake::new(Dialect::Classic);
        let mut d = Dispatcher::new();
        for _ in 0..3 {
            assert!(d.send_with(sig("a"), &Cmd::Fullscreen, &mut |c| fake.ask(c)));
        }
        // Lua refused once, then classic every time.
        assert_eq!(fake.seen.len(), 4);
        assert_eq!(
            fake.seen[0],
            "dispatch hl.dsp.window.fullscreen({mode = \"fullscreen\"})"
        );
        assert!(fake.seen[1..].iter().all(|c| c == "dispatch fullscreen 0"));
    }

    #[test]
    fn new_hyprland_takes_one_request_per_command() {
        let mut fake = Fake::new(Dialect::Lua);
        let mut d = Dispatcher::new();
        for _ in 0..3 {
            assert!(d.send_with(sig("a"), &Cmd::Fullscreen, &mut |c| fake.ask(c)));
        }
        assert_eq!(fake.seen.len(), 3);
    }

    #[test]
    fn a_refused_known_dialect_is_detected_again() {
        let mut fake = Fake::new(Dialect::Lua);
        let mut d = Dispatcher::new();
        assert!(d.send_with(sig("a"), &Cmd::Fullscreen, &mut |c| fake.ask(c)));
        fake.speaks = Dialect::Classic;
        assert!(d.send_with(sig("a"), &Cmd::Fullscreen, &mut |c| fake.ask(c)));
        assert_eq!(d.known, Some((sig("a"), Dialect::Classic)));
        let before = fake.seen.len();
        assert!(d.send_with(sig("a"), &Cmd::Fullscreen, &mut |c| fake.ask(c)));
        assert_eq!(fake.seen.len(), before + 1);
    }

    #[test]
    fn a_restarted_hyprland_is_detected_again() {
        let mut fake = Fake::new(Dialect::Classic);
        let mut d = Dispatcher::new();
        assert!(d.send_with(sig("old"), &Cmd::Fullscreen, &mut |c| fake.ask(c)));
        fake.speaks = Dialect::Lua;
        fake.seen.clear();
        assert!(d.send_with(sig("new"), &Cmd::Fullscreen, &mut |c| fake.ask(c)));
        // Started with the newer dialect, not with the one the old instance used.
        assert!(fake.seen[0].starts_with("dispatch hl."));
        assert_eq!(fake.seen.len(), 1);
        assert_eq!(d.known, Some((sig("new"), Dialect::Lua)));
    }

    #[test]
    fn neither_dialect_works_warns_once() {
        let mut d = Dispatcher::new();
        let mut asked = 0;
        let mut refuse = |_: &str| {
            asked += 1;
            Ok("error".to_owned())
        };
        assert!(!d.send_with(sig("a"), &Cmd::Fullscreen, &mut refuse));
        assert!(d.warned);
        assert!(!d.send_with(sig("a"), &Cmd::Fullscreen, &mut refuse));
        assert!(d.warned);
        assert_eq!(d.known, None);
        assert_eq!(asked, 4);
        // Working again, it may warn again later.
        assert!(d.send_with(sig("a"), &Cmd::Fullscreen, &mut |_| Ok("ok".to_owned())));
        assert!(!d.warned);
    }

    #[test]
    fn a_dead_socket_is_not_retried_in_the_other_dialect() {
        let mut d = Dispatcher::new();
        let mut asked = 0;
        let mut gone = |_: &str| {
            asked += 1;
            Err(anyhow!("no socket"))
        };
        assert!(!d.send_with(sig("a"), &Cmd::Fullscreen, &mut gone));
        assert_eq!(asked, 1);
        assert_eq!(d.known, None);
    }
}
