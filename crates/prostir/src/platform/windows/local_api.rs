//! The local API on Windows: a named pipe (`\\.\pipe\prostir-<SID>`) with lines of the
//! same JSON later. No transport yet: the service offers nothing, and a client finds
//! no Prostir.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use prostir_api::Request;

use crate::api::{Answer, Note, Outlet};
use crate::ctl::{ClientError, CtlClient, Watched};
use crate::events::EventSink;

/// Why there is no client.
const NO_TRANSPORT: &str = "the local API has no transport on Windows yet";

/// The service while it runs: never, yet.
pub struct Service;

impl Service {
    pub fn finish(self, _for_good: bool) {}
}

/// Offers the API: not yet.
#[allow(
    clippy::needless_pass_by_value,
    reason = "the same signature as Linux's, which keeps them"
)]
pub fn serve(_events: EventSink, _outlet: Outlet, _notes: Receiver<Note>) -> Option<Service> {
    log::warn!("{NO_TRANSPORT}");
    None
}

/// The client of `prostir ctl` and `prostir`: there is none yet.
pub struct Client;

impl Client {
    pub fn connect(_timeout: Duration) -> Result<Self, ClientError> {
        Err(ClientError::NoBus(NO_TRANSPORT.into()))
    }
}

impl CtlClient for Client {
    fn call(&self, _request: &Request) -> Result<Answer, ClientError> {
        Err(ClientError::NoBus(NO_TRANSPORT.into()))
    }

    fn state(&self) -> Result<(u32, String), ClientError> {
        Err(ClientError::NoBus(NO_TRANSPORT.into()))
    }

    fn running(&self) -> bool {
        false
    }

    fn watch(&self, _each: &mut dyn FnMut(Watched) -> bool) -> Result<(), ClientError> {
        Err(ClientError::NoBus(NO_TRANSPORT.into()))
    }
}
