//! KDE's windows. KWin has no query for them, so a small KWin script does the work
//! and reports back over D-Bus to `io.github.prostir_app.Prostir.Host`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, bail};
use log::warn;

use crate::platform::linux::screenshot;
use crate::platform::{ActiveWindow, AppWindow, OutputKey, Pointer, WindowList, Windows};

/// KDE's windows and mouse, for the core.
pub struct KdeWindows {
    /// The session bus, to ask KWin for its active output.
    bus: Option<zbus::blocking::Connection>,
    scripts: Arc<Scripts>,
}

impl KdeWindows {
    pub fn new() -> Self {
        Self {
            bus: zbus::blocking::Connection::session().ok(),
            scripts: Arc::new(Scripts::default()),
        }
    }
}

impl Windows for KdeWindows {
    fn active(&mut self) -> Option<ActiveWindow> {
        self.scripts.active()
    }

    /// KWin's active output: the one with the mouse, or with the focused window,
    /// depending on the KDE setting.
    fn active_output(&mut self) -> Option<OutputKey> {
        let reply = self
            .bus
            .as_ref()?
            .call_method(
                Some("org.kde.KWin"),
                "/KWin",
                Some("org.kde.KWin"),
                "activeOutputName",
                &(),
            )
            .ok()?;
        reply
            .body()
            .deserialize::<String>()
            .ok()
            .map(OutputKey::new)
    }

    fn move_to(&mut self, w: &ActiveWindow, output: &OutputKey, fill: bool) -> Result<()> {
        move_to(w, output.as_str(), fill)
    }

    fn put_back(&mut self, w: &ActiveWindow, output: &OutputKey) -> Result<()> {
        put_back(w, output.as_str())
    }

    fn forget_panel(&mut self, output: &OutputKey) {
        kwin_unload(&format!("prostir-panel-{output}"));
    }

    /// KWin reports by itself which panels lost their window.
    fn vacated(&mut self, _panels: &[OutputKey]) -> Vec<OutputKey> {
        self.scripts
            .vacated()
            .into_iter()
            .map(OutputKey::new)
            .collect()
    }

    /// Spectacle takes the whole desktop: it cannot take one output by name.
    fn screenshot(&mut self, _output: Option<&OutputKey>) -> Result<PathBuf> {
        let mut cmd = std::process::Command::new("spectacle");
        cmd.args(["--background", "--nonotify", "--fullscreen", "--output"]);
        screenshot::take("spectacle", cmd)
    }

    fn list(&self) -> Arc<dyn WindowList> {
        self.scripts.clone()
    }
}

impl Pointer for KdeWindows {
    fn position(&mut self) -> Option<(i32, i32)> {
        self.scripts.cursor()
    }
}

/// Every window, asked of KWin from any thread.
impl WindowList for Scripts {
    fn all(&self) -> Option<Vec<AppWindow>> {
        self.all_windows()
    }
}

/// The KWin scripts that report back, and the D-Bus service they report to, while KDE
/// is the desktop. The service goes with them, so no name stays on the bus without a
/// session.
#[derive(Default)]
struct Scripts {
    /// The service KWin scripts call, offered on first use.
    service: Mutex<Option<Arc<Service>>>,
    /// The service could not be offered (said once in the log; tried again later).
    refused: AtomicBool,
    /// Panel reports read while waiting for something else.
    stash: Mutex<Vec<String>>,
}

struct Service {
    _bus: zbus::blocking::Connection,
    reports: Mutex<Receiver<Report>>,
}

/// What the KWin scripts report.
enum Report {
    Window(Option<ActiveWindow>),
    /// The mouse position, logical desktop pixels.
    Cursor(i32, i32),
    /// A window on a panel output closed or left it: the output name.
    Left(String),
    /// Every window, topmost first, one per line, tab-separated (see [`windows_script`]).
    Windows(String),
}

impl Scripts {
    fn active(&self) -> Option<ActiveWindow> {
        self.ask_kwin(&active_script(), |r| match r {
            Report::Window(w) => Some(w.clone()),
            _ => None,
        })
        .flatten()
    }

    /// Where the mouse is on the desktop (logical pixels).
    fn cursor(&self) -> Option<(i32, i32)> {
        let script = format!(
            "callDBus('{BUS}', '{PATH}', '{BUS}', 'Cursor',
                  Math.round(workspace.cursorPos.x), Math.round(workspace.cursorPos.y));"
        );
        self.ask_kwin(&script, |r| match r {
            Report::Cursor(x, y) => Some((*x, *y)),
            _ => None,
        })
    }

    /// Every normal window, topmost first; `None` when KWin did not answer.
    fn all_windows(&self) -> Option<Vec<AppWindow>> {
        self.ask_kwin(&windows_script(), |r| match r {
            Report::Windows(list) => Some(parse_windows(list)),
            _ => None,
        })
    }

    /// Panel outputs whose window closed or left since the last call (KWin reports by
    /// itself).
    fn vacated(&self) -> Vec<String> {
        let Some(service) = self.reports() else {
            return Vec::new();
        };
        // Busy asking KWin something (the sound watcher, say): next time. This runs on the
        // session loop, which must not wait for it.
        let Ok(rx) = service.reports.try_lock() else {
            return Vec::new();
        };
        let mut out = std::mem::take(&mut *self.stash.lock().unwrap());
        while let Ok(r) = rx.try_recv() {
            if let Report::Left(name) = r
                && !out.contains(&name)
            {
                out.push(name);
            }
        }
        out
    }

    /// The D-Bus service KWin scripts call, offered on first use (and again after it could
    /// not be).
    fn reports(&self) -> Option<Arc<Service>> {
        let mut service = self.service.lock().unwrap();
        if service.is_none() {
            let (tx, rx) = sync_channel(16);
            // A desktop just gone may hold the name a moment longer (its last report
            // still read on another thread): the newest desktop takes it over.
            let offered = zbus::blocking::connection::Builder::session()
                .map(|b| b.allow_name_replacements(true).replace_existing_names(true))
                .and_then(|b| b.name(BUS))
                .and_then(|b| b.serve_at(PATH, Host(tx)))
                .and_then(zbus::blocking::connection::Builder::build);
            match offered {
                Ok(bus) => {
                    *service = Some(Arc::new(Service {
                        _bus: bus,
                        reports: Mutex::new(rx),
                    }));
                }
                Err(e) => {
                    if !self.refused.swap(true, Ordering::Relaxed) {
                        warn!("cannot offer {BUS} on D-Bus: {e}");
                    }
                    return None;
                }
            }
        }
        service.clone()
    }

    /// Runs a KWin script that reports back, and waits (up to 2 s) for the report
    /// `pick` accepts. Panel reports that arrive meanwhile are kept for
    /// [`Scripts::vacated`].
    fn ask_kwin<T>(&self, script: &str, pick: impl Fn(&Report) -> Option<T>) -> Option<T> {
        let service = self.reports()?;
        let rx = service.reports.lock().unwrap();
        let mut keep = Vec::new();
        // Drop anything stale before asking.
        while let Ok(r) = rx.try_recv() {
            keep.push(r);
        }
        keep.retain(|r| matches!(r, Report::Left(_)));
        if let Err(e) = kwin_run("prostir-ask", script, true) {
            warn!("KWin script: {e:#}");
            return None;
        }
        let mut found = None;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(r) => match pick(&r) {
                    Some(v) => {
                        found = Some(v);
                        break;
                    }
                    None => keep.push(r),
                },
                Err(_) => break,
            }
        }
        drop(rx);
        for r in keep {
            if let Report::Left(name) = r {
                self.stash.lock().unwrap().push(name);
            }
        }
        found
    }
}

/// The KWin script that reports the active window (see [`Host::window`]).
fn active_script() -> String {
    format!(
        "const w = workspace.activeWindow;
         if (w && w.normalWindow) {{
           const g = w.frameGeometry;
           callDBus('{BUS}', '{PATH}', '{BUS}', 'Window', w.internalId.toString(),
                    Math.round(g.width), Math.round(g.height),
                    Math.round((w.output ? w.output.devicePixelRatio : 1) * 1000),
                    w.output ? w.output.name : '', w.fullScreen ? 1 : 0);
         }} else {{
           callDBus('{BUS}', '{PATH}', '{BUS}', 'Window', '', 0, 0, 1000, '', 0);
         }}"
    )
}

/// The KWin script that reports every normal window, topmost first, as lines of
/// `id`, `pid`, `class`, `output`, `fullscreen` (1 or 0) and `minimised` (1 or 0)
/// separated by tabs. It never reports a window's title.
fn windows_script() -> String {
    format!(
        "var lines = [];
         var seen = {{}};
         function add(w) {{
           if (!w || !w.normalWindow || !w.output) return;
           // KWin gives every window an internalId; empty only keeps a window that has
           // none from being left out.
           var id = w.internalId ? w.internalId.toString() : '';
           if (id !== '') {{
             if (seen[id]) return;
             seen[id] = true;
           }}
           // A property KWin does not have reads as false (and an empty one is empty).
           lines.push([id, w.pid, w.resourceClass, w.output.name,
                       w.fullScreen ? 1 : 0, w.minimized ? 1 : 0].join('\\t'));
         }}
         // The stacking order has the bottom window first. A window it leaves out goes
         // last, so that none is lost.
         var order = workspace.stackingOrder || [];
         for (var i = order.length - 1; i >= 0; i--) add(order[i]);
         workspace.windowList().forEach(function (w) {{ add(w); }});
         callDBus('{BUS}', '{PATH}', '{BUS}', 'Windows', lines.join('\\n'));"
    )
}

/// The windows of a report of [`windows_script`], in its order. A line that cannot be
/// read is skipped; a flag that is not there is false.
fn parse_windows(list: &str) -> Vec<AppWindow> {
    list.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let id = f.next()?.to_owned();
            let pid = f.next()?.parse().ok()?;
            let class = f.next()?.to_owned();
            let output = OutputKey::new(f.next()?);
            let flag = |v: Option<&str>| v == Some("1");
            let fullscreen = flag(f.next());
            let minimised = flag(f.next());
            Some(AppWindow {
                id,
                pid,
                class,
                output,
                fullscreen,
                minimised,
            })
        })
        .collect()
}

/// Moves window `w` to `output`; `fill`: full screen there (a window panel).
fn move_to(w: &ActiveWindow, output: &str, fill: bool) -> Result<()> {
    let script = move_script(&w.id, output, fill);
    // A panel's script stays loaded to watch its window; others are done at once.
    let name = if fill {
        format!("prostir-panel-{output}")
    } else {
        "prostir-move".to_owned()
    };
    kwin_run(&name, &script, !fill)
}

/// The KWin script that moves window `id` to `output` (and, with `fill`, makes it
/// full screen there and reports when it closes or leaves).
fn move_script(id: &str, output: &str, fill: bool) -> String {
    let id = js_string(id);
    let output_js = js_string(output);
    let fill_js = if fill {
        // Report when the window closes or leaves, so the panel goes away with it.
        format!(
            "win.fullScreen = true;
             const report = function () {{
               callDBus('{BUS}', '{PATH}', '{BUS}', 'Left', {output_js});
             }};
             win.closed.connect(report);
             win.outputChanged.connect(function () {{
               if (!win.output || win.output.name !== {output_js}) report();
             }});"
        )
    } else {
        String::new()
    };
    format!(
        "const win = workspace.windowList().find(function (w) {{
           return w.internalId.toString() === {id};
         }});
         function place() {{
           const out = workspace.screens.find(function (s) {{ return s.name === {output_js}; }});
           if (!out || !win) return false;
           workspace.sendClientToScreen(win, out);
           {fill_js}
           return true;
         }}
         // A new output can appear a moment later: try again when it does.
         if (!place()) {{
           const retry = function () {{
             if (place()) workspace.screensChanged.disconnect(retry);
           }};
           workspace.screensChanged.connect(retry);
         }}"
    )
}

/// Puts window `w` back on `output` as it was when taken: an ordinary window, or full
/// screen where `w.fullscreen`.
fn put_back(w: &ActiveWindow, output: &str) -> Result<()> {
    kwin_run(
        "prostir-put-back",
        &put_back_script(&w.id, output, w.fullscreen),
        true,
    )
}

/// The KWin script that puts window `id` back on `output`, out of the panel's full
/// screen, and with `fullscreen` full screen again there.
fn put_back_script(id: &str, output: &str, fullscreen: bool) -> String {
    format!(
        "const win = workspace.windowList().find(function (w) {{
           return w.internalId.toString() === {id};
         }});
         const out = workspace.screens.find(function (s) {{ return s.name === {output}; }});
         if (win) {{
           win.fullScreen = false;
           if (out) workspace.sendClientToScreen(win, out);
           win.fullScreen = {fullscreen};
         }}",
        id = js_string(id),
        output = js_string(output),
    )
}

const BUS: &str = "io.github.prostir_app.Prostir.Host";
const PATH: &str = "/io/github/prostir_app/Prostir/Host";

struct Host(SyncSender<Report>);

#[zbus::interface(name = "io.github.prostir_app.Prostir.Host")]
impl Host {
    /// The active window: KWin id (empty: none), logical size, the output's scale in
    /// thousandths (a whole number: KWin sends a scale of 1 as an integer, which
    /// would not match a `double`), output name, full screen (1 or 0).
    fn window(
        &self,
        id: String,
        width: i32,
        height: i32,
        scale_milli: i32,
        output: String,
        fullscreen: i32,
    ) {
        let w = (!id.is_empty()).then_some(ActiveWindow {
            id,
            width,
            height,
            scale: f64::from(scale_milli.max(250)) / 1000.0,
            output: (!output.is_empty()).then(|| OutputKey::new(output)),
            fullscreen: fullscreen != 0,
        });
        let _ = self.0.try_send(Report::Window(w));
    }

    /// Every window, topmost first, one per line (see [`windows_script`]).
    fn windows(&self, list: String) {
        let _ = self.0.try_send(Report::Windows(list));
    }

    /// The mouse position.
    fn cursor(&self, x: i32, y: i32) {
        let _ = self.0.try_send(Report::Cursor(x, y));
    }

    /// The window of panel `output` closed or moved away.
    fn left(&self, output: String) {
        let _ = self.0.try_send(Report::Left(output));
    }
}

/// Loads and runs a KWin script; `once`: unloaded right after it ran.
fn kwin_run(name: &str, source: &str, once: bool) -> Result<()> {
    let path = crate::platform::linux::system::runtime_dir().join(format!("{name}.js"));
    std::fs::write(&path, source)?;
    let bus = zbus::blocking::Connection::session()?;
    kwin_unload(name);
    let reply = bus.call_method(
        Some("org.kde.KWin"),
        "/Scripting",
        Some("org.kde.kwin.Scripting"),
        "loadScript",
        &(path.to_string_lossy().as_ref(), name),
    )?;
    let id: i32 = reply.body().deserialize()?;
    if id < 0 {
        bail!("KWin did not load the script");
    }
    bus.call_method(
        Some("org.kde.KWin"),
        format!("/Scripting/Script{id}").as_str(),
        Some("org.kde.kwin.Script"),
        "run",
        &(),
    )?;
    if once {
        // Give it a moment to run before it is unloaded.
        std::thread::sleep(Duration::from_millis(150));
        kwin_unload(name);
    }
    Ok(())
}

fn kwin_unload(name: &str) {
    if let Ok(bus) = zbus::blocking::Connection::session() {
        let _ = bus.call_method(
            Some("org.kde.KWin"),
            "/Scripting",
            Some("org.kde.kwin.Scripting"),
            "unloadScript",
            &(name,),
        );
    }
}

/// A JavaScript string literal.
fn js_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generated KWin scripts are valid JavaScript (checked with Node, if present).
    #[test]
    fn kwin_scripts_parse() {
        let dir = std::env::temp_dir().join(format!("prostir-js-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, fill) in [false, true].into_iter().enumerate() {
            let script = move_script("{1234-abcd}", "Virtual-Prostir-11", fill);
            // KWin's globals, for the syntax check only.
            let path = dir.join(format!("move{i}.js"));
            std::fs::write(&path, &script).unwrap();
            match std::process::Command::new("node")
                .arg("--check")
                .arg(&path)
                .status()
            {
                Ok(status) => assert!(status.success(), "invalid JavaScript:\n{script}"),
                Err(_) => return, // no Node: nothing to check with
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The windows script is valid JavaScript (checked with Node, if present).
    #[test]
    fn windows_script_parses() {
        let dir = scratch("parse");
        let path = dir.join("windows.js");
        std::fs::write(&path, windows_script()).unwrap();
        if let Ok(status) = std::process::Command::new("node")
            .arg("--check")
            .arg(&path)
            .status()
        {
            assert!(
                status.success(),
                "invalid JavaScript:\n{}",
                windows_script()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The windows script, run by Node against a pretend KWin: the topmost window comes
    /// first, a window the stacking order leaves out comes last, windows that are not
    /// normal are left out, and a property that is missing reads as false.
    #[test]
    fn windows_script_lists_the_top_window_first() {
        let dir = scratch("order");
        let path = dir.join("windows.js");
        // Bottom first, as `workspace.stackingOrder` has them.
        let pretend = "
            function win(id, pid, cls, out, extra) {
              var w = { internalId: { toString: function () { return id; } },
                        pid: pid, resourceClass: cls, output: { name: out },
                        normalWindow: true, caption: 'a secret title' };
              for (var k in extra) w[k] = extra[k];
              return w;
            }
            var bottom = win('{b}', 10, 'bottom', 'DP-1', { minimized: true });
            var middle = win('{m}', 20, 'middle', 'DP-2', { fullScreen: true });
            var top = win('{t}', 30, 'top', 'DP-1', {});
            var dialog = win('{d}', 40, 'dialog', 'DP-1', { normalWindow: false });
            var loose = win('{l}', 50, 'loose', 'DP-2', {});
            var workspace = {
              stackingOrder: [bottom, middle, dialog, top],
              windowList: function () { return [bottom, loose, top, dialog, middle]; },
            };
            function callDBus(bus, path, iface, method, list) {
              process.stdout.write(list);
            }
        ";
        std::fs::write(&path, format!("{pretend}\n{}", windows_script())).unwrap();
        // No Node: nothing to run it with.
        let Ok(out) = std::process::Command::new("node").arg(&path).output() else {
            return;
        };
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report = String::from_utf8(out.stdout).unwrap();
        assert!(!report.contains("secret"), "a title was reported");
        let listed: Vec<_> = parse_windows(&report)
            .into_iter()
            .map(|w| (w.id, w.fullscreen, w.minimised))
            .collect();
        let expected: Vec<(String, bool, bool)> = [
            ("{t}", false, false),
            ("{m}", true, false),
            ("{b}", false, true),
            ("{l}", false, false),
        ]
        .map(|(id, f, m)| (id.to_owned(), f, m))
        .to_vec();
        assert_eq!(listed, expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Runs `script` with Node after `pretend` (a made-up KWin): what it printed, or
    /// `None` without Node.
    fn node_run(name: &str, pretend: &str, script: &str) -> Option<String> {
        let dir = scratch(name);
        let path = dir.join("script.js");
        std::fs::write(&path, format!("{pretend}\n{script}")).unwrap();
        let out = std::process::Command::new("node")
            .arg(&path)
            .output()
            .ok()?;
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Some(String::from_utf8(out.stdout).unwrap())
    }

    /// The active window says whether it is full screen, so a panel gives it back so.
    #[test]
    fn the_active_window_says_whether_it_is_full_screen() {
        for (full, expected) in [("true", 1), ("false", 0), ("undefined", 0)] {
            let pretend = format!(
                "var workspace = {{ activeWindow: {{
                   internalId: {{ toString: function () {{ return '{{w}}'; }} }},
                   normalWindow: true, fullScreen: {full},
                   frameGeometry: {{ width: 800, height: 600 }},
                   output: {{ name: 'DP-1', devicePixelRatio: 1.5 }} }} }};
                 function callDBus() {{
                   process.stdout.write(JSON.stringify([].slice.call(arguments, 3)));
                 }}"
            );
            let Some(out) = node_run("active", &pretend, &active_script()) else {
                return;
            };
            let args: serde_json::Value = serde_json::from_str(&out).unwrap();
            let want = serde_json::json!(["Window", "{w}", 800, 600, 1500, "DP-1", expected]);
            assert_eq!(args, want, "{full}");
        }
    }

    /// Put back, a window taken full screen is full screen again on its output, after
    /// it was moved there; an ordinary one is not.
    #[test]
    fn a_window_goes_back_as_it_was_taken() {
        let pretend = "
            var steps = [];
            var taken = { internalId: { toString: function () { return '{w}'; } } };
            Object.defineProperty(taken, 'fullScreen', {
              set: function (v) { steps.push('full ' + v); this.f = v; },
              get: function () { return this.f; },
            });
            var workspace = {
              windowList: function () { return [taken]; },
              screens: [{ name: 'DP-1' }, { name: 'Virtual-Prostir-1' }],
              sendClientToScreen: function (w, s) { steps.push('to ' + s.name); },
            };
            process.on('exit', function () { process.stdout.write(steps.join(', ')); });
        ";
        for (full, expected) in [
            (true, "full false, to DP-1, full true"),
            (false, "full false, to DP-1, full false"),
        ] {
            let Some(out) = node_run("put-back", pretend, &put_back_script("{w}", "DP-1", full))
            else {
                return;
            };
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn a_report_is_read_in_its_order_and_unreadable_lines_are_skipped() {
        let report = "{a}\t100\ttelegram\tVirtual-Prostir-1\t1\t0\n\
                      garbage\n\
                      {b}\tnot-a-pid\tfirefox\tDP-1\t0\t0\n\
                      {c}\t200\tfirefox\tDP-1\t0\t1\n\
                      {d}\t300\tmpv\n\
                      {e}\t400\tkate\tDP-2";
        let windows = parse_windows(report);
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        // The line of the garbage, the bad pid and the missing output are gone; a
        // report without the flags (an older script) reads them as false.
        assert_eq!(ids, ["{a}", "{c}", "{e}"]);
        assert_eq!(windows[0].pid, 100);
        assert_eq!(windows[0].output.as_str(), "Virtual-Prostir-1");
        assert!(windows[0].fullscreen && !windows[0].minimised);
        assert!(!windows[1].fullscreen && windows[1].minimised);
        assert!(!windows[2].fullscreen && !windows[2].minimised);
        assert!(parse_windows("").is_empty());
    }

    /// A directory of this test's own.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("prostir-js-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn js_strings_are_quoted() {
        assert_eq!(js_string("a'b\"c"), "\"a'b\\\"c\"");
    }
}
