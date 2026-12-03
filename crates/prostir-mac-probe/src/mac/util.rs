//! Small helpers the checks share.

use std::ffi::{CString, c_void};
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_foundation::NSError;

/// Moves an Objective-C or CoreFoundation object to another thread. The objects sent
/// this way (shareable content, frames, sessions) are immutable or documented as safe
/// to use from any thread; the bindings just do not say so.
pub struct SendBox<T>(pub T);

// SAFETY: see above; each use is one of those objects.
unsafe impl<T> Send for SendBox<T> {}

impl<T> SendBox<T> {
    /// The value, taken out whole (a closure that used the field would capture only
    /// the field, which is not `Send`).
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// Runs `work` on the main thread (through the main queue, which the main thread
/// serves while it waits for a check) and gives its result, or `None` when the main
/// thread did not get to it within `timeout`. AppKit's windows and views live there.
pub fn on_main<R: Send + 'static>(
    timeout: Duration,
    work: impl FnOnce(MainThreadMarker) -> R + Send + 'static,
) -> Option<R> {
    let (tx, rx) = mpsc::channel();
    DispatchQueue::main().exec_async(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            let _ = tx.send(work(mtm));
        }
    });
    rx.recv_timeout(timeout).ok()
}

/// The text of an `NSError` out-parameter or callback argument, `None` for no error.
pub fn ns_error_text(err: *mut NSError) -> Option<String> {
    // SAFETY: macOS passes either null or a valid error.
    let err = unsafe { err.as_ref() }?;
    Some(describe_error(err))
}

pub fn describe_error(err: &NSError) -> String {
    format!(
        "{} ({} {})",
        err.localizedDescription(),
        err.domain(),
        err.code()
    )
}

/// Starts something that ends by calling a completion handler with an optional
/// `NSError`, and waits for it at most `timeout`.
pub fn wait_completion(
    timeout: Duration,
    start: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>),
) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |err: *mut NSError| {
        let _ = tx.send(ns_error_text(err));
    });
    start(&block);
    match rx.recv_timeout(timeout) {
        Ok(None) => Ok(()),
        Ok(Some(e)) => Err(e),
        Err(_) => Err(format!(
            "no answer from macOS within {} s",
            timeout.as_secs()
        )),
    }
}

/// A four-character code as text ('420v'), or in hex when it is not printable.
pub fn fourcc(code: u32) -> String {
    let bytes = code.to_be_bytes();
    if bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
        format!("'{}'", String::from_utf8_lossy(&bytes))
    } else {
        format!("0x{code:08x}")
    }
}

/// A `sysctl` value by name, as bytes.
fn sysctl_bytes(name: &str) -> Option<Vec<u8>> {
    let name = CString::new(name).ok()?;
    let mut size = 0usize;
    // SAFETY: a valid name; a null buffer asks for the size only.
    let ret = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if ret != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size];
    // SAFETY: the buffer is `size` bytes long, and the call writes at most that.
    let ret = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast::<c_void>(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if ret != 0 {
        return None;
    }
    buf.truncate(size);
    Some(buf)
}

/// A text `sysctl` value ("hw.model").
pub fn sysctl_string(name: &str) -> Option<String> {
    let mut bytes = sysctl_bytes(name)?;
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// A number `sysctl` value, 4 or 8 bytes ("hw.memsize").
pub fn sysctl_u64(name: &str) -> Option<u64> {
    let bytes = sysctl_bytes(name)?;
    match bytes.len() {
        4 => Some(u64::from(u32::from_ne_bytes(bytes.try_into().ok()?))),
        8 => Some(u64::from_ne_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

/// Mean and worst of a list of milliseconds.
pub fn mean_worst(ms: &[f64]) -> Option<(f64, f64)> {
    if ms.is_empty() {
        return None;
    }
    let mean = ms.iter().sum::<f64>() / ms.len() as f64;
    let worst = ms.iter().copied().fold(0.0, f64::max);
    Some((mean, worst))
}
