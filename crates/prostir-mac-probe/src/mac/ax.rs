//! The Accessibility API (HIServices), declared here by hand: the probe needs a few of
//! its functions, used only on the probe's own process and windows.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFRetained, CFString, CFType, CGPoint, CGSize,
};

/// An `AXUIElementRef` (a CoreFoundation object).
pub type Element = CFType;

/// `kAXValueCGPointType` and `kAXValueCGSizeType`.
const VALUE_POINT: u32 = 1;
const VALUE_SIZE: u32 = 2;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// Whether this process may use the Accessibility API. A C `Boolean`.
    fn AXIsProcessTrusted() -> u8;
    /// The same, showing macOS's prompt when the options ask for it.
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXUIElementCreateApplication(pid: libc::pid_t) -> *mut Element;
    fn AXUIElementCopyAttributeValue(
        element: &Element,
        attribute: &CFString,
        value: *mut *mut CFType,
    ) -> i32;
    fn AXUIElementSetAttributeValue(element: &Element, attribute: &CFString, value: &CFType)
    -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> *mut CFType;
    fn AXValueGetValue(value: &CFType, kind: u32, out: *mut c_void) -> u8;
}

/// Whether this process may use the Accessibility API; asks nothing.
pub fn trusted() -> bool {
    // SAFETY: no arguments, no state.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Whether this process may use the Accessibility API; when not, macOS shows its
/// prompt (once) that leads to System Settings.
pub fn ask_trust() -> bool {
    // SAFETY: a static of HIServices; the options are a CFString to CFBoolean
    // dictionary as documented.
    unsafe {
        let options = CFDictionary::<CFString, CFBoolean>::from_slices(
            &[kAXTrustedCheckOptionPrompt],
            &[CFBoolean::new(true)],
        );
        AXIsProcessTrustedWithOptions(ptr::from_ref(&*options).cast()) != 0
    }
}

/// The Accessibility element of this very process.
pub fn own_app() -> Option<CFRetained<Element>> {
    // SAFETY: a "Create" function: the element is ours to release.
    let raw = unsafe { AXUIElementCreateApplication(libc::getpid()) };
    // SAFETY: as above.
    NonNull::new(raw).map(|p| unsafe { CFRetained::from_raw(p) })
}

/// An attribute's value, or the AXError when there is none.
pub fn get(element: &Element, attribute: &str) -> Result<CFRetained<CFType>, i32> {
    let name = CFString::from_str(attribute);
    let mut value: *mut CFType = ptr::null_mut();
    // SAFETY: a valid element, name and out-pointer; a "Copy" function, so the value
    // is ours to release.
    let err = unsafe { AXUIElementCopyAttributeValue(element, &name, &raw mut value) };
    match NonNull::new(value) {
        Some(v) if err == 0 => {
            // SAFETY: not null, from a "Copy" function that succeeded: ours to release.
            Ok(unsafe { CFRetained::from_raw(v) })
        }
        _ => Err(if err == 0 { -25212 } else { err }),
    }
}

/// Sets an attribute; the AXError when that fails.
pub fn set(element: &Element, attribute: &str, value: &CFType) -> Result<(), i32> {
    let name = CFString::from_str(attribute);
    // SAFETY: a valid element, name and value.
    let err = unsafe { AXUIElementSetAttributeValue(element, &name, value) };
    if err == 0 { Ok(()) } else { Err(err) }
}

pub fn point_value(p: CGPoint) -> Option<CFRetained<CFType>> {
    // SAFETY: a CGPoint for the point type; a "Create" function.
    let raw = unsafe { AXValueCreate(VALUE_POINT, ptr::from_ref(&p).cast()) };
    // SAFETY: not null, from a "Create" function: ours to release.
    NonNull::new(raw).map(|p| unsafe { CFRetained::from_raw(p) })
}

pub fn size_value(s: CGSize) -> Option<CFRetained<CFType>> {
    // SAFETY: a CGSize for the size type; a "Create" function.
    let raw = unsafe { AXValueCreate(VALUE_SIZE, ptr::from_ref(&s).cast()) };
    // SAFETY: not null, from a "Create" function: ours to release.
    NonNull::new(raw).map(|p| unsafe { CFRetained::from_raw(p) })
}

pub fn as_point(value: &CFType) -> Option<CGPoint> {
    let mut p = CGPoint { x: 0.0, y: 0.0 };
    // SAFETY: an AXValue; the out-pointer is a CGPoint for the point type.
    (unsafe { AXValueGetValue(value, VALUE_POINT, (&raw mut p).cast()) } != 0).then_some(p)
}

pub fn as_size(value: &CFType) -> Option<CGSize> {
    let mut s = CGSize {
        width: 0.0,
        height: 0.0,
    };
    // SAFETY: an AXValue; the out-pointer is a CGSize for the size type.
    (unsafe { AXValueGetValue(value, VALUE_SIZE, (&raw mut s).cast()) } != 0).then_some(s)
}

/// The name of the common AXErrors.
pub fn error_text(err: i32) -> String {
    let name = match err {
        -25200 => "failure",
        -25201 => "illegal argument",
        -25202 => "invalid element",
        -25204 => "cannot complete (no answer)",
        -25205 => "attribute unsupported",
        -25206 => "action unsupported",
        -25211 => "API disabled (not trusted)",
        -25212 => "no value",
        _ => "",
    };
    if name.is_empty() {
        format!("AXError {err}")
    } else {
        format!("{name} (AXError {err})")
    }
}
