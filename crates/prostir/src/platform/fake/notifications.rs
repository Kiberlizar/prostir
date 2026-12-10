//! Watching the desktop's notifications, which the fake PC has none of.

pub struct Watcher;

/// The fake PC shows no notifications.
pub fn watch(_show: impl Fn(String) + Send + 'static) -> Option<Watcher> {
    None
}
