//! A panic in the log: at error level, with its thread and place, after the usual hook
//! has printed it and before the thread ends as it always did.
//!
//! Without it the panic of a worker thread reached stderr only, with no time and no level
//! and outside the log's format, so `journalctl -p err` did not show it. `main` starts
//! [`log_panics`] before anything else; the log itself starts later (`init_log`), and a
//! panic before that reaches stderr only. The headset app does the same
//! (`prostir-client/src/panic_log.rs`, the same text): there stderr goes nowhere, so a
//! panic of the network writer, the decoder or the link left no trace but its consequence.

use std::backtrace::Backtrace;
use std::ffi::OsString;
use std::panic::{self, PanicHookInfo};
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many frames of its backtrace the log has for a panic.
const FRAMES: usize = 12;

/// How many panics of a process have a backtrace in the log. Taking one and naming its
/// frames costs milliseconds (more the first time), and a thread that panics again and
/// again under `catch_unwind` would pay that each time: the first few say where it comes
/// from, the rest are one line.
const BACKTRACES: usize = 8;

/// The turns left for [`BACKTRACES`].
static LEFT: AtomicUsize = AtomicUsize::new(BACKTRACES);

/// A panic hook, as `std::panic` takes it.
type Hook = Box<dyn Fn(&PanicHookInfo<'_>) + Sync + Send + 'static>;

/// From now on a panic goes to the usual hook (which prints it to stderr) and then to the
/// log at error level. Nothing is swallowed: the thread still unwinds and ends, and
/// `catch_unwind` still catches it. Once only.
pub fn log_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let usual = panic::take_hook();
        panic::set_hook(hook(|text| log::error!("{text}"), usual));
    });
}

/// The hook that runs `usual` and then gives `write` the text of the panic. The usual
/// hook goes first: whatever goes wrong while the log's line is made, its message is out.
fn hook(write: impl Fn(&str) + Sync + Send + 'static, usual: Hook) -> Hook {
    Box::new(move |info| {
        usual(info);
        let backtrace = backtrace_wanted(&LEFT).then(|| Backtrace::force_capture().to_string());
        write(&describe(info, backtrace.as_deref().unwrap_or_default()));
    })
}

/// Whether this panic has a backtrace in the log: not when the person turned them off
/// (`RUST_BACKTRACE=0`), and not after [`BACKTRACES`] panics.
fn backtrace_wanted(left: &AtomicUsize) -> bool {
    let off = backtraces_off(
        std::env::var_os("RUST_LIB_BACKTRACE"),
        std::env::var_os("RUST_BACKTRACE"),
    );
    !off && takes_a_turn(left)
}

/// Whether `RUST_LIB_BACKTRACE`, or without it `RUST_BACKTRACE`, says `0`: the order
/// `std::backtrace::Backtrace::capture` reads them in.
fn backtraces_off(lib: Option<OsString>, any: Option<OsString>) -> bool {
    lib.or(any).is_some_and(|value| value == "0")
}

/// Takes one of the turns in `left`, if there is one.
fn takes_a_turn(left: &AtomicUsize) -> bool {
    left.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
        .is_ok()
}

/// What the log says of a panic: `thread 'link-pc' panicked at src/session/link.rs:40:9:
/// message`, and the first frames of its backtrace (`backtrace`, as `Backtrace` prints
/// it; empty for none) under it.
fn describe(info: &PanicHookInfo<'_>, backtrace: &str) -> String {
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("<unnamed>");
    let place = info.location().map_or_else(
        || "an unknown place".to_owned(),
        |at| format!("{}:{}:{}", at.file(), at.line(), at.column()),
    );
    let message = info.payload_as_str().unwrap_or("(not a text)");
    let mut text = format!("thread '{name}' panicked at {place}: {message}");
    let frames = frames_of_thread(backtrace, FRAMES);
    if !frames.is_empty() {
        text.push('\n');
        text.push_str(&frames);
    }
    text
}

/// A backtrace as `Backtrace` prints it (a numbered line for each frame, and `at
/// file:line` under it where the program has that), cut to the thread's own calls: after
/// the panic's machinery (the frame of `__rust_end_short_backtrace`, which std puts
/// there, and the `rust_begin_unwind` and `core::panicking` frames that follow it). At
/// most `most` of those frames, then a line with how many were left out, and the frame
/// of `__rust_begin_short_backtrace` where the thread starts: in a release build it
/// names the thread's closure. Without these marks (no symbols), the first `most` frames
/// of all.
fn frames_of_thread(backtrace: &str, most: usize) -> String {
    let mut frames: Vec<Vec<&str>> = Vec::new();
    for line in backtrace.lines() {
        if line.trim_start().starts_with(|c: char| c.is_ascii_digit()) {
            frames.push(vec![line]);
        } else if let Some(frame) = frames.last_mut() {
            frame.push(line);
        }
    }
    let named = |frame: &[&str], name: &str| frame[0].contains(name);
    let after_mark = frames
        .iter()
        .position(|f| named(f, "__rust_end_short_backtrace"))
        .map_or(0, |i| i + 1);
    let from = after_mark
        + frames[after_mark..]
            .iter()
            .take_while(|f| named(f, "rust_begin_unwind") || named(f, "core::panicking::"))
            .count();
    let start = frames[from..]
        .iter()
        .position(|f| named(f, "__rust_begin_short_backtrace"))
        .map(|i| from + i);
    let own = &frames[from..start.unwrap_or(frames.len())];
    let mut lines: Vec<String> = own
        .iter()
        .take(most)
        .flatten()
        .copied()
        .map(str::to_owned)
        .collect();
    if own.len() > most {
        lines.push(format!("   ... {} more", own.len() - most));
    }
    if let Some(start) = start {
        lines.extend(frames[start].iter().copied().map(str::to_owned));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A backtrace as std prints it from a panic hook, with and without symbols' lines.
    const BACKTRACE: &str = "   0: prostir::panic_log::hook::{{closure}}
   1: std::panicking::panic_with_hook
             at /rustc/0ef1/library/std/src/panicking.rs:819:13
   2: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
             at /rustc/0ef1/library/std/src/sys/backtrace.rs:182:18
   3: rust_begin_unwind
   4: core::panicking::panic_fmt
   5: prostir::outbox::write
   6: prostir::session::link
   7: std::sys::backtrace::__rust_begin_short_backtrace::<prostir::session::start::{closure#0}, ()>
   8: std::thread::lifecycle::spawn_unchecked::{closure#1}
   9: <unknown>
";

    #[test]
    fn a_backtrace_is_cut_to_the_threads_own_calls() {
        let start = "   7: std::sys::backtrace::__rust_begin_short_backtrace::<prostir::session::start::{closure#0}, ()>";
        assert_eq!(
            frames_of_thread(BACKTRACE, 12),
            format!("   5: prostir::outbox::write\n   6: prostir::session::link\n{start}")
        );
        // The thread's start stays, whatever was left out before it.
        assert_eq!(
            frames_of_thread(BACKTRACE, 1),
            format!("   5: prostir::outbox::write\n   ... 1 more\n{start}")
        );
    }

    #[test]
    fn a_backtrace_without_the_marks_is_cut_to_its_first_frames() {
        let bare = "   0: a\n   1: b\n             at src/b.rs:2:3\n   2: c\n   3: d";
        assert_eq!(
            frames_of_thread(bare, 2),
            "   0: a\n   1: b\n             at src/b.rs:2:3\n   ... 2 more"
        );
        assert_eq!(frames_of_thread(bare, 9), bare);
        // What `Backtrace` says where it has none.
        assert_eq!(frames_of_thread("unsupported backtrace", 12), "");
        assert_eq!(frames_of_thread("", 12), "");
    }

    #[test]
    fn a_backtrace_is_kept_unless_the_person_turned_it_off_and_for_a_few_panics() {
        let var = |v: &str| Some(OsString::from(v));
        assert!(!backtraces_off(None, None));
        assert!(!backtraces_off(None, var("1")));
        assert!(!backtraces_off(None, var("full")));
        assert!(backtraces_off(None, var("0")));
        // `RUST_LIB_BACKTRACE` comes first, as it does for `Backtrace::capture`.
        assert!(!backtraces_off(var("1"), var("0")));
        assert!(backtraces_off(var("0"), var("1")));

        let left = AtomicUsize::new(2);
        assert!(takes_a_turn(&left) && takes_a_turn(&left));
        assert!(!takes_a_turn(&left) && !takes_a_turn(&left));
        assert_eq!(left.load(Ordering::Relaxed), 0, "it stops at none");
    }

    /// What the hook of one thread did: its name, and what (`usual`, or `log` with the
    /// text).
    type Seen = Arc<Mutex<Vec<(String, &'static str, String)>>>;

    fn thread_name() -> String {
        std::thread::current().name().unwrap_or_default().to_owned()
    }

    /// A panic goes to the usual hook, then to the log with its thread, its place and its
    /// message; the thread still ends in the panic.
    #[test]
    fn a_panic_reaches_the_usual_hook_and_the_log() {
        let seen: Seen = Arc::default();
        // What was there stays there: other tests may panic while this one has the hook,
        // and what they do is none of this one's business (only this thread's entries
        // are looked at).
        let before: Arc<Hook> = Arc::new(panic::take_hook());
        let usual = {
            let (seen, before) = (seen.clone(), before.clone());
            Box::new(move |info: &PanicHookInfo<'_>| {
                seen.lock()
                    .unwrap()
                    .push((thread_name(), "usual", String::new()));
                before(info);
            })
        };
        let write = {
            let seen = seen.clone();
            move |text: &str| {
                seen.lock()
                    .unwrap()
                    .push((thread_name(), "log", text.to_owned()));
            }
        };
        panic::set_hook(hook(write, usual));
        let ended = std::thread::Builder::new()
            .name("hook-test".into())
            .spawn(|| panic!("the {} broke", "writer"))
            .unwrap()
            .join();
        panic::set_hook(Box::new(move |info| before(info)));

        assert!(ended.is_err(), "the panic still ends the thread");
        let seen = seen.lock().unwrap();
        let mine: Vec<_> = seen.iter().filter(|(t, ..)| t == "hook-test").collect();
        assert_eq!(mine.len(), 2, "{seen:?}");
        assert_eq!(mine[0].1, "usual", "the usual hook first: {mine:?}");
        assert_eq!(mine[1].1, "log", "{mine:?}");
        let text = &mine[1].2;
        assert!(
            text.starts_with("thread 'hook-test' panicked at ")
                && text.contains("panic_log.rs:")
                && text.contains(": the writer broke"),
            "{text}"
        );
    }
}
