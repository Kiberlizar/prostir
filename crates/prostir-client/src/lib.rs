//! The headset's app: shows each monitor of the PC as an OpenXR layer, on any headset
//! with OpenXR on Android.
//!
//! Video frames are decoded by MediaCodec directly into Android surfaces owned by the
//! headset's compositor (XR_KHR_android_surface_swapchain), so pixels never pass
//! through this app's GPU code and text stays as sharp as the compositor can make it.
//!
//! The core (the model and its rules, what the menu shows) builds and is tested on any
//! system; the shell (`main_loop`, `platform`, the decoders) is Android's.

// No `unwrap` or `expect` outside tests (a panic is `unreachable!` or `assert!` with a
// message, a poisoned lock is recovered by the module's `lock` helper), and a clone of
// an `Arc` or `Rc` is written `Arc::clone(&x)`. Tests are exempt through `clippy.toml`.
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_ref_ptr)]

pub mod app;
pub mod autoscale;
pub mod background;
pub mod backoff;
pub mod caps;
pub mod clarity;
pub mod commands;
pub mod connecting;
pub mod cursors;
pub mod device;
pub mod frames;
pub mod ids;
pub mod interaction;
pub mod keyboard;
pub mod lang;
pub mod layers;
pub mod layout;
#[cfg(feature = "preview")]
pub mod metrics;
pub mod model;
#[expect(
    clippy::clone_on_ref_ptr,
    reason = "the network threads still write `x.clone()` for their `Arc`s; remove this once they are cleaned up"
)]
#[expect(
    clippy::disallowed_types,
    reason = "the network threads are the shell: they key their tables by what the PC sends and nothing there is replayed from a seed"
)]
pub mod net;
pub mod note;
pub mod outbox;
pub mod palette;
pub mod panic_log;
pub mod pending;
pub mod persist;
pub mod physical;
pub mod platform;
pub mod presence;
pub mod profiles;
#[cfg(all(feature = "selftest", not(feature = "store")))]
pub mod selftest;
pub mod session;
pub mod settings;
pub mod ui;
pub mod video;
pub mod view;
pub mod world;

/// The preview build (`PROSTIR_PREVIEW=1 scripts/build-apk.sh`, the feature `preview`):
/// the menu has its "For development" part and the numbers next to the monitor looked
/// at. Never the store's build: that code is not even built there.
pub const PREVIEW: bool = cfg!(feature = "preview");

#[cfg(all(feature = "preview", feature = "store"))]
compile_error!("the preview build is never a store build: `preview` and `store` together");

#[cfg(target_os = "android")]
mod alloc_count;
#[cfg(target_os = "android")]
mod main_loop;
#[cfg(test)]
mod test_rng;
