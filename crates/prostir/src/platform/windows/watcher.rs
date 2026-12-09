//! The sockets' watcher on Windows: `prostir serve` holding the sockets and sleeping
//! on `WSAEventSelect` events, a named event that asks for the window, and the full
//! program's process handle (see the plan for Windows). Not there yet: `prostir serve`
//! says so and ends.

use anyhow::{Result, bail};

use crate::i18n::t;
use crate::platform::sockets::Sockets;
use crate::wake::{Sorted, Start};

/// The light phase: only under systemd's socket, which Windows does not have.
pub fn sort(_sockets: &Sockets) -> Result<Option<Sorted>> {
    bail!("{}", t("pc-windows-no-system-holds-the-sockets"))
}

/// The sockets' watcher: not there yet.
#[allow(
    clippy::needless_pass_by_value,
    reason = "the same signature as Linux's watcher, which owns the sockets"
)]
pub fn watch(_sockets: Sockets, _start: Start, _window: bool) -> Result<i32> {
    bail!("{}", t("pc-windows-the-watcher-does-not-run-yet"))
}
