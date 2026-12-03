//! Asleep until a headset comes: nothing of the full program runs while no headset
//! needs it, and the sockets wait with whoever holds them.
//!
//! - With systemd, `prostir.socket` holds them and starts `prostir.service` when
//!   something comes. The program then sorts first (`platform::watcher::sort`, the
//!   light phase): it
//!   answers discovery queries, and starts the rest (GStreamer, the tray, the local
//!   API) only for a connection that says something within a few seconds, a query
//!   from one of its own headsets, a press of the button of the notice of a new
//!   headset, or a start by hand (nothing waiting). Otherwise it stays light, still
//!   answering, until nothing came for [`SORT_LINGER`], then leaves: a stranger's
//!   queries wake nothing heavy, and a stream of them starts the service once a
//!   minute at most, far from systemd's limit on starts.
//! - Without systemd, the sockets' watcher (`platform::watcher::watch`, `prostir
//!   serve` itself) holds
//!   them: it sleeps in the kernel on the sockets, its signals and a notice, answers
//!   queries the same way, and starts the full program as a child process with the
//!   sockets passed in systemd's way. While the child runs, the watcher does not
//!   touch the sockets; when it ends, it goes back to sleep. A child that crashed (or
//!   could not be started) is started again only for something new, after a pause of
//!   2, 4, 8... up to 60 s.
//!
//! The full program leaves once nothing needs it (see `crate::door`): with code 0
//! back to sleep, with [`QUIT_ALL`] when the person asked Prostir to quit (the
//! watcher then quits too).
//!
//! This module holds the rules, the same for every operating system: why the full
//! program starts ([`Wake`]), what is answered meanwhile ([`Sorter`]), how it is
//! started ([`Start`]) and the pauses after crashes. How the watcher sleeps on the
//! sockets and runs its child is the platform's (`platform::watcher`).

use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use log::{info, warn};

use crate::door;
use crate::find::{self, Responder};
use crate::i18n::t;
use crate::platform::dialogs::{self, Notice};

/// The full program's exit code when the person asked Prostir to quit: the watcher
/// quits too, instead of waiting for the headset.
pub const QUIT_ALL: i32 = 10;

/// The longest pause before a full program that crashed is started again.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// A full program that ran this long before it crashed counts as having worked: the
/// pauses start from the shortest again.
pub const RAN_WELL: Duration = Duration::from_secs(60);
/// How long the watcher waits for the full program to quit before it ends it.
pub const QUIT_WAIT: Duration = Duration::from_secs(10);
/// How long the light phase stays after the last thing that came, answering.
pub const SORT_LINGER: Duration = Duration::from_secs(60);
/// How long a connection has to say something before the light phase lets it go.
pub const FIRST_WORDS: Duration = Duration::from_secs(3);

/// [`SORT_LINGER`] in this run, or in a build for the end-to-end tests what
/// `PROSTIR_TEST_QUIET_SECONDS` says.
pub fn sort_linger() -> Duration {
    #[cfg(feature = "fake-desktop")]
    if let Some(s) = std::env::var("PROSTIR_TEST_QUIET_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        return Duration::from_secs(s);
    }
    SORT_LINGER
}

/// Why the full program starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// A connection is waiting.
    Connection,
    /// One of the PC's own headsets asked for it: it connects in a moment.
    Headset,
    /// Started by hand (`prostir`, `systemctl start`): nothing was waiting.
    Started,
    /// `prostir` asked the watcher for the settings window (SIGUSR1).
    Window,
    /// The button of the notice of a new headset: the pairing window opens.
    Pair,
}

/// The notice of a new headset nearby, with its button (see `crate::door`).
pub fn new_headset_notice() -> Option<Notice> {
    dialogs::notice(
        t("pc-wake-new-headset-nearby"),
        t("pc-wake-pair-it"),
        &[t("pc-wake-pair")],
        t("pc-wake-to-pair-it-choose-pair-a"),
    )
}

/// What answers queries while the full program does not run: its port and name, the
/// files of the headsets it trusts and of its find secrets (read for each query that
/// reads as one: the full program pairs and forgets headsets), and the notice of a new
/// headset. It keeps nothing of who asked: a stream of queries from made-up addresses
/// costs it nothing but what [`Responder`] lets through. A query from one of the PC's
/// own headsets (by the current find secret, or an older one still owed to it) starts
/// the full program: this is how a sleeping PC wakes for its headset.
pub struct Sorter {
    responder: Responder,
    trust: PathBuf,
    /// The PC's find secret's file (the full program makes a new one when it forgets a
    /// headset), and the older ones still owed next to it.
    secret: PathBuf,
    /// Who may get an answer, as the files said lately: read again after
    /// [`OPEN_KEPT_FOR`], so a stream of queries does not read the files for each.
    open: Option<(Instant, find::Open)>,
    notice: Option<(Notice, Instant)>,
}

/// How long the watcher goes by what the files said (the full program, which changes
/// them, does not run meanwhile; when it ends, they are read again).
const OPEN_KEPT_FOR: Duration = Duration::from_secs(1);

impl Sorter {
    pub fn new(port: u16) -> Result<Self> {
        let dir = crate::pairing::config_dir();
        let secret = crate::pairing::find_secret_file(&dir);
        // Made here on the first start, as the full program would.
        crate::pairing::load_find_secret(&secret)?;
        Ok(Self {
            responder: Responder::new(port, crate::platform::hostname()),
            trust: dir.join("paired_headsets"),
            secret,
            open: None,
            notice: None,
        })
    }

    /// Who may get an answer now. An unreadable file closes the door rather than
    /// opening it: everyone answered would be the wrong way to fail.
    fn open(trust: &std::path::Path, secret: &std::path::Path) -> find::Open {
        let trusted = prostir_proto::secure::TrustStore::try_load(trust);
        let secrets = crate::pairing::load_find_secrets(secret);
        match (trusted, secrets) {
            (Ok(trusted), Ok(mut secrets)) => {
                secrets.owed.retain(|key, _| trusted.contains(key));
                find::Open {
                    paired: !trusted.is_empty(),
                    pairing: false,
                    secrets: secrets.valid(),
                }
            }
            (trusted, secrets) => {
                if let Err(e) = &trusted {
                    warn!("discovery: {e}");
                }
                if let Err(e) = &secrets {
                    warn!("discovery: {e:#}");
                }
                find::Open {
                    paired: true,
                    pairing: false,
                    secrets: find::Secrets::new(
                        secrets
                            .map_or_else(|_| prostir_proto::discovery::new_secret(), |s| s.current),
                    ),
                }
            }
        }
    }

    /// Answers the datagram waiting on `udp`: [`Wake::Headset`] when one of the PC's
    /// own headsets asked. A stranger it does not answer brings the notice, once a
    /// minute at most however many programs ask (see `door::notice_due`).
    pub fn query(&mut self, udp: &std::net::UdpSocket) -> Option<Wake> {
        let (trust, secret, kept) = (&self.trust, &self.secret, &mut self.open);
        let open = || {
            let now = Instant::now();
            match *kept {
                Some((at, open)) if now.saturating_duration_since(at) < OPEN_KEPT_FOR => open,
                _ => {
                    let open = Self::open(trust, secret);
                    *kept = Some((now, open));
                    open
                }
            }
        };
        let asker = match find::answer_one(udp, &mut self.responder, open) {
            Ok(Some(asker)) => asker,
            Ok(None) => return None,
            Err(e) => {
                warn!("discovery: {e}");
                return None;
            }
        };
        // Answered: a repeat of a query answered lately starts nothing.
        if asker.ours {
            if !asker.answered {
                return None;
            }
            info!("one of this PC's headsets asked for it at {}", asker.from);
            return Some(Wake::Headset);
        }
        let wants = door::wants_notice(&asker, false);
        if wants
            && self.notice.is_none()
            && door::notice_due(&crate::platform::notice_mark(), SystemTime::now())
        {
            info!(
                "a new headset at {} asked: telling the person at the PC",
                asker.from
            );
            self.notice = new_headset_notice().map(|n| (n, Instant::now() + door::NOTICE_TIME));
        }
        None
    }

    /// Reads the files of trusted headsets and find secrets again for the next query:
    /// the full program, which may have paired or forgotten headsets, ended.
    pub fn read_files_again(&mut self) {
        self.open = None;
    }

    /// The notice of a new headset, while one is up.
    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref().map(|(n, _)| n)
    }

    /// The notice has news (its descriptor is readable): [`Wake::Pair`] for its button.
    pub fn notice_said(&mut self) -> Option<Wake> {
        let (notice, _) = self.notice.as_mut()?;
        let said = notice.check()?;
        self.notice = None;
        (said == crate::platform::Said::Button(0)).then_some(Wake::Pair)
    }

    /// At `now`: the notice given up on at its time. When that is.
    pub fn notice_until(&mut self, now: Instant) -> Option<Instant> {
        let until = self.notice.as_ref()?.1;
        if now >= until {
            self.notice = None;
            return None;
        }
        Some(until)
    }
}

/// What the light phase decided: why the full program starts, and the connection that
/// woke it, if one did (accepted already; it goes to the full program first).
pub struct Sorted {
    pub why: Wake,
    pub first: Option<TcpStream>,
}

/// How to start the full program.
pub struct Start {
    pub exe: PathBuf,
    /// Its arguments (`serve` and this run's), without what says why it starts.
    pub args: Vec<String>,
}

impl Start {
    /// This program again, with this run's arguments: a wrapper's name for it (Nix,
    /// `PROSTIR_EXE`), else this very file, as found at the start (see
    /// [`prostir_window::launch::this_program`]).
    pub fn this_program() -> Result<Self> {
        let exe = prostir_window::launch::this_program()?;
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().map(String::as_str) != Some("serve") {
            args.insert(0, "serve".into());
        }
        // The watcher's own: it starts the program for the window once.
        args.retain(|a| a != "--open-settings");
        Ok(Self { exe, args })
    }

    pub fn args_for(&self, wake: Wake) -> Vec<String> {
        let mut args = self.args.clone();
        args.push("--woken".into());
        match wake {
            Wake::Pair => args.push("--pair".into()),
            Wake::Window => args.push("--open-settings".into()),
            Wake::Connection | Wake::Headset | Wake::Started => {}
        }
        args
    }
}

/// The pause before the next start after `fails` crashes in a row.
pub fn pause_after(fails: u32) -> Duration {
    let secs = 1u64 << fails.clamp(1, 6);
    Duration::from_secs(secs).min(LONGEST_PAUSE)
}

/// The notice's button while the full program runs: pairing opens through its local
/// API.
pub fn open_pairing_on_the_bus() {
    let opened = crate::platform::local_api::Client::connect(Duration::from_secs(5))
        .map_err(|e| format!("{e:?}"))
        .and_then(|client| {
            use crate::ctl::CtlClient;
            client
                .call(&prostir_api::Request::PairNewHeadset)
                .map_err(|e| format!("{e:?}"))
        });
    if let Err(e) = opened {
        warn!("cannot open pairing: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After crashes in a row the pauses double, up to a minute.
    #[test]
    fn pauses_after_crashes_grow_to_a_minute() {
        let secs: Vec<u64> = (1..=8).map(|n| pause_after(n).as_secs()).collect();
        assert_eq!(secs, [2, 4, 8, 16, 32, 60, 60, 60]);
    }

    /// The full program starts with this run's arguments and what says why.
    #[test]
    fn the_program_starts_with_why() {
        let start = Start {
            exe: "/usr/bin/prostir".into(),
            args: vec!["serve".into(), "--linger".into(), "5".into()],
        };
        assert_eq!(
            start.args_for(Wake::Pair),
            ["serve", "--linger", "5", "--woken", "--pair"]
        );
        assert_eq!(
            start.args_for(Wake::Window),
            ["serve", "--linger", "5", "--woken", "--open-settings"]
        );
        assert_eq!(
            start.args_for(Wake::Headset),
            ["serve", "--linger", "5", "--woken"]
        );
    }
}
