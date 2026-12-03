//! The probe on macOS: the checks, run one after another, each on its own thread.

mod audio;
mod capture;
mod displays;
mod encode;
mod mouse;
mod network;
mod permissions;
mod report;
mod system;
mod util;
mod vdisplay;

use std::any::Any;
use std::io::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use objc2_core_foundation::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopDefaultMode};

use report::Outcome;

/// How long one check may take before the report says it hung and the probe moves on.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// The report's file name, next to the program (or in the current folder).
const REPORT_FILE: &str = "prostir-mac-probe-report.txt";

/// What every check gets.
#[derive(Clone, Debug)]
pub struct Ctx {
    /// `--save-video`: the encoding check keeps 3 s of HEVC in a file.
    pub save_video: bool,
    /// macOS's version: major, minor, patch.
    pub os: (u32, u32, u32),
}

impl Ctx {
    pub fn os_at_least(&self, major: u32, minor: u32) -> bool {
        (self.os.0, self.os.1) >= (major, minor)
    }
}

type Check = fn(&Ctx) -> Outcome;

pub fn run() {
    let mut save_video = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--save-video" => save_video = true,
            "-h" | "--help" => {
                println!(
                    "prostir-mac-probe [--save-video]\n\n\
                     Checks whether this Mac has what Prostir needs and writes \
                     {REPORT_FILE} next to the program.\n\
                     --save-video  also save 3 s of HEVC video of an empty virtual display"
                );
                return;
            }
            other => {
                println!("Unknown option {other}; the only option is --save-video.");
                return;
            }
        }
    }
    let ctx = Ctx {
        save_video,
        os: system::os_version(),
    };

    let checks: [(&str, Check); 8] = [
        ("System", system::check),
        ("Virtual displays", displays::check),
        ("Permissions", permissions::check),
        ("Screen capture", capture::check),
        ("Video encoding", encode::check),
        ("System sound", audio::check),
        ("Network", network::check),
        ("Mouse pointer", mouse::check),
    ];
    println!(
        "Prostir macOS probe: {} checks, about a minute.",
        checks.len()
    );
    let mut sections = Vec::with_capacity(checks.len());
    for (i, (title, check)) in checks.iter().enumerate() {
        print!("[{}/{}] {title}... ", i + 1, checks.len());
        let _ = std::io::stdout().flush();
        let outcome = run_check(title, *check, &ctx);
        println!(
            "{}",
            if outcome.any_failed() {
                "see the report"
            } else {
                "done"
            }
        );
        sections.push((*title, outcome));
    }

    let text = report::render(&sections, ctx.save_video);
    println!("\n{text}");
    match write_beside(REPORT_FILE, text.as_bytes()) {
        Ok(path) => println!("The report is saved as {}", path.display()),
        Err(e) => println!("Could not save the report ({e}); please copy the text above."),
    }
}

/// Runs `check` on a thread of its own and waits at most [`CHECK_TIMEOUT`]. A panic or
/// a hang becomes an error line; a hung thread is left behind (whatever it holds, such
/// as a virtual display, goes away with the process).
///
/// While it waits, the main thread runs its run loop: some of macOS's callbacks (the
/// main dispatch queue, display changes) are delivered there, and a command-line
/// program has nobody else to run it.
fn run_check(title: &str, check: Check, ctx: &Ctx) -> Outcome {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let spawned = thread::Builder::new()
        .name(format!("check {title}"))
        .spawn(move || {
            let result = panic::catch_unwind(AssertUnwindSafe(|| check(&ctx)));
            let _ = tx.send(result.map_err(|p| panic_text(&*p)));
        });
    let mut failed = Outcome::default();
    if let Err(e) = spawned {
        failed.error("Check started", format!("cannot start a thread: {e}"));
        failed.mean(format!("not checked ({e})."));
        return failed;
    }
    let deadline = Instant::now() + CHECK_TIMEOUT;
    loop {
        match rx.try_recv() {
            Ok(Ok(outcome)) => return outcome,
            Ok(Err(text)) => {
                failed.error("Check finished", format!("it crashed: {text}"));
                failed.mean(format!("not checked: the check crashed ({text})."));
                return failed;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                failed.error("Check finished", "it ended without a result");
                failed.mean("not checked: the check ended without a result.");
                return failed;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if Instant::now() >= deadline {
            failed.error(
                "Check finished",
                format!("no result within {} s", CHECK_TIMEOUT.as_secs()),
            );
            failed.mean("not checked: macOS did not answer in time.");
            return failed;
        }
        pump_run_loop();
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

/// Writes `bytes` as `name` next to the program, or in the current folder when that
/// one cannot be written (a quarantined program runs from a read-only copy).
pub fn write_beside(name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(name)));
    if let Some(path) = beside
        && std::fs::write(&path, bytes).is_ok()
    {
        return Ok(path);
    }
    let path = std::env::current_dir()?.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path)
}
