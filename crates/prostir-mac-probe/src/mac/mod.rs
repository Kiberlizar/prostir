//! The probe on macOS: the checks, run one after another, each on its own thread.
//!
//! It runs two ways. Double-clicked as `Prostir Probe.app` (no arguments, no
//! terminal) it is a plain app: a window says what it does and asks to start, the
//! permissions are asked for together, a small window shows which check runs, and a
//! last window shows where the report is. Started from Terminal (with arguments, or
//! with a terminal on its input) it prints as it goes, as a command-line tool.

mod appaudio;
mod audio;
mod ax;
mod capture;
mod cursor;
mod dirty;
mod displays;
mod encode;
mod input;
mod modes;
mod mouse;
mod multi;
mod network;
mod permissions;
mod position;
mod report;
mod system;
mod ui;
mod util;
mod vdisplay;
mod windows;

use std::any::Any;
use std::io::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopDefaultMode};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

use report::{Found, Outcome};

/// How long a check may take before the report says it hung and the probe moves on.
/// Most need a few seconds; the ones below make several displays, encode for a while
/// or wait for the user.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// Four encoders for six seconds in all, after making a display.
const ENCODE_TIMEOUT: Duration = Duration::from_secs(30);
/// Three displays to appear and to go.
const DISPLAYS_TIMEOUT: Duration = Duration::from_secs(25);
/// In the app, up to 10 s of retries while macOS asks for Local Network access.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(20);
/// Three displays made, captured and encoded at once.
const MULTI_TIMEOUT: Duration = Duration::from_secs(40);
/// Four displays made, one of them changed, each waited for.
const MODES_TIMEOUT: Duration = Duration::from_secs(25);
/// One display moved twice.
const POSITION_TIMEOUT: Duration = Duration::from_secs(15);
/// Two phases of capture, idle and with the pointer moving.
const DIRTY_TIMEOUT: Duration = Duration::from_secs(20);
/// A capture without the pointer, and the pointer read apart.
const CURSOR_TIMEOUT: Duration = Duration::from_secs(15);
/// Two lists of windows.
const WINDOWS_TIMEOUT: Duration = Duration::from_secs(15);
/// One second of one program's sound.
const APP_AUDIO_TIMEOUT: Duration = Duration::from_secs(15);
/// Two displays, a window, events into it, and full screen in and out.
const INPUT_TIMEOUT: Duration = Duration::from_secs(30);

/// The report's file name, in the output folder.
const REPORT_FILE: &str = "prostir-mac-probe-report.txt";
/// The output folder, in the home folder: not Desktop, Documents or Downloads, for
/// which macOS would ask a permission of its own.
const OUTPUT_FOLDER: &str = "Prostir Probe";

/// What every check gets.
#[derive(Clone, Debug)]
pub struct Ctx {
    /// `--save-video`: the encoding check keeps 3 s of HEVC in a file.
    pub save_video: bool,
    /// `--input` (or the box in the first window): the input check posts events into
    /// the probe's own window; it needs Accessibility.
    pub input: bool,
    /// Started as the app rather than from Terminal: macOS's permissions then belong
    /// to the app itself.
    pub app: bool,
    /// macOS's version: major, minor, patch.
    pub os: (u32, u32, u32),
    /// Where the report and the video go.
    pub out_dir: PathBuf,
}

impl Ctx {
    pub fn os_at_least(&self, major: u32, minor: u32) -> bool {
        (self.os.0, self.os.1) >= (major, minor)
    }

    /// Who macOS gives the permissions to: the app itself, or Terminal.
    pub fn who(&self) -> &'static str {
        if self.app {
            "Prostir Probe"
        } else {
            "Terminal"
        }
    }
}

type Check = fn(&Ctx, &Outcome);

/// One check: its title in the report, its name in the progress window, what runs and
/// how long it may take.
struct Step {
    title: &'static str,
    name_uk: &'static str,
    check: Check,
    timeout: Duration,
}

const fn step(title: &'static str, name_uk: &'static str, check: Check, timeout: Duration) -> Step {
    Step {
        title,
        name_uk,
        check,
        timeout,
    }
}

const STEPS: [Step; 16] = [
    step("System", "Система", system::check, CHECK_TIMEOUT),
    step(
        "Virtual displays",
        "Віртуальні монітори",
        displays::check,
        DISPLAYS_TIMEOUT,
    ),
    step("Permissions", "Дозволи", permissions::check, CHECK_TIMEOUT),
    step(
        "Screen capture",
        "Захоплення екрана",
        capture::check,
        CHECK_TIMEOUT,
    ),
    step(
        "Video encoding",
        "Кодування відео",
        encode::check,
        ENCODE_TIMEOUT,
    ),
    step("System sound", "Звук системи", audio::check, CHECK_TIMEOUT),
    step("Network", "Мережа", network::check, NETWORK_TIMEOUT),
    step(
        "Mouse pointer",
        "Вказівник миші",
        mouse::check,
        CHECK_TIMEOUT,
    ),
    step(
        "Three displays at once",
        "Три монітори разом",
        multi::check,
        MULTI_TIMEOUT,
    ),
    step(
        "Display modes",
        "Режими моніторів",
        modes::check,
        MODES_TIMEOUT,
    ),
    step(
        "Display position",
        "Розташування моніторів",
        position::check,
        POSITION_TIMEOUT,
    ),
    step(
        "Changed areas of frames",
        "Змінені ділянки кадрів",
        dirty::check,
        DIRTY_TIMEOUT,
    ),
    step(
        "Pointer apart from the picture",
        "Вказівник окремо",
        cursor::check,
        CURSOR_TIMEOUT,
    ),
    step(
        "Window list",
        "Список вікон",
        windows::check,
        WINDOWS_TIMEOUT,
    ),
    step(
        "One program's sound",
        "Звук однієї програми",
        appaudio::check,
        APP_AUDIO_TIMEOUT,
    ),
    step(
        "Mouse and keyboard input",
        "Керування мишею й клавіатурою",
        input::check,
        INPUT_TIMEOUT,
    ),
];

/// How the program was started.
enum Mode {
    App,
    Terminal { save_video: bool, input: bool },
}

/// The mode from the arguments; `None` when it has printed help or an error.
fn mode() -> Option<Mode> {
    // Old versions of macOS add a process serial number when Finder opens an app.
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with("-psn_"))
        .collect();
    // SAFETY: no state; asks whether standard input is a terminal.
    let tty = unsafe { libc::isatty(0) } == 1;
    if args.is_empty() && !tty {
        return Some(Mode::App);
    }
    let (mut save_video, mut input) = (false, false);
    for arg in &args {
        match arg.as_str() {
            "--save-video" => save_video = true,
            "--input" => input = true,
            "-h" | "--help" => {
                println!(
                    "prostir-mac-probe [--save-video] [--input]\n\n\
                     Checks whether this Mac has what Prostir needs and writes \
                     {REPORT_FILE} to ~/{OUTPUT_FOLDER}.\n\
                     --save-video  also save 3 s of HEVC video of an empty virtual display\n\
                     --input       also check mouse and keyboard input on the probe's own \
                     window (needs Accessibility for Terminal)"
                );
                return None;
            }
            other => {
                println!("Unknown option {other}; the options are --save-video and --input.");
                return None;
            }
        }
    }
    Some(Mode::Terminal { save_video, input })
}

pub fn run() {
    let Some(mode) = mode() else { return };
    let out_dir = output_dir();
    let os = system::os_version();
    let (ctx, ui) = match mode {
        Mode::App => {
            let Some(ui) = ui::Ui::start() else {
                println!("The app has to run on the main thread.");
                return;
            };
            let Some(choice) = ui.ask() else { return };
            // Both permissions are asked for at once, before any check, so the app
            // has to be opened again only once.
            let screen = CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess();
            let accessibility = !choice.input || ax::trusted() || ax::ask_trust();
            if !screen || !accessibility {
                ui.missing_permissions(!screen, !accessibility);
                return;
            }
            let ctx = Ctx {
                save_video: choice.save_video,
                input: choice.input,
                app: true,
                os,
                out_dir,
            };
            (ctx, Some(ui))
        }
        Mode::Terminal { save_video, input } => {
            // The input check needs an app of its own to have a window: AppKit's
            // events reach a window only through it.
            let ui = if input {
                if !ax::trusted() && !ax::ask_trust() {
                    println!(
                        "Accessibility is not granted to Terminal: the input check will \
                         say so. macOS shows where to turn it on.\n"
                    );
                }
                ui::Ui::start()
            } else {
                None
            };
            let ctx = Ctx {
                save_video,
                input,
                app: false,
                os,
                out_dir,
            };
            (ctx, ui)
        }
    };

    // A video of an earlier run would pass for this one's.
    let _ = std::fs::remove_file(ctx.out_dir.join(encode::VIDEO_FILE));
    let total = STEPS.len();
    println!("Prostir macOS probe: {total} checks, about two minutes.\n");
    print!("{}", report::header(&ctx));
    // The progress window is the app's; from Terminal the lines printed show it.
    let window = ui.as_ref().filter(|_| ctx.app);
    if let Some(ui) = window {
        ui.show_progress(total);
    }
    // Each section is printed, and the whole file written again, as soon as its check
    // ends: if the probe itself dies later, what it found so far is kept.
    let mut sections = Vec::with_capacity(total);
    let mut saved = None;
    let pump = || match &ui {
        Some(ui) => ui.pump(),
        None => pump_run_loop(),
    };
    for (i, step) in STEPS.iter().enumerate() {
        println!("\n[{}/{total}] {}...", i + 1, step.title);
        let _ = std::io::stdout().flush();
        if let Some(ui) = window {
            ui.progress(i + 1, total, step.name_uk);
        }
        let found = run_check(step.title, step.check, step.timeout, &ctx, &pump);
        print!("{}", report::section(i + 1, step.title, &found));
        let _ = std::io::stdout().flush();
        sections.push((step.title, found));
        let text = report::render(&sections, total, &ctx);
        saved = Some(write_output(&ctx.out_dir, REPORT_FILE, text.as_bytes()));
    }
    print!("{}", report::meaning(&sections, total));
    let video = ctx.out_dir.join(encode::VIDEO_FILE);
    let video = (ctx.save_video && video.exists()).then_some(video);
    match &saved {
        Some(Ok(path)) => println!("\nThe report is saved as {}", path.display()),
        Some(Err(e)) => println!("\nCould not save the report ({e}); please copy the text above."),
        None => {}
    }
    if let Some(ui) = window {
        ui.hide_progress();
        let saved = match saved {
            Some(Ok(path)) => Ok(path),
            Some(Err(e)) => Err(e.to_string()),
            None => Err("no check ran".to_owned()),
        };
        ui.done(&saved, video.as_deref());
    }
}

/// The output folder, made if it is not there yet; the home folder itself when it
/// cannot be made.
fn output_dir() -> PathBuf {
    let home = PathBuf::from(objc2_foundation::NSHomeDirectory().to_string());
    let dir = home.join(OUTPUT_FOLDER);
    match std::fs::create_dir_all(&dir) {
        Ok(()) => dir,
        Err(_) => home,
    }
}

/// Writes `bytes` as `name` in `dir`.
pub fn write_output(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// Runs `check` on a thread of its own and waits at most `timeout`. What the check
/// wrote stays when it crashes or hangs, and a line says which; a hung thread is left
/// behind (whatever it holds, such as a virtual display, goes away with the process).
/// An Objective-C exception becomes a panic here (objc2's `catch-all`), so it is
/// caught like one.
///
/// While it waits, the main thread runs its run loop (`pump`): some of macOS's
/// callbacks (the main dispatch queue, display changes) are delivered there, and a
/// command-line program has nobody else to run it. In the app it also takes the app's
/// events, so its windows answer.
fn run_check(title: &str, check: Check, timeout: Duration, ctx: &Ctx, pump: &dyn Fn()) -> Found {
    let outcome = Outcome::default();
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let shared = outcome.clone();
    let spawned = thread::Builder::new()
        .name(format!("check {title}"))
        .spawn(move || {
            // The objects macOS hands back autoreleased are freed when the check ends,
            // not never (a thread of our own has no pool of its own).
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                autoreleasepool(|_| check(&ctx, &shared));
            }));
            let _ = tx.send(result.map_err(|p| panic_text(&*p)));
        });
    if let Err(e) = spawned {
        outcome.error("Check started", format!("cannot start a thread: {e}"));
        outcome.mean(format!("not checked ({e})."));
        return outcome.snapshot();
    }
    let deadline = Instant::now() + timeout;
    loop {
        match rx.try_recv() {
            Ok(Ok(())) => return outcome.snapshot(),
            Ok(Err(text)) => {
                outcome.error("Check finished", format!("it crashed: {text}"));
                outcome.mean(format!(
                    "the check crashed ({text}); the lines above are what it found before."
                ));
                return outcome.snapshot();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                outcome.error("Check finished", "it ended without a result");
                outcome.mean("the check ended without a result.");
                return outcome.snapshot();
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if Instant::now() >= deadline {
            outcome.error(
                "Check finished",
                format!("timed out after {} s", timeout.as_secs()),
            );
            outcome.mean(format!(
                "macOS did not finish within {} s; the lines above are what it found before.",
                timeout.as_secs()
            ));
            return outcome.snapshot();
        }
        pump();
    }
}

/// Runs the main thread's run loop for a moment; sleeps instead when it has nothing
/// to run (it then returns at once).
fn pump_run_loop() {
    // SAFETY: a static of CoreFoundation, set once it is loaded.
    let mode = unsafe { kCFRunLoopDefaultMode };
    let result = CFRunLoop::run_in_mode(mode, 0.05, false);
    if result == CFRunLoopRunResult::Finished {
        thread::sleep(Duration::from_millis(20));
    }
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic without a message".to_owned()
    }
}
