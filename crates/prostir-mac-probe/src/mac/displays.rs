//! Check 2, virtual displays: can this Mac make them (`CGVirtualDisplay`), several at
//! once, a 4K one, and do they go away again.

use std::time::Duration;

use super::Ctx;
use super::report::Outcome;
use super::system::{active_displays, mode_text};
use super::vdisplay::{self, Spec, VirtualDisplay, use_hidpi, wait_listed};

/// How long a display may take to show up in (or leave) the active list.
const LIST_WAIT: Duration = Duration::from_secs(3);
/// How long the 3840x2160 display may take to show up: longer, as it once took more
/// than [`LIST_WAIT`].
const UHD_LIST_WAIT: Duration = Duration::from_secs(8);

/// Makes a display, waits up to `wait` for it in the active list and reports both.
/// The display, and whether macOS listed it.
fn make(out: &Outcome, label: &str, spec: Spec, wait: Duration) -> Option<(VirtualDisplay, bool)> {
    let display = match VirtualDisplay::create(spec) {
        Ok(d) => d,
        Err(e) => {
            out.error(format!("{label}: made"), e);
            return None;
        }
    };
    out.yes(
        format!("{label}: made"),
        format!("display ID {}", display.id),
    );
    let listed = wait_listed(display.id, true, wait);
    out.check(
        format!("{label}: listed by macOS"),
        listed,
        if listed {
            mode_text(display.id)
        } else {
            format!("not within {} s", wait.as_secs())
        },
    );
    Some((display, listed))
}

pub fn check(_ctx: &Ctx, out: &Outcome) {
    let available = vdisplay::available();
    out.check(
        "CGVirtualDisplay (private API) present",
        available,
        if available {
            ""
        } else {
            "the classes are missing"
        },
    );
    if !available {
        out.mean(
            "this macOS has no CGVirtualDisplay: Prostir could not add displays of its own \
             here, only show the real ones.",
        );
        return;
    }

    let before = active_displays().len();
    let first = make(
        out,
        "1920x1080 HiDPI, 60 Hz",
        Spec::hidpi_1080(1),
        LIST_WAIT,
    );
    let mut hidpi = false;
    if let Some((d, _)) = &first {
        match use_hidpi(d.id, 1920) {
            Ok(on) => {
                hidpi = on;
                out.check("1920x1080 HiDPI: HiDPI mode in use", on, mode_text(d.id));
            }
            Err(e) => out.error("1920x1080 HiDPI: HiDPI mode in use", e),
        }
    }
    let second = make(
        out,
        "Second display, 1920x1080 HiDPI",
        Spec::hidpi_1080(2),
        LIST_WAIT,
    );
    let uhd = make(
        out,
        "3840x2160, 60 Hz",
        Spec {
            width: 3840,
            height: 2160,
            hidpi: false,
            refresh: 60.0,
            serial: 3,
        },
        UHD_LIST_WAIT,
    );
    let made: Vec<_> = [&first, &second, &uhd]
        .iter()
        .filter_map(|d| d.as_ref().map(|(d, _)| d.id))
        .collect();
    // Listed when it was made: a display that came up late still counts.
    let listed = [&first, &second, &uhd]
        .iter()
        .filter(|d| d.as_ref().is_some_and(|(_, listed)| *listed))
        .count();
    out.info(
        "Displays listed with the virtual ones",
        format!("{} (before: {before})", active_displays().len()),
    );

    drop((first, second, uhd));
    let gone = made.iter().all(|id| wait_listed(*id, false, LIST_WAIT));
    out.check(
        "All virtual displays removed",
        gone,
        format!("{} displays listed now", active_displays().len()),
    );

    if listed == 3 {
        out.mean(
            "virtual displays work: several at once and 4K, so Prostir can add its own \
             displays on this Mac.",
        );
    } else if made.is_empty() {
        out.mean("no virtual display could be made: Prostir could only show the real displays.");
    } else {
        out.mean(format!(
            "{} of 3 virtual displays made, {listed} of 3 listed by macOS; see the lines \
             above.",
            made.len()
        ));
    }
    if !made.is_empty() && !hidpi {
        out.mean(
            "the 1920x1080 display did not run in HiDPI (sharp text at twice the pixels); \
             the modes given to it may need to change.",
        );
    }
    if !gone {
        out.mean("a virtual display stayed after it was released; it goes when the probe ends.");
    }
}
