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

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopDefaultMode};

use report::{Found, Outcome};

/// How long a check may take before the report says it hung and the probe moves on.
/// Most need a few seconds; the encoding check runs four encoders for six seconds in
/// all after making a display, and the displays check waits for three displays to
/// appear and to go.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const ENCODE_TIMEOUT: Duration = Duration::from_secs(30);
const DISPLAYS_TIMEOUT: Duration = Duration::from_secs(25);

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

type Check = fn(&Ctx, &Outcome);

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

    let checks: [(&str, Check, Duration); 8] = [
        ("System", system::check, CHECK_TIMEOUT),
        ("Virtual displays", displays::check, DISPLAYS_TIMEOUT),
        ("Permissions", permissions::check, CHECK_TIMEOUT),
        ("Screen capture", capture::check, CHECK_TIMEOUT),
        ("Video encoding", encode::check, ENCODE_TIMEOUT),
        ("System sound", audio::check, CHECK_TIMEOUT),
        ("Network", network::check, CHECK_TIMEOUT),
        ("Mouse pointer", mouse::check, CHECK_TIMEOUT),
    ];
    let total = checks.len();
    println!("Prostir macOS probe: {total} checks, about a minute.\n");
    print!("{}", report::header(ctx.save_video));
    // Each section is printed, and the whole file written again, as soon as its check
    // ends: if the probe itself dies later, what it found so far is kept.
    let mut sections = Vec::with_capacity(total);
    let mut saved = None;
    for (i, (title, check, timeout)) in checks.iter().enumerate() {
        println!("\n[{}/{total}] {title}...", i + 1);
        let _ = std::io::stdout().flush();
        let found = run_check(title, *check, *timeout, &ctx);
        print!("{}", report::section(i + 1, title, &found));
        let _ = std::io::stdout().flush();
        sections.push((*title, found));
        let text = report::render(&sections, total, ctx.save_video);
        saved = Some(write_beside(REPORT_FILE, text.as_bytes()));
    }
    print!("{}", report::meaning(&sections, total));
    match saved {
        Some(Ok(path)) => println!("\nThe report is saved as {}", path.display()),
        Some(Err(e)) => println!("\nCould not save the report ({e}); please copy the text above."),
        None => {}
    }
}

/// Runs `check` on a thread of its own and waits at most `timeout`. What the check
/// wrote stays when it crashes or hangs, and a line says which; a hung thread is left
/// behind (whatever it holds, such as a virtual display, goes away with the process).
/// An Objective-C exception becomes a panic here (objc2's `catch-all`), so it is
/// caught like one.
///
/// While it waits, the main thread runs its run loop: some of macOS's callbacks (the
/// main dispatch queue, display changes) are delivered there, and a command-line
/// program has nobody else to run it.
fn run_check(title: &str, check: Check, timeout: Duration, ctx: &Ctx) -> Found {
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
