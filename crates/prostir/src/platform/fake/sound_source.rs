//! Following which app makes sound, which the fake PC has none of.

use std::sync::Arc;

use crate::platform::{OutputKey, WindowList};

/// No app plays sound on the fake PC.
pub struct Watcher;

impl Watcher {
    pub fn start(_windows: Option<Arc<dyn WindowList>>) -> Self {
        Self
    }

    pub fn output(&self) -> Option<OutputKey> {
        None
    }
}
