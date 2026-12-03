//! The probe on macOS: the checks, run one after another, each on its own thread.
//!
//! It runs two ways. Double-clicked as `Prostir Probe.app` (no arguments, no
//! terminal) it is a plain app: a window says what it does and asks to start, the
//! permissions are asked for together, a small window shows which check runs, and a
//! last window shows where the report is. Started from Terminal (with arguments, or
//! with a terminal on its input) it prints as it goes, as a command-line tool.
//!
//! When the build has a bot to send to (see `send`), the last window asks whether to
//! send the report and the test video (or the report alone) to the author of Prostir;
//! nothing is sent unless the person presses «Надіслати» (or answers y to `--send`).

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
mod mp4;
mod multi;
mod network;
mod permissions;
mod position;
mod report;
mod send;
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
/// Six encoders, up to twice their eight seconds of feeding if each frame is held
/// until it is out, a few frames one at a time each, after making a display.
const ENCODE_TIMEOUT: Duration = Duration::from_secs(45);
/// Three displays to appear (the 4K one up to 8 s), their modes read (up to 2 s each)
/// and the displays to go.
const DISPLAYS_TIMEOUT: Duration = Duration::from_secs(40);
/// In the app, up to 10 s of retries while macOS asks for Local Network access.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(20);
/// Three displays made, captured and encoded at once.
const MULTI_TIMEOUT: Duration = Duration::from_secs(40);
/// Four displays made, one of them changed, each waited for, their modes read (up to
/// 2 s each).
const MODES_TIMEOUT: Duration = Duration::from_secs(35);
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
    /// `--input` (or the box in the first window): the input check posts events into
    /// the probe's own window; it needs Accessibility.
    pub input: bool,
    /// Started as the app rather than from Terminal: macOS's permissions then belong
    /// to the app itself.
    pub app: bool,
    /// Whether Screen Recording was granted when the probe started; the checks that
    /// need it are skipped without it.
    pub screen: bool,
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

/// One check: its title in the report, its name in the progress window, what runs,
/// how long it may take, whether it needs Screen Recording, and what it may leave
/// running when it hangs.
struct Step {
    title: &'static str,
    name_uk: &'static str,
    check: Check,
    timeout: Duration,
    needs_screen: bool,
    leaves: &'static str,
}

const STEPS: [Step; 16] = [
    Step {
        title: "System",
        name_uk: "Система",
        check: system::check,
        timeout: CHECK_TIMEOUT,
        needs_screen: false,
        leaves: "nothing",
    },
    Step {
        title: "Virtual displays",
        name_uk: "Віртуальні монітори",
        check: displays::check,
        timeout: DISPLAYS_TIMEOUT,
        needs_screen: false,
        leaves: "up to three virtual displays",
    },
    Step {
        title: "Permissions",
        name_uk: "Дозволи",
        check: permissions::check,
        timeout: CHECK_TIMEOUT,
        needs_screen: false,
        leaves: "nothing",
    },
    Step {
        title: "Screen capture",
        name_uk: "Захоплення екрана",
        check: capture::check,
        timeout: CHECK_TIMEOUT,
        needs_screen: true,
        leaves: "a virtual display and a capture stream",
    },
    Step {
        title: "Video encoding",
        name_uk: "Кодування відео",
        check: encode::check,
        timeout: ENCODE_TIMEOUT,
        needs_screen: false,
        leaves: "a virtual display, a capture stream and a hardware encoder",
    },
    Step {
        title: "System sound",
        name_uk: "Звук системи",
        check: audio::check,
        timeout: CHECK_TIMEOUT,
        needs_screen: true,
        leaves: "a virtual display and a sound capture stream",
    },
    Step {
        title: "Network",
        name_uk: "Мережа",
        check: network::check,
        timeout: NETWORK_TIMEOUT,
        needs_screen: false,
        leaves: "Prostir's TCP and UDP ports",
    },
    Step {
        title: "Mouse pointer",
        name_uk: "Вказівник миші",
        check: mouse::check,
        timeout: CHECK_TIMEOUT,
        needs_screen: false,
        leaves: "a virtual display, with the pointer possibly on it",
    },
    Step {
        title: "Three displays at once",
        name_uk: "Три монітори разом",
        check: multi::check,
        timeout: MULTI_TIMEOUT,
        needs_screen: true,
        leaves: "three virtual displays, three capture streams and three hardware encoders",
    },
    Step {
        title: "Display modes",
        name_uk: "Режими моніторів",
        check: modes::check,
        timeout: MODES_TIMEOUT,
        needs_screen: false,
        leaves: "a virtual display",
    },
    Step {
        title: "Display position",
        name_uk: "Розташування моніторів",
        check: position::check,
        timeout: POSITION_TIMEOUT,
        needs_screen: false,
        leaves: "a virtual display, moved beside the main one",
    },
    Step {
        title: "Changed areas of frames",
        name_uk: "Змінені ділянки кадрів",
        check: dirty::check,
        timeout: DIRTY_TIMEOUT,
        needs_screen: true,
        leaves: "a virtual display and a capture stream, with the pointer possibly on it",
    },
    Step {
        title: "Pointer apart from the picture",
        name_uk: "Вказівник окремо",
        check: cursor::check,
        timeout: CURSOR_TIMEOUT,
        needs_screen: true,
        leaves: "a virtual display and a capture stream, with the pointer possibly on it",
    },
    Step {
        title: "Window list",
        name_uk: "Список вікон",
        check: windows::check,
        timeout: WINDOWS_TIMEOUT,
        needs_screen: false,
        leaves: "nothing",
    },
    Step {
        title: "One program's sound",
        name_uk: "Звук однієї програми",
        check: appaudio::check,
        timeout: APP_AUDIO_TIMEOUT,
        needs_screen: true,
        leaves: "a virtual display and a sound capture stream",
    },
    Step {
        title: "Mouse and keyboard input",
        name_uk: "Керування мишею й клавіатурою",
        check: input::check,
        timeout: INPUT_TIMEOUT,
        needs_screen: false,
        leaves: "two virtual displays and the test window, perhaps in full screen",
    },
];

/// How the program was started.
enum Mode {
    App,
    Terminal { input: bool, send: bool },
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
    let (mut input, mut send) = (false, false);
    let sending = send::enabled();
    for arg in &args {
        match arg.as_str() {
            // The test video is always made now; the option of older instructions
            // is still taken.
            "--save-video" => {}
            "--input" => input = true,
            "--send" if sending => send = true,
            "-h" | "--help" => {
                println!(
                    "prostir-mac-probe [--input]{}\n\n\
                     Checks whether this Mac has what Prostir needs and writes \
                     {REPORT_FILE} to ~/{OUTPUT_FOLDER}, with a 3 s test video \
                     ({VIDEO}) of a pattern the probe draws itself (nothing from the \
                     screen).\n\
                     --input       also check mouse and keyboard input on the probe's own \
                     window (needs Accessibility for Terminal){}",
                    if sending { " [--send]" } else { "" },
                    if sending {
                        "\n--send        at the end, offer to send the report and the video (or \
                         the report alone) to the author of Prostir; asks first"
                    } else {
                        ""
                    },
                    VIDEO = encode::VIDEO_FILE,
                );
                return None;
            }
            "--send" => {
                println!("This build of the probe cannot send reports (no bot built in).");
                return None;
            }
            other => {
                let options = if sending {
                    "--input and --send"
                } else {
                    "--input"
                };
                println!("Unknown option {other}; the options are {options}.");
                return None;
            }
        }
    }
    Some(Mode::Terminal { input, send })
}

pub fn run() {
    let Some(mode) = mode() else { return };
    let out_dir = output_dir();
    let os = system::os_version();
    let mut offer_send = false;
    let (ctx, ui) = match mode {
        Mode::App => {
            let Some(ui) = ui::Ui::start(false) else {
                println!("The app has to run on the main thread.");
                return;
            };
            let Some(choice) = ui.ask() else { return };
            // Both permissions are asked for at once, before any check, so the app
            // has to be opened again only once.
            let screen = CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess();
            let accessibility = !choice.input || ax::trusted() || ax::ask_trust();
            // Without Screen Recording the person may still run what does not need it;
            // without Accessibility only the input check is missing, and it says so.
            if !screen && !ui.missing_permissions(!accessibility) {
                return;
            }
            let ctx = Ctx {
                input: choice.input,
                app: true,
                screen,
                os,
                out_dir,
            };
            (ctx, Some(ui))
        }
        Mode::Terminal { input, send } => {
            offer_send = send;
            // The input check needs an app of its own to have a window: AppKit's
            // events reach a window only through it.
            let ui = if input {
                if !ax::trusted() && !ax::ask_trust() {
                    println!(
                        "Accessibility is not granted to Terminal: the input check will \
                         say so. macOS shows where to turn it on.\n"
                    );
                }
                ui::Ui::start(true)
            } else {
                None
            };
            let ctx = Ctx {
                input,
                app: false,
                screen: CGPreflightScreenCaptureAccess(),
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
        let found = if step.needs_screen && !ctx.screen {
            let skipped = Outcome::default();
            skipped.no("Check run", "skipped: Screen Recording not granted");
            skipped.mean("not checked: Screen Recording was not granted.");
            skipped.snapshot()
        } else {
            run_check(step, &ctx, &pump)
        };
        print!("{}", report::section(i + 1, step.title, &found));
        let _ = std::io::stdout().flush();
        sections.push((step.title, found));
        let text = report::render(&sections, total, &ctx);
        saved = Some(write_output(&ctx.out_dir, REPORT_FILE, text.as_bytes()));
    }
    print!("{}", report::meaning(&sections, total));
    let video = ctx.out_dir.join(encode::VIDEO_FILE);
    let video = video.exists().then_some(video);
    match &saved {
        Some(Ok(path)) => println!("\nThe report is saved as {}", path.display()),
        Some(Err(e)) => println!("\nCould not save the report ({e}); please copy the text above."),
        None => {}
    }
    if let Some(ui) = window {
        let saved = match saved {
            Some(Ok(path)) => Ok(path),
            Some(Err(e)) => Err(e.to_string()),
            None => Err("no check ran".to_owned()),
        };
        ui.done(&saved, video.as_deref());
        ui.hide_progress();
    } else if offer_send && let Some(Ok(report)) = &saved {
        send_from_terminal(report, video.as_deref(), &pump);
    }
}

/// `--send`: says what would be sent, asks, and sends it if the answer is yes.
fn send_from_terminal(report: &Path, video: Option<&Path>, pump: &dyn Fn()) {
    let package = send::Package::new(report, video);
    println!("\nSend to the author of Prostir only this, and nothing else:");
    for file in &package.files {
        println!("  {}", file.display());
    }
    if video.is_some() {
        println!(
            "packed together into {}. The video is a test pattern the probe drew \
             itself, nothing from this Mac's screen.",
            package.out_dir.join(send::ZIP_FILE).display()
        );
        print!("Send it? [y = report and video, r = report only, N = no] ");
    } else {
        print!("Send it? [y/N] ");
    }
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    let package = match answer.trim().to_lowercase().as_str() {
        "y" | "yes" => package,
        "r" if video.is_some() => send::Package::new(report, None),
        _ => {
            println!("Not sent.");
            return;
        }
    };
    println!("Sending...");
    match send::send_pumped(&package, pump) {
        Ok(path) => println!("Sent {}. Thank you.", path.display()),
        Err((left, failure)) => {
            println!("Could not send it: {}.", failure.en());
            let file = left.as_deref().unwrap_or(report);
            println!("The file is {}; it can be sent by hand.", file.display());
        }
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
fn run_check(step: &Step, ctx: &Ctx, pump: &dyn Fn()) -> Found {
    let (title, check, timeout) = (step.title, step.check, step.timeout);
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
            if step.leaves != "nothing" {
                outcome.info(
                    "Maybe left running",
                    format!(
                        "{}, held by the hung check: read later numbers with that in mind",
                        step.leaves
                    ),
                );
            }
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
