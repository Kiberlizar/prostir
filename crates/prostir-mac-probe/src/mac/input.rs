//! Check 16, mouse and keyboard input and window control (needs Accessibility), done
//! only on the probe's own window on a virtual display: nothing in the person's
//! programs is clicked or typed into.
//!
//! The window is made and lives on the main thread; this check's thread posts events
//! (`CGEventPost`) at it and reads what its view received. Before any event the probe
//! makes sure its window is the one under the point and that it is in front; when it
//! is not, nothing is posted (keys never go to another program). Then the window is
//! moved to a second virtual display, resized and put in full screen and back through
//! the Accessibility API of the probe's own process. The pointer goes back where it was.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSEvent, NSEventModifierFlags, NSResponder, NSScreen,
    NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGEvent, CGEventField, CGEventFlags, CGEventTapLocation,
    CGEventType, CGMouseButton, CGScrollEventUnit, CGWarpMouseCursorPosition,
};
use objc2_foundation::{NSNumber, NSObjectProtocol, NSString};

use super::Ctx;
use super::ax;
use super::mouse::{near, pointer};
use super::report::Outcome;
use super::util::on_main;
use super::vdisplay::{Spec, VirtualDisplay};

/// The window's title: how the Accessibility part finds it among the probe's windows.
const TITLE: &str = "Prostir Probe input test";
const WIDTH: f64 = 480.0;
const HEIGHT: f64 = 320.0;
/// How long the main thread may take to answer.
const MAIN_WAIT: Duration = Duration::from_secs(3);
/// How long an Accessibility call on the test window may wait for the main thread.
const AX_WAIT: Duration = Duration::from_secs(5);
/// A pause after each posted event, for it to arrive.
const SETTLE: Duration = Duration::from_millis(250);
/// How long full screen may take to come or go (it is animated).
const FULL_SCREEN_WAIT: Duration = Duration::from_secs(4);
/// The ANSI "A" key; any key works, the letter comes from the event.
const KEY_A: u16 = 0;
/// The Ukrainian letter typed.
const LETTER: &str = "ї";

/// What the view received.
#[derive(Default, Debug)]
pub struct Seen {
    /// The click count of each left button press.
    left: Vec<isize>,
    right: u32,
    /// Each scroll: whether in pixels (precise), and how far.
    scrolls: Vec<(bool, f64)>,
    /// Each key: its characters, and whether Shift was held.
    keys: Vec<(String, bool)>,
}

type Shared = Arc<Mutex<Seen>>;

fn note(seen: &Shared, f: impl FnOnce(&mut Seen)) {
    f(&mut seen.lock().unwrap_or_else(PoisonError::into_inner));
}

pub struct ViewIvars {
    seen: Shared,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond the main thread, and this
    // class has no Drop.
    #[unsafe(super(NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "ProstirProbeInputView"]
    #[ivars = ViewIvars]
    struct InputView;

    unsafe impl NSObjectProtocol for InputView {}

    impl InputView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let clicks = event.clickCount();
            note(&self.ivars().seen, |s| s.left.push(clicks));
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {
            note(&self.ivars().seen, |s| s.right += 1);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let precise = event.hasPreciseScrollingDeltas();
            let dy = event.scrollingDeltaY();
            note(&self.ivars().seen, |s| s.scrolls.push((precise, dy)));
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let chars = event.characters().map(|c| c.to_string()).unwrap_or_default();
            let shift = event.modifierFlags().contains(NSEventModifierFlags::Shift);
            note(&self.ivars().seen, |s| s.keys.push((chars, shift)));
        }
    }
);

impl InputView {
    fn new(mtm: MainThreadMarker, frame: CGRect, seen: Shared) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ViewIvars { seen });
        // SAFETY: NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

thread_local! {
    /// The test window, kept on the main thread while the check runs.
    static WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
}

/// The AppKit screen of display `id`, by its frame (AppKit's coordinates).
fn screen_frame(mtm: MainThreadMarker, id: CGDirectDisplayID) -> Option<CGRect> {
    let key = NSString::from_str("NSScreenNumber");
    NSScreen::screens(mtm).iter().find_map(|screen| {
        let number = screen.deviceDescription().objectForKey(&key)?;
        let number = number.downcast_ref::<NSNumber>()?;
        (number.unsignedIntValue() == id).then(|| screen.frame())
    })
}

/// The height of the main screen, which turns AppKit's coordinates (from the bottom)
/// into CoreGraphics' (from the top).
fn flip_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm)
        .iter()
        .next()
        .map_or(0.0, |s| s.frame().size.height)
}

/// Makes the window in the middle of `screen` (AppKit's coordinates), in front and
/// key. Its content area in CoreGraphics' coordinates.
fn open_window(mtm: MainThreadMarker, screen: CGRect, seen: Shared, force: bool) -> CGRect {
    let content = CGRect {
        origin: CGPoint {
            x: screen.origin.x + (screen.size.width - WIDTH) / 2.0,
            y: screen.origin.y + (screen.size.height - HEIGHT) / 2.0,
        },
        size: CGSize {
            width: WIDTH,
            height: HEIGHT,
        },
    };
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    // SAFETY: a valid frame, style and backing; kept (not released when closed) until
    // `close_window`.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            content,
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(&NSString::from_str(TITLE));
    window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
    let view = InputView::new(
        mtm,
        CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: content.size,
        },
        seen,
    );
    window.setContentView(Some(&view));
    window.makeFirstResponder(Some(&view));
    window.makeKeyAndOrderFront(None);
    super::ui::activate(&NSApplication::sharedApplication(mtm), force);
    let inner = window.contentRectForFrameRect(window.frame());
    WINDOW.with(|w| *w.borrow_mut() = Some(window));
    let flip = flip_height(mtm);
    CGRect {
        origin: CGPoint {
            x: inner.origin.x,
            y: flip - inner.origin.y - inner.size.height,
        },
        size: inner.size,
    }
}

fn close_window() {
    let _ = on_main(MAIN_WAIT, |_| forget_window());
}

/// Closes the test window, if it is still there; on the main thread (after a hung
/// check too, before the last window).
pub fn forget_window() {
    if let Some(window) = WINDOW.with(|w| w.borrow_mut().take()) {
        window.close();
    }
}

/// Whether events may go to `at` (CoreGraphics' coordinates): the probe is the
/// frontmost program, its window is key, and the window under the point is its own.
fn ours_at(at: CGPoint) -> Result<(), String> {
    on_main(MAIN_WAIT, move |mtm| {
        let app = NSApplication::sharedApplication(mtm);
        let front = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map(|a| a.processIdentifier());
        // SAFETY: no state.
        let own = unsafe { libc::getpid() };
        let Some(window) = WINDOW.with(|w| w.borrow().clone()) else {
            return Err("the test window is gone".to_owned());
        };
        if front != Some(own) || !app.isActive() {
            return Err("another program is in front".to_owned());
        }
        if !window.isKeyWindow() {
            return Err("the test window is not the key window".to_owned());
        }
        let point = CGPoint {
            x: at.x,
            y: flip_height(mtm) - at.y,
        };
        let under = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(point, 0, mtm);
        if under != window.windowNumber() {
            return Err("another window is under the point".to_owned());
        }
        Ok(())
    })
    .unwrap_or_else(|| Err("the main thread did not answer".to_owned()))
}

/// Puts the pointer back on `at` and makes sure a mouse event there can reach only
/// the probe's window: asked before every one, since the person may move the mouse
/// or another window may come up in between.
fn guard(at: CGPoint) -> Result<(), String> {
    let _ = CGWarpMouseCursorPosition(at);
    thread::sleep(Duration::from_millis(30));
    if !pointer().is_some_and(|p| near(p, at)) {
        return Err("the pointer was not where it was put".to_owned());
    }
    ours_at(at)
}

/// A mouse event at `at`, posted as the hardware's (only after [`guard`]).
fn mouse(kind: CGEventType, button: CGMouseButton, at: CGPoint, clicks: i64) -> Result<(), String> {
    guard(at)?;
    let event = CGEvent::new_mouse_event(None, kind, at, button);
    if let Some(e) = &event {
        CGEvent::set_integer_value_field(Some(e), CGEventField::MouseEventClickState, clicks);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(e));
    }
    Ok(())
}

fn click(button: CGMouseButton, at: CGPoint, clicks: i64) -> Result<(), String> {
    let (down, up) = if button == CGMouseButton::Right {
        (CGEventType::RightMouseDown, CGEventType::RightMouseUp)
    } else {
        (CGEventType::LeftMouseDown, CGEventType::LeftMouseUp)
    };
    mouse(down, button, at, clicks)?;
    mouse(up, button, at, clicks)
}

fn scroll(unit: CGScrollEventUnit, amount: i32, at: CGPoint) -> Result<(), String> {
    guard(at)?;
    let event = CGEvent::new_scroll_wheel_event2(None, unit, 1, amount, 0, 0);
    if let Some(e) = &event {
        CGEvent::set_location(Some(e), at);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(e));
    }
    Ok(())
}

/// A key press and release, posted to this process only, so it cannot reach another
/// program; with `text`, the event types that text instead of the key's own letter.
fn key(flags: CGEventFlags, text: Option<&str>) {
    // SAFETY: no state.
    let own = unsafe { libc::getpid() };
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, KEY_A, down);
        if let Some(e) = &event {
            CGEvent::set_flags(Some(e), flags);
            if let Some(text) = text {
                let units: Vec<u16> = text.encode_utf16().collect();
                // SAFETY: `units.len()` UTF-16 units at the pointer.
                unsafe {
                    CGEvent::keyboard_set_unicode_string(Some(e), units.len() as _, units.as_ptr());
                }
            }
            CGEvent::post_to_pid(own, Some(e));
        }
    }
}

/// The test window's Accessibility element, found by its title.
fn ax_window() -> Result<CFRetained<ax::Element>, String> {
    let app = ax::own_app().ok_or("no Accessibility element for the probe")?;
    let windows = ax::get(&app, "AXWindows").map_err(ax::error_text)?;
    let windows = windows
        .downcast_ref::<CFArray>()
        .ok_or("the window list is no array")?;
    // SAFETY: the list holds AXUIElements.
    let windows: &CFArray<CFType> = unsafe { windows.cast_unchecked() };
    windows
        .iter()
        .find(|w| {
            ax::get(w, "AXTitle").is_ok_and(|t| {
                t.downcast_ref::<CFString>()
                    .is_some_and(|t| t.to_string() == TITLE)
            })
        })
        .ok_or_else(|| "the test window is not among the probe's windows".to_owned())
}

/// Runs `work` with the test window's Accessibility element on the main thread. The
/// probe's Accessibility calls on its own windows are served inside the probe, on
/// the calling thread, and they change AppKit's windows, which only the main thread
/// may do (from a check's thread macOS stops the program). The main thread keeps
/// serving its queue while a check runs, and the check holds nothing it needs.
fn on_window<R: Send + 'static>(
    work: impl FnOnce(&ax::Element) -> R + Send + 'static,
) -> Result<R, String> {
    on_main(AX_WAIT, move |_| ax_window().map(|w| work(&w)))
        .unwrap_or_else(|| Err("the main thread did not answer".to_owned()))
}

/// Sets `attribute` of the test window to the value `value` makes, on the main thread.
fn ax_set(
    attribute: &'static str,
    value: impl FnOnce() -> Option<CFRetained<CFType>> + Send + 'static,
) -> Result<(), String> {
    on_window(move |w| match value() {
        Some(v) => ax::set(w, attribute, &v).map_err(ax::error_text),
        None => Err("no AXValue".to_owned()),
    })?
}

/// The test window's position, read on the main thread.
fn window_position() -> Option<CGPoint> {
    on_window(ax_position).ok().flatten()
}

/// The test window's size, read on the main thread.
fn window_size() -> Option<CGSize> {
    on_window(ax_size).ok().flatten()
}

fn ax_position(window: &ax::Element) -> Option<CGPoint> {
    ax::get(window, "AXPosition")
        .ok()
        .and_then(|v| ax::as_point(&v))
}

fn ax_size(window: &ax::Element) -> Option<CGSize> {
    ax::get(window, "AXSize").ok().and_then(|v| ax::as_size(&v))
}

fn ax_full_screen(window: &ax::Element) -> Option<bool> {
    ax::get(window, "AXFullScreen")
        .ok()
        .and_then(|v| v.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool))
}

fn wait_for(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if done() {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Posts the events and reports which arrived; whether all did.
fn events(out: &Outcome, seen: &Shared, at: CGPoint) -> bool {
    if let Err(why) = ours_at(at) {
        out.no("Events posted", format!("nothing posted: {why}"));
        return false;
    }
    let mouse_events = || -> Result<(), String> {
        click(CGMouseButton::Left, at, 1)?;
        thread::sleep(Duration::from_millis(700));
        click(CGMouseButton::Left, at, 1)?;
        click(CGMouseButton::Left, at, 2)?;
        thread::sleep(SETTLE);
        click(CGMouseButton::Right, at, 1)?;
        thread::sleep(SETTLE);
        scroll(CGScrollEventUnit::Line, -3, at)?;
        thread::sleep(SETTLE);
        scroll(CGScrollEventUnit::Pixel, -40, at)?;
        thread::sleep(SETTLE);
        Ok(())
    };
    let mouse_posted = match mouse_events() {
        Ok(()) => true,
        Err(why) => {
            out.no("Mouse events posted", format!("stopped: {why}"));
            false
        }
    };
    // Keys reach only this process, and only its key window takes them.
    let keys_posted = if mouse_posted {
        match ours_at(at) {
            Ok(()) => {
                key(CGEventFlags::MaskShift, None);
                thread::sleep(SETTLE);
                key(CGEventFlags::empty(), Some(LETTER));
                thread::sleep(SETTLE);
                true
            }
            Err(why) => {
                out.no("Keys posted", format!("nothing posted: {why}"));
                false
            }
        }
    } else {
        out.no(
            "Keys posted",
            "nothing posted, since the mouse events stopped",
        );
        false
    };
    thread::sleep(SETTLE);

    let s = seen.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = true;
    let mut line = |what: &str, ok: bool, detail: String| {
        all &= ok;
        out.check(what, ok, detail);
    };
    line(
        "Left click arrived",
        s.left.contains(&1),
        format!("click counts seen: {:?}", s.left),
    );
    line("Double click arrived", s.left.contains(&2), String::new());
    line("Right click arrived", s.right > 0, format!("{}", s.right));
    let by = |precise: bool| {
        s.scrolls
            .iter()
            .filter(|(p, _)| *p == precise)
            .map(|(_, dy)| format!("{dy:.1}"))
            .collect::<Vec<_>>()
    };
    let (lines, pixels) = (by(false), by(true));
    line(
        "Scroll by lines arrived",
        !lines.is_empty(),
        format!("deltas {}", lines.join(", ")),
    );
    line(
        "Scroll by pixels arrived",
        !pixels.is_empty(),
        format!("deltas {}", pixels.join(", ")),
    );
    if keys_posted {
        // The letter depends on the keyboard layout in use, so any letter with Shift held
        // counts.
        let shifted: Vec<_> = s
            .keys
            .iter()
            .filter(|(c, shift)| *shift && !c.is_empty())
            .map(|(c, _)| c.as_str())
            .collect();
        line(
            "Key with Shift arrived",
            !shifted.is_empty(),
            format!("typed {}", shifted.join(", ")),
        );
        line(
            "Ukrainian letter arrived",
            s.keys.iter().any(|(c, _)| c == LETTER),
            format!("{} keys seen", s.keys.len()),
        );
    } else {
        all = false;
    }
    all
}

/// Moves, resizes and puts the window in full screen and back through the
/// Accessibility API, every call on the main thread (see [`on_window`]); whether all
/// of it worked.
fn control(out: &Outcome, other: CGDirectDisplayID) -> bool {
    if let Err(e) = on_window(|_| ()) {
        out.error("Test window found through Accessibility", e);
        return false;
    }
    out.yes(
        "Test window found through Accessibility",
        "window control runs on the main thread",
    );
    let mut all = true;

    let b = CGDisplayBounds(other);
    let target = CGPoint {
        x: b.origin.x + 100.0,
        y: b.origin.y + 100.0,
    };
    let moved = match ax_set("AXPosition", move || ax::point_value(target)) {
        Ok(()) => {
            let ok = wait_for(Duration::from_secs(1), || {
                window_position().is_some_and(|p| near(p, target))
            });
            let p = window_position();
            out.check(
                "Window moved to the other virtual display",
                ok,
                match p {
                    Some(p) => format!(
                        "asked for ({:.0}, {:.0}), read back ({:.0}, {:.0})",
                        target.x, target.y, p.x, p.y
                    ),
                    None => "position not readable".to_owned(),
                },
            );
            ok
        }
        Err(e) => {
            out.error("Window moved to the other virtual display", e);
            false
        }
    };
    all &= moved;

    let size = CGSize {
        width: 640.0,
        height: 420.0,
    };
    let resized = match ax_set("AXSize", move || ax::size_value(size)) {
        Ok(()) => {
            let close = |s: CGSize| {
                (s.width - size.width).abs() <= 1.0 && (s.height - size.height).abs() <= 1.0
            };
            let ok = wait_for(Duration::from_secs(1), || window_size().is_some_and(close));
            let s = window_size();
            out.check(
                "Window resized",
                ok,
                match s {
                    Some(s) => format!(
                        "asked for {:.0}x{:.0}, read back {:.0}x{:.0}",
                        size.width, size.height, s.width, s.height
                    ),
                    None => "size not readable".to_owned(),
                },
            );
            ok
        }
        Err(e) => {
            out.error("Window resized", e);
            false
        }
    };
    all &= resized;

    for (on, label) in [
        (true, "Window put in full screen"),
        (false, "Window back from full screen"),
    ] {
        let set = on_window(move |w| {
            ax::set(w, "AXFullScreen", CFBoolean::new(on)).map_err(ax::error_text)
        });
        match set.and_then(|r| r) {
            Ok(()) => {
                let ok = wait_for(FULL_SCREEN_WAIT, || {
                    on_window(ax_full_screen).ok().flatten() == Some(on)
                });
                let detail = match window_size() {
                    Some(s) => format!("size read back {:.0}x{:.0}", s.width, s.height),
                    None => String::new(),
                };
                out.check(label, ok, detail);
                all &= ok;
            }
            Err(e) => {
                out.error(label, e);
                all = false;
            }
        }
        // The animation of the space has to end before the next change.
        thread::sleep(Duration::from_millis(800));
    }
    all
}

pub fn check(ctx: &Ctx, out: &Outcome) {
    if !ctx.input {
        out.info("Input check", "not asked for, so skipped");
        out.mean("not checked: it was not asked for.");
        return;
    }
    if !ax::trusted() {
        out.no("Accessibility", "not granted, so nothing was posted");
        out.mean(format!(
            "not checked: Accessibility is not granted to {}.",
            ctx.who()
        ));
        return;
    }
    let Some(original) = pointer() else {
        out.error("Pointer position read", "CGEventCreate gave nothing");
        out.mean("not checked: the pointer's position could not be read.");
        return;
    };
    let first = VirtualDisplay::ready(Spec::hidpi_1080(161));
    let second = VirtualDisplay::ready(Spec::hidpi_1080(162));
    let (first, second) = match (first, second) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            out.error("Two virtual displays", e);
            out.mean("not checked: no virtual displays (see Virtual displays).");
            return;
        }
    };
    // AppKit learns of a new display a moment later, on the main thread.
    let id = first.id;
    let mut screen = None;
    let start = Instant::now();
    while screen.is_none() && start.elapsed() < MAIN_WAIT {
        screen = on_main(MAIN_WAIT, move |mtm| screen_frame(mtm, id)).flatten();
        if screen.is_none() {
            thread::sleep(Duration::from_millis(200));
        }
    }
    let Some(screen) = screen else {
        out.error(
            "Virtual display known to AppKit",
            "not listed in NSScreen.screens",
        );
        out.mean("not checked: AppKit did not see the virtual display.");
        return;
    };
    let seen: Shared = Arc::default();
    let shared = Arc::clone(&seen);
    let force = !ctx.app;
    let Some(content) = on_main(MAIN_WAIT, move |mtm| {
        open_window(mtm, screen, shared, force)
    }) else {
        out.error("Test window opened", "the main thread did not answer");
        out.mean("not checked: the test window could not be made.");
        return;
    };
    let center = CGPoint {
        x: content.origin.x + content.size.width / 2.0,
        y: content.origin.y + content.size.height / 2.0,
    };
    let b = CGDisplayBounds(first.id);
    let on_display = center.x >= b.origin.x
        && center.x < b.origin.x + b.size.width
        && center.y >= b.origin.y
        && center.y < b.origin.y + b.size.height;
    out.check(
        "Test window opened on the virtual display",
        on_display,
        format!("middle at ({:.0}, {:.0})", center.x, center.y),
    );
    // The window has a moment to come forward, then the pointer goes onto it.
    thread::sleep(Duration::from_millis(500));
    let _ = CGWarpMouseCursorPosition(center);
    thread::sleep(Duration::from_millis(150));
    let over = pointer().is_some_and(|p| near(p, center));
    out.check("Pointer over the test window", over, "");

    let events_ok = on_display && over && events(out, &seen, center);
    if !(on_display && over) {
        out.no(
            "Events posted",
            "nothing posted: the window or the pointer was not in place",
        );
    }
    let _ = CGWarpMouseCursorPosition(original);
    let control_ok = control(out, second.id);
    close_window();
    thread::sleep(Duration::from_millis(300));
    drop((first, second));
    out.check(
        "Pointer put back where it was",
        pointer().is_some_and(|p| near(p, original)),
        "",
    );

    out.mean(if events_ok {
        "clicks, double clicks, right clicks, scrolling (lines and pixels), keys with Shift \
         and typed Ukrainian letters all reach a window: Prostir can drive this Mac from the \
         headset."
    } else {
        "not every posted event reached the probe's window; see the lines above."
    });
    out.mean(if control_ok {
        "a window can be moved between displays, resized and put in full screen and back \
         through Accessibility, as Prostir would arrange windows."
    } else {
        "not all window control through Accessibility worked; see the lines above."
    });
}
