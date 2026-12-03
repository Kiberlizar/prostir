//! Sway's windows, from its tree (`GET_TREE`): the active one, every window, moving one
//! to an output and back, and which window panels have no window left.
//!
//! The tree is root, outputs, workspaces, then containers; a window is a container
//! with a process (`pid`). Windows in the scratchpad (the workspace `__i3_scratch` of
//! the output `__i3`) are hidden: minimised, for the core. Sway keeps no history of
//! focus, only each container's `focus` (its children, the most recently focused
//! first): walking the tree in that order gives the windows about as they were used.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use serde_json::Value;

use super::ipc::{Client, GET_OUTPUTS, GET_TREE, quoted};
use super::parse_outputs;
use crate::platform::linux::wlroots;
use crate::platform::{ActiveWindow, AppWindow, OutputKey, WindowList, Windows};

/// The output that holds the scratchpad.
const SCRATCH_OUTPUT: &str = "__i3";

/// A window as found in the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Sway's container id.
    pub id: i64,
    pub pid: u32,
    /// Its `app_id`, or the X11 class of an Xwayland window.
    pub class: String,
    /// The output it is on (for a hidden one, the output with the focus, where it
    /// shows again); its scale.
    pub output: String,
    pub scale: f64,
    /// Its size on the desktop, in logical pixels.
    pub width: i32,
    pub height: i32,
    pub focused: bool,
    pub fullscreen: bool,
    pub hidden: bool,
}

impl Found {
    fn app_window(&self) -> AppWindow {
        AppWindow {
            id: self.id.to_string(),
            pid: self.pid,
            class: self.class.clone(),
            output: OutputKey::new(self.output.clone()),
            fullscreen: self.fullscreen,
            minimised: self.hidden,
        }
    }
}

/// A node's children (tiled and floating), the most recently focused first: those
/// its `focus` names in that order, then the others as they come.
fn children(node: &Value) -> Vec<&Value> {
    let all: Vec<&Value> = ["nodes", "floating_nodes"]
        .iter()
        .filter_map(|k| node.get(*k).and_then(Value::as_array))
        .flatten()
        .collect();
    let order: Vec<i64> = node
        .get("focus")
        .and_then(Value::as_array)
        .map(|f| f.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let id = |n: &Value| n.get("id").and_then(Value::as_i64);
    let mut sorted: Vec<&Value> = order
        .iter()
        .filter_map(|o| all.iter().find(|n| id(n) == Some(*o)).copied())
        .collect();
    for n in &all {
        if !id(n).is_some_and(|i| order.contains(&i)) {
            sorted.push(n);
        }
    }
    sorted
}

fn is_output(node: &Value) -> bool {
    node.get("type").and_then(Value::as_str) == Some("output")
}

fn name(node: &Value) -> Option<&str> {
    node.get("name").and_then(Value::as_str)
}

/// The output with the focus: the first of the root's `focus` that is a real output.
fn focused_output(tree: &Value) -> Option<&Value> {
    children(tree)
        .into_iter()
        .find(|o| is_output(o) && name(o) != Some(SCRATCH_OUTPUT))
}

/// Every window of `tree`, the most recently focused first (see the module).
pub fn windows_of(tree: &Value) -> Vec<Found> {
    let focused = focused_output(tree);
    let mut found = Vec::new();
    for output in children(tree) {
        if !is_output(output) {
            continue;
        }
        let hidden = name(output) == Some(SCRATCH_OUTPUT);
        // A hidden window shows again on the output with the focus.
        let shown_on = if hidden { focused } else { Some(output) };
        let Some(on) = shown_on.and_then(name) else {
            continue;
        };
        let scale = shown_on
            .and_then(|o| o.get("scale"))
            .and_then(Value::as_f64)
            .filter(|s| *s > 0.0)
            .unwrap_or(1.0);
        collect(output, on, scale, hidden, &mut found);
    }
    found
}

fn collect(node: &Value, output: &str, scale: f64, hidden: bool, found: &mut Vec<Found>) {
    if let Some(w) = window(node, output, scale, hidden) {
        found.push(w);
    }
    for child in children(node) {
        collect(child, output, scale, hidden, found);
    }
}

/// A container with a process and a class as a window; `None` for anything else.
fn window(node: &Value, output: &str, scale: f64, hidden: bool) -> Option<Found> {
    let pid = u32::try_from(node.get("pid")?.as_i64()?).ok()?;
    let text = |v: Option<&Value>| {
        v.and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let class = text(node.get("app_id"))
        .or_else(|| text(node.get("window_properties").and_then(|p| p.get("class"))))?;
    let rect = node.get("rect");
    let side = |k: &str| {
        rect.and_then(|r| r.get(k))
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32
    };
    Some(Found {
        id: node.get("id")?.as_i64()?,
        pid,
        class,
        output: output.to_owned(),
        scale,
        width: side("width"),
        height: side("height"),
        focused: node.get("focused").and_then(Value::as_bool) == Some(true),
        // 1: full screen on its workspace, 2: across every output.
        fullscreen: matches!(
            node.get("fullscreen_mode").and_then(Value::as_i64),
            Some(1 | 2)
        ),
        hidden,
    })
}

/// The window with the keyboard, unless it is hidden.
pub fn active_of(tree: &Value) -> Option<ActiveWindow> {
    let w = windows_of(tree)
        .into_iter()
        .find(|w| w.focused && !w.hidden)?;
    Some(ActiveWindow {
        id: w.id.to_string(),
        width: w.width,
        height: w.height,
        scale: w.scale,
        output: Some(OutputKey::new(w.output)),
        fullscreen: w.fullscreen,
    })
}

/// Panel outputs (of `panels`) with no window on them in `tree`; one not in the tree
/// is gone, so has none.
pub fn vacated_of(tree: &Value, panels: &[OutputKey]) -> Vec<OutputKey> {
    let windows = windows_of(tree);
    panels
        .iter()
        .filter(|p| !windows.iter().any(|w| !w.hidden && w.output == p.as_str()))
        .cloned()
        .collect()
}

/// The commands that move window `id` to `output`, and with `fill` make it full
/// screen there, in one request.
pub fn move_commands(id: &str, output: &str, fill: bool) -> String {
    let mut c = format!("[con_id={id}] move container to output {}", quoted(output));
    if fill {
        let _ = write!(c, "; [con_id={id}] fullscreen enable");
    }
    c
}

/// The commands that put window `id` back on `output` as an ordinary window, and with
/// `fullscreen` full screen again there, as it was when taken.
pub fn put_back_commands(id: &str, output: &str, fullscreen: bool) -> String {
    let mut c = format!(
        "[con_id={id}] fullscreen disable; [con_id={id}] move container to output {}",
        quoted(output)
    );
    if fullscreen {
        let _ = write!(c, "; [con_id={id}] fullscreen enable");
    }
    c
}

/// A container id as Sway's criteria take it: digits only.
fn con_id(w: &ActiveWindow) -> Result<&str> {
    anyhow::ensure!(
        !w.id.is_empty() && w.id.bytes().all(|b| b.is_ascii_digit()),
        "not a window of Sway's: {:?}",
        w.id
    );
    Ok(&w.id)
}

/// Sway's windows, for the core.
pub struct SwayWindows {
    client: Client,
    list: Arc<SwayWindowList>,
}

impl SwayWindows {
    pub fn new(client: Client) -> Self {
        Self {
            list: Arc::new(SwayWindowList {
                client: client.clone(),
            }),
            client,
        }
    }

    fn tree(&self) -> Option<Value> {
        self.client.get(GET_TREE).ok()
    }
}

impl Windows for SwayWindows {
    fn active(&mut self) -> Option<ActiveWindow> {
        active_of(&self.tree()?)
    }

    /// The output with the keyboard's focus (with Sway's usual `focus_follows_mouse
    /// yes`, the one the mouse went to last).
    fn active_output(&mut self) -> Option<OutputKey> {
        let outputs = parse_outputs(&self.client.get(GET_OUTPUTS).ok()?);
        outputs
            .into_iter()
            .find(|h| h.focused)
            .map(|h| OutputKey::new(h.name))
    }

    fn move_to(&mut self, w: &ActiveWindow, output: &OutputKey, fill: bool) -> Result<()> {
        self.client
            .run(&move_commands(con_id(w)?, output.as_str(), fill))
    }

    fn put_back(&mut self, w: &ActiveWindow, output: &OutputKey) -> Result<()> {
        self.client.run(&put_back_commands(
            con_id(w)?,
            output.as_str(),
            w.fullscreen,
        ))
    }

    fn vacated(&mut self, panels: &[OutputKey]) -> Vec<OutputKey> {
        if panels.is_empty() {
            return Vec::new();
        }
        // Sway not answering is no reason to close a panel.
        self.tree()
            .map(|t| vacated_of(&t, panels))
            .unwrap_or_default()
    }

    fn screenshot(&mut self, output: Option<&OutputKey>) -> Result<PathBuf> {
        wlroots::screenshot(output)
    }

    fn list(&self) -> Arc<dyn WindowList> {
        self.list.clone()
    }
}

/// Every window, asked of Sway from any thread.
struct SwayWindowList {
    client: Client,
}

impl WindowList for SwayWindowList {
    fn all(&self) -> Option<Vec<AppWindow>> {
        let tree = self.client.get(GET_TREE).ok()?;
        Some(windows_of(&tree).iter().map(Found::app_window).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Trees Sway answered in containers (`fixtures/`): a window on the second output,
    /// the same full screen, and in the scratchpad.
    fn fixture(version: &str, name: &str) -> Value {
        let text = match (version, name) {
            ("1.10.1", "tree") => include_str!("fixtures/1.10.1/tree.json"),
            ("1.11", "tree") => include_str!("fixtures/1.11/tree.json"),
            ("1.11", "tree-fullscreen") => include_str!("fixtures/1.11/tree-fullscreen.json"),
            ("1.11", "tree-scratchpad") => include_str!("fixtures/1.11/tree-scratchpad.json"),
            ("1.12", "tree") => include_str!("fixtures/1.12/tree.json"),
            ("1.12", "tree-fullscreen") => include_str!("fixtures/1.12/tree-fullscreen.json"),
            ("1.12", "tree-scratchpad") => include_str!("fixtures/1.12/tree-scratchpad.json"),
            _ => unreachable!(),
        };
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_window_and_its_output() {
        let windows = windows_of(&fixture("1.11", "tree"));
        assert_eq!(windows.len(), 1);
        let w = &windows[0];
        assert_eq!((w.id, w.pid, w.class.as_str()), (7, 73, "gst-launch-1.0"));
        assert_eq!((w.output.as_str(), w.scale), ("HEADLESS-2", 1.25));
        assert!(w.focused && !w.fullscreen && !w.hidden);
        let active = active_of(&fixture("1.11", "tree")).unwrap();
        assert_eq!(active.id, "7");
        assert!(!active.fullscreen);
        assert_eq!((active.width, active.height), (2048, 1125));
        assert_eq!(active.output.unwrap().as_str(), "HEADLESS-2");
        let old = windows_of(&fixture("1.10.1", "tree"));
        assert_eq!(old[0].output, "HEADLESS-1");
        assert_eq!(windows_of(&fixture("1.12", "tree")).len(), 1);
    }

    #[test]
    fn full_screen_and_hidden_windows() {
        for v in ["1.11", "1.12"] {
            let full = windows_of(&fixture(v, "tree-fullscreen"));
            assert!(full[0].fullscreen, "{v}");
            let hidden = windows_of(&fixture(v, "tree-scratchpad"));
            assert!(hidden[0].hidden && !hidden[0].fullscreen, "{v}");
            assert!(hidden[0].app_window().minimised);
            // Hidden, it has not the keyboard, and shows again where the focus is.
            assert!(active_of(&fixture(v, "tree-scratchpad")).is_none(), "{v}");
        }
        // The active window full screen: taken into a panel so, it is given back so.
        let active = active_of(&fixture("1.11", "tree-fullscreen")).unwrap();
        assert!(active.fullscreen);
        assert_eq!(
            windows_of(&fixture("1.11", "tree-scratchpad"))[0].output,
            "HEADLESS-2"
        );
        assert_eq!(
            windows_of(&fixture("1.12", "tree-scratchpad"))[0].output,
            "HEADLESS-1"
        );
    }

    #[test]
    fn a_panel_with_no_window_left_is_vacated() {
        let panels = [OutputKey::new("HEADLESS-2"), OutputKey::new("HEADLESS-9")];
        let gone: Vec<String> = vacated_of(&fixture("1.11", "tree"), &panels)
            .iter()
            .map(OutputKey::to_string)
            .collect();
        assert_eq!(gone, ["HEADLESS-9"]);
        // The window went to the scratchpad: the panel is empty.
        assert_eq!(
            vacated_of(&fixture("1.11", "tree-scratchpad"), &panels).len(),
            2
        );
    }

    /// Each container's `focus` orders its children; an Xwayland window has its X11
    /// class; a container with no process is no window.
    #[test]
    fn windows_come_in_the_order_of_focus() {
        let tree = json!({"id": 1, "type": "root", "focus": [3, 2], "nodes": [
            {"id": 2, "type": "output", "name": "DP-1", "scale": 2.0, "focus": [20], "nodes": [
                {"id": 20, "type": "workspace", "name": "1", "focus": [22, 21], "nodes": [
                    {"id": 21, "type": "con", "pid": 100, "app_id": "foot",
                     "rect": {"width": 800, "height": 600}},
                    {"id": 22, "type": "con", "pid": 101, "app_id": null,
                     "window_properties": {"class": "Steam"}, "fullscreen_mode": 2}
                ], "floating_nodes": [
                    {"id": 23, "type": "floating_con", "pid": 102, "app_id": "mpv"}
                ]}
            ]},
            {"id": 3, "type": "output", "name": "HEADLESS-1", "focus": [30], "nodes": [
                {"id": 30, "type": "workspace", "name": "2", "focus": [31], "nodes": [
                    {"id": 31, "type": "con", "focus": [32], "nodes": [
                        {"id": 32, "type": "con", "pid": 103, "app_id": "firefox",
                         "focused": true}
                    ]}
                ]}
            ]}
        ]});
        let found = windows_of(&tree);
        let ids: Vec<i64> = found.iter().map(|w| w.id).collect();
        assert_eq!(ids, [32, 22, 21, 23]);
        assert_eq!(found[1].class, "Steam");
        assert!(found[1].fullscreen);
        assert_eq!((found[2].output.as_str(), found[2].scale), ("DP-1", 2.0));
        let active = active_of(&tree).unwrap();
        assert_eq!(active.output.unwrap().as_str(), "HEADLESS-1");
        // Not a window: no process, or neither an app id nor a class.
        let bare = json!({"id": 9, "type": "con", "app_id": "x"});
        assert!(window(&bare, "DP-1", 1.0, false).is_none());
        let nameless = json!({"id": 9, "type": "con", "pid": 5, "app_id": " "});
        assert!(window(&nameless, "DP-1", 1.0, false).is_none());
    }

    #[test]
    fn moves_with_one_request() {
        assert_eq!(
            move_commands("7", "HEADLESS-2", true),
            r#"[con_id=7] move container to output "HEADLESS-2"; [con_id=7] fullscreen enable"#
        );
        assert_eq!(
            move_commands("7", "HEADLESS-2", false),
            r#"[con_id=7] move container to output "HEADLESS-2""#
        );
        assert_eq!(
            put_back_commands("7", "DP-1", false),
            r#"[con_id=7] fullscreen disable; [con_id=7] move container to output "DP-1""#
        );
        // Taken full screen, it goes back full screen.
        assert_eq!(
            put_back_commands("7", "DP-1", true),
            "[con_id=7] fullscreen disable; [con_id=7] move container to output \"DP-1\"; \
             [con_id=7] fullscreen enable"
        );
        let w = |id: &str| ActiveWindow {
            id: id.into(),
            width: 1,
            height: 1,
            scale: 1.0,
            output: None,
            fullscreen: false,
        };
        assert!(con_id(&w("42")).is_ok());
        assert!(con_id(&w("")).is_err());
        assert!(con_id(&w("7] kill; [con_id=8")).is_err());
    }
}
