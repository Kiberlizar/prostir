//! The connections to PCs (step 7 note, 4.5): whom to reach, when and in which order,
//! how many at once ([`MAX_PCS`]), when to rest; the search before a PC is trusted, and
//! one link for each trusted PC with what belongs to it (its state, the menu's requests
//! to it). The network thread only does what this says ([`NetCmd`]) and tells what
//! happened; the files of the trusted PCs are its own, the list of them comes here as
//! [`Session::paired_list`].
//!
//! Before trust everything is in [`Search`], one for the headset: the PCs that answered
//! its queries, a PC that refuses the connection, the hint shown while nothing answers,
//! and one attempt at a time ([`Attempt`]: dialing an address, an unknown PC offered to
//! the user, pairing). After trust everything is in a [`Link`] by the PC's [`PcId`]:
//! connecting, connected (its [`Pc`]), or lost. Only links count towards [`MAX_PCS`].
//!
//! The search asks (step 7 note, 8.1): a query ([`NetCmd::Ask`], as a broadcast and
//! straight to the addresses the network thread keeps) once a second for the first
//! [`ASK_FAST_FOR`] of a search, then every [`ASK_EVERY`]; a trusted PC's answer leads to
//! its connection at once. A round goes USB, the PC picked in the menu, the query, a
//! trusted PC that answered, the typed address (`host.txt`), a trusted PC's last address
//! by TCP (at most every [`LAST_EVERY`] for each: an open port wakes a sleeping PC, and
//! this is how the first connection after an update, or with a find secret gone stale,
//! still works), and the one PC that answered everyone. Nothing is asked while the
//! headset is off the head or as many PCs as allowed are in a session, so a PC in use
//! and the other PCs around are left alone.
//!
//! Plain data with the time passed in: it builds and is tested on any system.

#![forbid(unsafe_code)]

mod news;
mod search;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use prostir_proto::request::Outcome;
use prostir_proto::state::{HeadsetState, PcState, ReqId};
use prostir_proto::{HeadsetGoodbye, PcGoodbye};

use crate::ids::PcId;
use crate::lang::Texts;
use crate::pending::{Answered, Asks};
use crate::ui::{Asked, OfferWhy, PairingView};

use search::Round;
pub use search::{FoundHost, Search};

/// How many PCs the headset is in a session with at once: one for now (step 11 of 0.2.0
/// raises it). Everything here already works for more (the tests run two): what only
/// one may have (the sound and the microphone) goes to one link at a time.
pub const MAX_PCS: usize = 1;

/// After the PC said what is wrong (no encoder, say) and hung up, or speaks another
/// version: how long before trying again (retrying every 0.3 s would only rebuild its
/// monitors, or change nothing until one side is updated).
pub const REFUSED_PAUSE: Duration = Duration::from_secs(10);
/// A PC's error this soon before its connection ended counts as its refusal.
const REFUSED_WITHIN: Duration = Duration::from_secs(3);
/// How long a "Pair" answer holds for reconnecting and typing the code.
pub const APPROVAL: Duration = Duration::from_secs(600);
/// Queries go once a second for this long into a search, then every [`ASK_EVERY`].
pub const ASK_FAST_FOR: Duration = Duration::from_secs(30);
pub const ASK_FAST: Duration = Duration::from_secs(1);
pub const ASK_EVERY: Duration = Duration::from_secs(3);
/// A PC that answered is listed this long after its last answer.
pub const HEARD_WITHIN: Duration = Duration::from_secs(6);
/// A trusted PC's last address is dialed at most this often while it does not answer.
pub const LAST_EVERY: Duration = Duration::from_secs(10);
/// With no trusted PC (or the user picking one), no answer for this long brings the
/// hint of what to do on the PC.
pub const NEW_HINT_AFTER: Duration = Duration::from_secs(5);
/// A trusted PC silent for this long (no answer, no connection) brings the hint that
/// it does not answer.
pub const SILENT_HINT_AFTER: Duration = Duration::from_secs(30);
/// The most PCs listed from answers (the rest of a flood of forged ones is dropped).
pub const FOUND_MAX: usize = 8;
/// A PC that answers but is not reached this many times in a row is most likely
/// behind a firewall (once may be a connection slower than a dial waits).
pub const UNREACHABLE_AFTER: u8 = 2;

/// A PC this headset trusts, as the network thread's file of them says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedPc {
    pub pc: PcId,
    /// As it was called when the headset paired with it.
    pub name: String,
}

/// What the search screen says while nothing answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    /// No trusted PC (or the user picks another), and no PC answered: how to make the
    /// PC answer (open pairing there), type its address or use a cable.
    NewPc,
    /// Trusted PCs, but none answered nor took the connection for a while: check that
    /// Prostir runs on the PC and that it is on the same network.
    Silent,
}

/// Where a query goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskTo {
    /// As a broadcast, and straight to the addresses the network thread keeps (each
    /// trusted PC's last one, `host.txt`) and to `also` (the PC picked in the menu, by
    /// its TCP address: asked at its IP on the discovery port).
    Around { also: Option<SocketAddr> },
    /// To this UDP address alone (the selftest's fake PC).
    Exactly(SocketAddr),
}

/// One step of the search, by its number: what the network thread reports about it
/// says which one it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StepId(pub u32);

/// Where a dial goes. The network thread reads the files of the last two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dest {
    /// The PC over USB (`adb reverse` makes `127.0.0.1` reach it).
    Usb,
    Addr(SocketAddr),
    /// The address the user wrote in `host.txt`.
    HostFile,
    /// The last address this trusted PC had a session at.
    LastOf(PcId),
}

/// Which PCs a dial takes once the handshake shows whose it is; any other is let go
/// before a word ([`crate::connecting::Ended::let_go`]). A USB dial cannot say before
/// it whose PC is at the cable's end, so this is how it reaches only the PCs wanted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Takes {
    #[default]
    Any,
    Only(Vec<PcId>),
    AllBut(Vec<PcId>),
}

impl Takes {
    pub fn takes(&self, pc: PcId) -> bool {
        match self {
            Self::Any => true,
            Self::Only(list) => list.contains(&pc),
            Self::AllBut(list) => !list.contains(&pc),
        }
    }
}

/// What the network thread is to do. It decides nothing itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetCmd {
    /// Reach a PC at `to`. A PC it trusts opens a session; one it does not pairs if its
    /// key is `pair` (the user agreed to it), with the PC showing the code when
    /// `pc_shows_code`, and is offered to the user otherwise. Nothing there:
    /// [`Session::missed`]; a PC it `takes` not: let go, and [`Session::ended`].
    Dial {
        step: StepId,
        to: Dest,
        pair: Option<[u8; 32]>,
        pc_shows_code: bool,
        takes: Takes,
    },
    /// Ask which PCs are there (see [`AskTo`]): each answer is [`Session::heard`], and
    /// the end of the wait for them [`Session::missed`]. `pairing`: the headset looks
    /// for a PC to pair with, so the query carries its name.
    Ask {
        step: StepId,
        to: AskTo,
        pairing: bool,
    },
    /// The attempt before trust (dialing, pairing) is given up: its connection closes.
    Hangup,
    /// Leave this PC, telling it why.
    Leave(PcId, HeadsetGoodbye),
    /// The code the user typed while pairing.
    SubmitCode(String),
    /// Forget this PC: leave it (telling it so), drop it from the trusted ones and its
    /// files, then tell the new list.
    Forget(PcId),
    /// What the next `Open` says about the headset.
    SetHeadset(HeadsetState),
    /// The PC's sound plays and the microphone records for this PC's session only
    /// (none: for no session).
    MediaTo(Option<PcId>),
    /// The app is closing: every session ends, and the thread.
    Quit,
}

/// The search's attempt with a PC before it is trusted (at most one at a time).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    /// Connecting to an address: whose it is shows once the PC answers.
    Dialing { step: StepId, addr: SocketAddr },
    /// A PC this headset does not trust: the user is asked whether to pair. Nothing
    /// connects on its own meanwhile.
    PairOffer {
        key: [u8; 32],
        addr: SocketAddr,
        label: String,
        why: OfferWhy,
    },
    /// Pairing with it, as the user agreed.
    Pairing {
        step: StepId,
        key: [u8; 32],
        addr: SocketAddr,
        view: PairingView,
    },
}

/// A trusted PC's connection.
#[derive(Debug)]
pub enum Link {
    /// It answered and is trusted: the session is opening.
    Connecting {
        addr: SocketAddr,
    },
    Connected(Box<Pc>),
    /// The session ended (the search goes on).
    Lost {
        since: Instant,
    },
}

/// A PC in a session, and what belongs to it alone (step 7 note, 4.5).
#[derive(Debug)]
pub struct Pc {
    pub addr: SocketAddr,
    /// What the user reads for it: its name as it announced itself, "PC over USB", or
    /// its address.
    pub label: String,
    /// Its state as it last said it in this session.
    pub state: PcState,
    /// The menu's requests to it in this session, and its commands waiting for one.
    pub asks: Asks,
    /// The user was told that this PC does not let the headset use its mouse (said
    /// once, until it does).
    pub input_off_said: bool,
}

/// How a connection ended, as the network thread saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disconnect {
    /// The PC ended the session and said why.
    Goodbye(PcGoodbye),
    /// Nothing came from the PC for a while: Wi-Fi gone, or the PC asleep.
    Silence,
    /// The connection closed (or never opened a session), without a word.
    Closed,
}

/// The search's pick before a PC was forgotten (see `Session::forget`).
#[derive(Debug, Clone)]
struct Forgetting {
    pc: PcId,
    choice: Option<SocketAddr>,
    picking: bool,
    preferred: BTreeSet<PcId>,
}

/// What follows the end of a link for the menu.
#[derive(Debug, Default)]
pub struct LinkEnded {
    /// The requests that waited for an answer, and their controls.
    pub waited: Vec<(ReqId, Asked)>,
    /// It was the last link: nothing is connected now.
    pub offline: bool,
}

/// The headset's connections (see the module).
#[derive(Debug)]
pub struct Session {
    max_pcs: usize,
    /// The selftest's fake PC: the only address ever dialed.
    only: Option<SocketAddr>,
    search: Search,
    links: BTreeMap<PcId, Link>,
    paired: Vec<PairedPc>,
    /// The headset is on the head: only then does the search connect.
    worn: bool,
    quit: bool,
    /// The session the sound and the microphone go with, as last told.
    media_to: Option<PcId>,
    /// Since when nothing is connected (the menu then opens on its own).
    offline_since: Option<Instant>,
    /// For the network thread, in order, until the app hands them over.
    cmds: Vec<NetCmd>,
    /// The state of no PC, for when none is connected.
    empty: PcState,
    /// A PC in use being forgotten, and the user's pick before: back as it was if
    /// forgetting fails.
    forgetting: Option<Forgetting>,
}

impl Session {
    /// At the start (`now`), not connected; `max_pcs`: [`MAX_PCS`] but in tests;
    /// `only`: the selftest's fake PC, the only address dialed then.
    pub fn new(max_pcs: usize, only: Option<SocketAddr>, now: Instant) -> Self {
        Self {
            max_pcs: max_pcs.max(1),
            only,
            search: Search::default(),
            links: BTreeMap::new(),
            paired: Vec::new(),
            worn: true,
            quit: false,
            media_to: None,
            offline_since: Some(now),
            cmds: Vec::new(),
            empty: PcState::default(),
            forgetting: None,
        }
    }

    // ---- What the app reads ----

    /// The commands for the network thread since the last call, in order.
    pub fn take_cmds(&mut self) -> std::vec::Drain<'_, NetCmd> {
        self.cmds.drain(..)
    }

    pub fn search(&self) -> &Search {
        &self.search
    }

    /// Every link, by PC.
    pub fn links(&self) -> &BTreeMap<PcId, Link> {
        &self.links
    }

    /// The trusted PCs, as the network thread last said.
    pub fn paired(&self) -> &[PairedPc] {
        &self.paired
    }

    /// The PC in a session the menu acts on: the first connected one (with
    /// [`MAX_PCS`] one, the only one).
    pub fn main(&self) -> Option<PcId> {
        self.links
            .iter()
            .find(|(_, l)| matches!(l, Link::Connected(_)))
            .map(|(pc, _)| *pc)
    }

    /// PC `pc`, while in a session.
    pub fn pc(&self, pc: PcId) -> Option<&Pc> {
        match self.links.get(&pc)? {
            Link::Connected(p) => Some(p),
            _ => None,
        }
    }

    pub fn pc_mut(&mut self, pc: PcId) -> Option<&mut Pc> {
        match self.links.get_mut(&pc)? {
            Link::Connected(p) => Some(p),
            _ => None,
        }
    }

    /// The main PC's state (see [`Session::main`]), or that of no PC.
    pub fn state(&self) -> &PcState {
        self.main()
            .and_then(|pc| self.pc(pc))
            .map_or(&self.empty, |p| &p.state)
    }

    /// In a session with PC `pc`.
    pub fn connected(&self, pc: PcId) -> bool {
        self.pc(pc).is_some()
    }

    /// What the menu shows as the PC in use: its label, `None` while searching.
    pub fn host(&self) -> Option<&str> {
        self.main()
            .and_then(|pc| self.pc(pc))
            .map(|p| p.label.as_str())
    }

    /// Nothing has been connected for `after` (since the start or the last session):
    /// once, so the menu opens on its own one time.
    pub fn offline_for(&mut self, now: Instant, after: Duration) -> bool {
        let long = self
            .offline_since
            .is_some_and(|t| now.saturating_duration_since(t) > after);
        if long {
            self.offline_since = None;
        }
        long
    }

    /// The session the sound and the microphone go with (see [`NetCmd::MediaTo`]).
    pub fn media_to(&self) -> Option<PcId> {
        self.media_to
    }

    // ---- The menu's requests ----

    /// Control `what` asks PC `pc` for something at `now`: the number its request goes
    /// with. Without a session with it nothing is sent, and `None` comes back (the menu
    /// says why, see `note`).
    pub fn ask(&mut self, pc: Option<PcId>, what: Asked, now: Instant) -> Option<ReqId> {
        let p = pc.and_then(|pc| self.pc_mut(pc))?;
        Some(p.asks.ask(what, now))
    }

    /// PC `pc` answered request `req`.
    pub fn answered(&mut self, pc: PcId, req: ReqId, outcome: &Outcome, now: Instant) -> Answered {
        match self.pc_mut(pc) {
            Some(p) => p.asks.answered(req, outcome, now),
            None => Answered {
                what: None,
                took: None,
                command: None,
            },
        }
    }

    /// Requests without an answer in time fail as timed out: each one's PC, number and
    /// control.
    pub fn expire(&mut self, now: Instant) -> Vec<(PcId, ReqId, Asked)> {
        let mut late = Vec::new();
        for (pc, link) in &mut self.links {
            if let Link::Connected(p) = link {
                late.extend(
                    p.asks
                        .expire(now)
                        .into_iter()
                        .map(|(req, what)| (*pc, req, what)),
                );
            }
        }
        late
    }

    /// Whether control `what` waits for an answer from any PC.
    pub fn waits(&self, what: Asked) -> bool {
        self.links.values().any(|l| match l {
            Link::Connected(p) => p.asks.waits(what),
            _ => false,
        })
    }

    // ---- The user ----

    /// Put on or taken off: the search connects only while the headset is worn.
    pub fn set_worn(&mut self, worn: bool) {
        self.worn = worn;
    }

    /// What the next `Open` says about the headset.
    pub fn set_headset(&mut self, state: HeadsetState) {
        self.cmds.push(NetCmd::SetHeadset(state));
    }

    /// The user picked the PC at `addr` (in the list, or typed): it is tried first
    /// until a session opens there, and a session with another PC ends.
    pub fn connect_to(&mut self, addr: SocketAddr, now: Instant) {
        self.pick(addr, None, now);
    }

    /// The user picked the PC at `addr`, PC `pc` when the list knew it: a session with
    /// any other PC ends.
    fn pick(&mut self, addr: SocketAddr, pc: Option<PcId>, now: Instant) {
        self.search.choice = Some(addr);
        self.search.choice_pc = pc;
        self.search.preferred.clear();
        self.search.picking = false;
        self.search.left_usb.clear();
        self.search.usb_held = false;
        self.search.declined = None;
        self.search.usb_rest = None;
        let others: Vec<PcId> = self
            .links
            .iter()
            .filter(|(p, l)| Some(**p) != pc && link_addr(l).is_some_and(|a| a != addr))
            .map(|(pc, _)| *pc)
            .collect();
        for pc in others {
            self.cmds.push(NetCmd::Leave(pc, HeadsetGoodbye::OtherPc));
        }
        if self.attempt_addr().is_some_and(|a| a != addr) {
            self.cmds.push(NetCmd::Hangup);
            self.stop_waiting_to_pair();
        }
        self.round_now(now);
    }

    /// The user picked the `i`-th PC of the list: at the address it answered from
    /// (see [`Session::connect_to`]), and over USB first while the cable reaches it;
    /// a dial of the pick takes that PC alone. A cable mark gone stale costs one USB
    /// dial: nothing there, and the pick is dialed over the network.
    pub fn pick_found(&mut self, i: usize, now: Instant) {
        let Some(h) = self.search.found.get(i) else {
            return;
        };
        let (addr, pc) = (h.addr, h.pc);
        self.pick(addr, pc, now);
    }

    /// "Change PC": the PC in use is left, and nothing connects on its own over the
    /// network until the user picks one. The search starts anew (its hint for a new PC
    /// too), with USB first as at the start, though not back to a PC just left there.
    /// A PC of another version is left too: the page of what to update gives way to
    /// the PCs found, until a PC of another version answers again. Such a PC at the
    /// cable is not dialed until the user picks (see `Search::usb_held`).
    pub fn change_pc(&mut self) {
        self.search.usb_held = self.search.update.take().is_some() && self.search.update_at_cable;
        self.search.left_usb = self
            .links
            .iter()
            .filter(|(_, l)| link_addr(l).is_some_and(is_usb))
            .map(|(pc, _)| *pc)
            .collect();
        self.search.choice = None;
        self.search.choice_pc = None;
        self.search.preferred.clear();
        self.search.usb_rest = None;
        self.search.picking = true;
        self.search.declined = None;
        self.search.since = None;
        self.leave_all(HeadsetGoodbye::OtherPc);
        if self.attempt_addr().is_some() {
            self.cmds.push(NetCmd::Hangup);
        }
        self.stop_waiting_to_pair();
    }

    /// The user forgot PC `pc`: the network thread leaves it, telling it so, and drops
    /// it; the headset does not come back to it on its own.
    pub fn forget(&mut self, pc: PcId) {
        let in_use = self.links.get(&pc).is_some_and(|l| link_addr(l).is_some());
        let preferred = self.search.preferred.contains(&pc);
        if in_use || preferred {
            let s = &self.search;
            self.forgetting = Some(Forgetting {
                pc,
                choice: s.choice,
                picking: s.picking,
                preferred: s.preferred.clone(),
            });
        }
        if in_use {
            self.search.choice = None;
            self.search.picking = true;
            // Not back over the cable either, as a PC to pair with.
            self.search.left_usb.push(pc);
        }
        self.search.preferred.remove(&pc);
        self.cmds.push(NetCmd::Forget(pc));
    }

    /// Forgetting PC `pc` failed (the network thread kept it): the search goes on as
    /// before it was asked.
    pub fn forget_failed(&mut self, pc: PcId) {
        if let Some(f) = self.forgetting.take_if(|f| f.pc == pc) {
            self.search.choice = f.choice;
            self.search.picking = f.picking;
            self.search.preferred = f.preferred;
            self.search.left_usb.retain(|p| *p != pc);
        }
    }

    /// The user's answer to "Pair with this PC?".
    pub fn answer_offer(&mut self, pair: bool, now: Instant) {
        let Some(Attempt::PairOffer { key, addr, .. }) = self.search.attempt.take() else {
            return;
        };
        if pair {
            self.search.approved = Some((key, now + APPROVAL));
            self.search.choice = Some(addr);
            self.search.picking = false;
            self.search.declined = None;
        } else {
            // Not this PC: it is not dialed on its own any more. With trusted PCs the
            // search goes on for them; without, it waits for the user to pick one.
            self.search.approved = None;
            self.search.choice = None;
            self.search.picking = self.paired.is_empty();
            self.search.declined = Some((addr, PcId::of(&key)));
        }
        self.round_now(now);
    }

    /// Pairing: the user typed `code` for the code the PC shows.
    pub fn submit_code(&mut self, code: String) {
        self.cmds.push(NetCmd::SubmitCode(code));
    }

    /// Pairing: which side shows the code is swapped, and pairing starts over; asked
    /// again after the PC refused, it is the user's "Pair" too.
    pub fn switch_pairing_side(&mut self, now: Instant) {
        self.search.pc_shows_code = !self.search.pc_shows_code;
        if matches!(
            self.search.attempt,
            Some(Attempt::PairOffer {
                why: OfferWhy::PcRefused { .. },
                ..
            })
        ) {
            return self.answer_offer(true, now);
        }
        if matches!(self.search.attempt, Some(Attempt::Pairing { .. })) {
            self.search.attempt = None;
        }
        self.cmds.push(NetCmd::Hangup);
    }

    /// Pairing: the code being typed, for the menu's keys.
    pub fn pairing_mut(&mut self) -> Option<&mut PairingView> {
        match &mut self.search.attempt {
            Some(Attempt::Pairing { view, .. }) => Some(view),
            _ => None,
        }
    }

    /// The app is closing: every session ends, and the network thread.
    pub fn quit(&mut self) {
        self.quit = true;
        self.cmds.push(NetCmd::Quit);
    }

    // ---- The time ----

    /// Once a pass of the main loop, with or without frames: answers too old are no
    /// longer listed, the hint follows the time (it lives in [`Search::hint`]), and the
    /// next round of the search starts when it is due. Whether what the menu shows of
    /// the search changed (the list of answers or the hint): time alone changes them.
    pub fn tick(&mut self, now: Instant) -> bool {
        let listed = self.search.found.len();
        self.search
            .found
            .retain(|h| now.saturating_duration_since(h.heard) < HEARD_WITHIN);
        let hint = self.search.hint;
        let searching = self.worn
            && !self.quit
            && !self.links.values().any(|l| !matches!(l, Link::Lost { .. }));
        if searching {
            self.search.since.get_or_insert(now);
        } else {
            self.search.since = None;
        }
        self.search.hint = self.hint(now);
        // Waiting to pair while another headset does: only while the user's agreement
        // holds, which the next dial pairs with.
        if let Some(Attempt::Pairing { key, view, .. }) = &self.search.attempt
            && view.busy
            && !self
                .search
                .approved
                .is_some_and(|(k, until)| k == *key && now < until)
        {
            self.search.attempt = None;
        }
        if let Round::Resting(at) = self.search.round
            && now >= at
        {
            self.search.round = Round::Idle;
        }
        if matches!(self.search.round, Round::Idle) && self.may_search() {
            self.step_after(None, now);
        }
        self.search.found.len() != listed || self.search.hint != hint
    }

    // ---- Inside ----

    /// Whether a round of the search may start: worn, nothing asked of the user,
    /// fewer links than allowed, not closing.
    fn may_search(&self) -> bool {
        let active = self
            .links
            .values()
            .filter(|l| !matches!(l, Link::Lost { .. }))
            .count();
        self.worn
            && !self.quit
            && active < self.max_pcs
            && !matches!(self.search.attempt, Some(Attempt::PairOffer { .. }))
    }

    /// The user turned elsewhere while pairing waited for another headset: no
    /// connection to hang up, and nothing dials the PC to pair again.
    fn stop_waiting_to_pair(&mut self) {
        if matches!(&self.search.attempt, Some(Attempt::Pairing { view, .. }) if view.busy) {
            self.search.attempt = None;
            self.search.approved = None;
        }
    }

    /// The next round goes at once (the user picked something).
    fn round_now(&mut self, now: Instant) {
        if let Round::Resting(_) = self.search.round {
            self.search.round = Round::Resting(now);
        }
    }

    /// The address of the attempt before trust, while one is on its way.
    fn attempt_addr(&self) -> Option<SocketAddr> {
        match &self.search.attempt {
            Some(Attempt::Dialing { addr, .. } | Attempt::Pairing { addr, .. }) => Some(*addr),
            _ => None,
        }
    }

    /// Every link's session ends, telling its PC `why`.
    fn leave_all(&mut self, why: HeadsetGoodbye) {
        for (pc, link) in &self.links {
            if !matches!(link, Link::Lost { .. }) {
                self.cmds.push(NetCmd::Leave(*pc, why));
            }
        }
    }

    /// The sound and the microphone go with the main PC's session: the network thread
    /// hears when that changes.
    fn media_due(&mut self) {
        let to = self.main();
        if to != self.media_to {
            self.media_to = to;
            self.cmds.push(NetCmd::MediaTo(to));
        }
    }

    /// What the user reads for the PC at `addr`: its name as its answer said it, "PC
    /// over USB", or its address.
    fn label(&self, addr: SocketAddr, texts: &Texts) -> String {
        if let Some(h) = self.search.found.iter().find(|h| h.addr == addr) {
            return h.name.clone();
        }
        if addr.ip().is_loopback() {
            texts.t("headset-pc-usb").to_owned()
        } else {
            addr.ip().to_string()
        }
    }
}

/// The PC over USB: `adb reverse` makes `127.0.0.1:47830` reach it.
fn usb_addr() -> SocketAddr {
    SocketAddr::new(
        std::net::Ipv4Addr::LOCALHOST.into(),
        prostir_proto::TCP_PORT,
    )
}

/// Whether `addr` is the PC over USB.
fn is_usb(addr: SocketAddr) -> bool {
    addr == usb_addr()
}

/// A listed PC's address as the user reads it, with the cable's mark when it is also
/// reachable over USB.
fn shown_ip(addr: SocketAddr, usb: bool, cable: &str) -> String {
    if usb {
        format!("{} · {cable}", addr.ip())
    } else {
        addr.ip().to_string()
    }
}

/// The address of a link still on its way or in its session.
fn link_addr(link: &Link) -> Option<SocketAddr> {
    match link {
        Link::Connecting { addr } => Some(*addr),
        Link::Connected(p) => Some(p.addr),
        Link::Lost { .. } => None,
    }
}

/// The PC's name with its address, so a look-alike name from the network stands out.
fn offer_label(host: &str, addr: SocketAddr) -> String {
    let ip = addr.ip().to_string();
    if host == ip || addr.ip().is_loopback() {
        host.to_owned()
    } else {
        format!("{host} {ip}")
    }
}

/// The menu's text for how a connection ended; none where there is nothing to say
/// (the headset was off the head, or the PC already said why).
pub fn disconnect_text(why: Disconnect) -> Option<&'static str> {
    Some(match why {
        Disconnect::Goodbye(PcGoodbye::Quit) => "headset-bye-pc-quit",
        Disconnect::Goodbye(PcGoodbye::Forgotten) => "headset-bye-forgotten",
        Disconnect::Goodbye(PcGoodbye::StoppedOnPc) => "headset-bye-stopped-on-pc",
        Disconnect::Goodbye(PcGoodbye::Other) => "headset-bye-pc-ended",
        Disconnect::Silence => "headset-bye-silence",
        Disconnect::Goodbye(PcGoodbye::TakenOff | PcGoodbye::Replaced | PcGoodbye::Failed)
        | Disconnect::Closed => return None,
    })
}
