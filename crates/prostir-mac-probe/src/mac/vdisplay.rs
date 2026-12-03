//! Virtual displays through `CGVirtualDisplay`, a private class of CoreGraphics (macOS
//! 11 and later) with no public header and no Rust bindings. Its methods are declared
//! here from what is publicly known of it (the class dump that open projects such as
//! DeskPad build on): a descriptor (`CGVirtualDisplayDescriptor`) names the display and
//! its largest size, `CGVirtualDisplay` makes it from the descriptor, and settings
//! (`CGVirtualDisplaySettings`, with `CGVirtualDisplayMode`s) give it its modes.
//!
//! Every selector is asked about (`respondsToSelector:`) before it is sent: a private
//! API may change between versions of macOS, and the report should say which part is
//! missing rather than the program dying of an Objective-C exception.
//!
//! A display lives as long as its object: dropping [`VirtualDisplay`] removes it, and
//! so does the end of the process, also after a crash.

use std::thread;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{msg_send, sel};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CGSize};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayCopyAllDisplayModes, CGDisplayCopyDisplayMode, CGDisplayMode,
    CGDisplaySetDisplayMode, CGError, kCGDisplayShowDuplicateLowResolutionModes,
};
use objc2_foundation::{NSArray, NSString};

use super::system::active_displays;

/// What to make.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Size in points; with `hidpi`, the pixels are twice that each way.
    pub width: u32,
    pub height: u32,
    pub hidpi: bool,
    pub refresh: f64,
    /// Different for each display alive at once, so macOS keeps them apart.
    pub serial: u32,
}

impl Spec {
    /// 1920x1080 points at 60 Hz, HiDPI (3840x2160 pixels): the display Prostir would
    /// make first.
    pub const fn hidpi_1080(serial: u32) -> Self {
        Self {
            width: 1920,
            height: 1080,
            hidpi: true,
            refresh: 60.0,
            serial,
        }
    }
}

pub struct VirtualDisplay {
    pub id: CGDirectDisplayID,
    /// Held: the display goes away when this is released.
    display: Retained<AnyObject>,
    _queue: DispatchRetained<DispatchQueue>,
}

impl std::fmt::Debug for VirtualDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualDisplay")
            .field("id", &self.id)
            .finish()
    }
}

/// Whether macOS has the private class at all.
pub fn available() -> bool {
    AnyClass::get(c"CGVirtualDisplay").is_some()
        && AnyClass::get(c"CGVirtualDisplayDescriptor").is_some()
        && AnyClass::get(c"CGVirtualDisplaySettings").is_some()
        && AnyClass::get(c"CGVirtualDisplayMode").is_some()
}

fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass, String> {
    AnyClass::get(name).ok_or_else(|| format!("no class {}", name.to_string_lossy()))
}

fn responds(obj: &AnyObject, sel: Sel) -> bool {
    // SAFETY: `respondsToSelector:` is NSObject's, which these classes inherit.
    unsafe { msg_send![obj, respondsToSelector: sel] }
}

fn need(obj: &AnyObject, sel: Sel) -> Result<(), String> {
    if responds(obj, sel) {
        Ok(())
    } else {
        Err(format!(
            "the private API has no {}",
            sel.name().to_string_lossy()
        ))
    }
}

impl VirtualDisplay {
    /// Makes a display and gives it its mode. It is not yet in the active list when
    /// this returns; [`wait_listed`] waits for that.
    pub fn create(spec: Spec) -> Result<Self, String> {
        let descriptor_class = class(c"CGVirtualDisplayDescriptor")?;
        let display_class = class(c"CGVirtualDisplay")?;

        let scale = if spec.hidpi { 2 } else { 1 };
        let (max_w, max_h) = (spec.width * scale, spec.height * scale);
        // About 110 points per inch, a desktop monitor's density: macOS picks its
        // default scaling partly from the physical size.
        let size_mm = CGSize {
            width: f64::from(spec.width) * 25.4 / 110.0,
            height: f64::from(spec.height) * 25.4 / 110.0,
        };
        // Callbacks of the display (such as its end) go to a queue of its own: a
        // command-line program does not run the main queue on its own.
        let queue = DispatchQueue::new("prostir.probe.virtual-display", None);
        let name = NSString::from_str("Prostir probe");

        // SAFETY: the selectors are checked before they are sent, and the argument
        // types follow the class dump: unsigned int for sizes and IDs, CGSize,
        // NSString, dispatch_queue_t.
        let display: Retained<AnyObject> = unsafe {
            let descriptor: Retained<AnyObject> = msg_send![descriptor_class, new];
            need(&descriptor, sel!(setDispatchQueue:))?;
            let () = msg_send![&descriptor, setDispatchQueue: &*queue];
            need(&descriptor, sel!(setName:))?;
            let () = msg_send![&descriptor, setName: &*name];
            need(&descriptor, sel!(setMaxPixelsWide:))?;
            let () = msg_send![&descriptor, setMaxPixelsWide: max_w];
            need(&descriptor, sel!(setMaxPixelsHigh:))?;
            let () = msg_send![&descriptor, setMaxPixelsHigh: max_h];
            need(&descriptor, sel!(setSizeInMillimeters:))?;
            let () = msg_send![&descriptor, setSizeInMillimeters: size_mm];
            // Made-up vendor and product numbers; the serial tells displays apart.
            need(&descriptor, sel!(setVendorID:))?;
            let () = msg_send![&descriptor, setVendorID: 0x5052_u32];
            need(&descriptor, sel!(setProductID:))?;
            let () = msg_send![&descriptor, setProductID: 0x0001_u32];
            need(&descriptor, sel!(setSerialNum:))?;
            let () = msg_send![&descriptor, setSerialNum: spec.serial];

            let allocated: Allocated<AnyObject> = msg_send![display_class, alloc];
            let display: Option<Retained<AnyObject>> =
                msg_send![allocated, initWithDescriptor: &*descriptor];
            display.ok_or("macOS refused to make the display (initWithDescriptor: gave nil)")?
        };

        // With HiDPI the modes are in pixels, and macOS offers each at half size in
        // points too; the plain size is listed as well so either is there.
        let mut modes = vec![(max_w, max_h, spec.refresh)];
        if spec.hidpi {
            modes.push((spec.width, spec.height, spec.refresh));
        }
        apply_settings(&display, spec.hidpi, &modes)?;
        need(&display, sel!(displayID))?;
        // SAFETY: a property of the class, CGDirectDisplayID (unsigned int).
        let id: CGDirectDisplayID = unsafe { msg_send![&display, displayID] };
        if id == 0 {
            return Err("the display has no ID".into());
        }
        Ok(Self {
            id,
            display,
            _queue: queue,
        })
    }

    /// Makes the display, waits until it is listed, and turns on its HiDPI mode when
    /// it has one: what the checks that need a display to work with start from.
    pub fn ready(spec: Spec) -> Result<Self, String> {
        let display = Self::create(spec)?;
        if !wait_listed(display.id, true, Duration::from_secs(3)) {
            return Err("the display was made but macOS does not list it".into());
        }
        if spec.hidpi {
            let _ = use_hidpi(display.id, spec.width as usize);
        }
        Ok(display)
    }
}

impl VirtualDisplay {
    /// Gives a live display new modes (pixel width, height, refresh rate), as
    /// `applySettings:` does when a display changes size. None may be larger than the
    /// size the display was made with.
    pub fn apply_modes(&self, hidpi: bool, modes: &[(u32, u32, f64)]) -> Result<(), String> {
        apply_settings(&self.display, hidpi, modes)
    }
}

/// Makes `CGVirtualDisplaySettings` with `modes` and applies them to `display`.
fn apply_settings(
    display: &AnyObject,
    hidpi: bool,
    modes: &[(u32, u32, f64)],
) -> Result<(), String> {
    let settings_class = class(c"CGVirtualDisplaySettings")?;
    let mode_class = class(c"CGVirtualDisplayMode")?;
    // SAFETY: the selectors are checked before they are sent; the argument types
    // follow the class dump (unsigned int, NSUInteger, double, NSArray).
    let applied: bool = unsafe {
        let settings: Retained<AnyObject> = msg_send![settings_class, new];
        need(&settings, sel!(setHiDPI:))?;
        let () = msg_send![&settings, setHiDPI: u32::from(hidpi)];
        let mut list = Vec::new();
        for &(w, h, hz) in modes {
            let allocated: Allocated<AnyObject> = msg_send![mode_class, alloc];
            let mode: Option<Retained<AnyObject>> = msg_send![
                allocated,
                initWithWidth: w as usize,
                height: h as usize,
                refreshRate: hz
            ];
            list.push(mode.ok_or("macOS refused a display mode")?);
        }
        let list = NSArray::from_retained_slice(&list);
        need(&settings, sel!(setModes:))?;
        let () = msg_send![&settings, setModes: &*list];
        need(display, sel!(applySettings:))?;
        msg_send![display, applySettings: &*settings]
    };
    if applied {
        Ok(())
    } else {
        Err("macOS refused the display's settings (applySettings: gave NO)".into())
    }
}

/// Waits until `id` is (or, with `listed` false, is no longer) among the active
/// displays; whether that happened within `timeout`.
pub fn wait_listed(id: CGDirectDisplayID, listed: bool, timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if active_displays().contains(&id) == listed {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Switches the display to its HiDPI mode `width` points wide (twice that in pixels),
/// if it has one. Whether it is in such a mode afterwards.
pub fn use_hidpi(id: CGDirectDisplayID, width: usize) -> Result<bool, String> {
    let is_hidpi = |mode: &CGDisplayMode| {
        CGDisplayMode::width(Some(mode)) == width
            && CGDisplayMode::pixel_width(Some(mode)) == width * 2
    };
    if CGDisplayCopyDisplayMode(id).is_some_and(|m| is_hidpi(&m)) {
        return Ok(true);
    }
    // The HiDPI modes are listed only when asked for ("duplicate low resolution").
    // SAFETY: a static of CoreGraphics.
    let key: &CFString = unsafe { kCGDisplayShowDuplicateLowResolutionModes };
    let options = CFDictionary::<CFString, CFBoolean>::from_slices(&[key], &[CFBoolean::new(true)]);
    // SAFETY: the options are a CFString to CFBoolean dictionary, as documented.
    let modes = unsafe { CGDisplayCopyAllDisplayModes(id, Some(options.as_opaque())) }
        .ok_or("macOS lists no modes for the display")?;
    // SAFETY: the array holds CGDisplayModes.
    let modes = unsafe { modes.cast_unchecked::<CGDisplayMode>() };
    let Some(mode) = modes.iter().find(|m| is_hidpi(m)) else {
        return Ok(false);
    };
    // SAFETY: a mode of this display; no options.
    let err = unsafe { CGDisplaySetDisplayMode(id, Some(&mode), None) };
    if err != CGError::Success {
        return Err(format!("CGDisplaySetDisplayMode error {}", err.0));
    }
    Ok(CGDisplayCopyDisplayMode(id).is_some_and(|m| is_hidpi(&m)))
}
