//! The search before a PC is trusted: the PCs that answered a query ([`FoundHost`]),
//! everything one search keeps ([`Search`]), and the round that tries the ways to reach
//! a PC in their order and hands each step to the network thread. The order, how often
//! the search asks and when it rests are in the module comment of [`super`]; this file
//! has the code that follows them, so that a change to how PCs are found does not touch
//! `mod.rs`.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use super::{
    ASK_EVERY, ASK_FAST, ASK_FAST_FOR, AskTo, Attempt, Dest, Hint, LAST_EVERY, Link,
    NEW_HINT_AFTER, NetCmd, SILENT_HINT_AFTER, Session, StepId, Takes, is_usb, shown_ip, usb_addr,
};
#[cfg(doc)]
use super::{HEARD_WITHIN, UNREACHABLE_AFTER};
use crate::connecting::RETRY_PAUSE;
use crate::ids::PcId;

/// A PC that answered a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundHost {
    pub name: String,
    /// Where it takes the connection: the address the answer came from, and the TCP
    /// port the answer gave.
    pub addr: SocketAddr,
    /// The trusted PC whose tag the answer carried; none for a PC that answers
    /// everyone (unpaired, or with its pairing window open).
    pub pc: Option<PcId>,
    /// Its pairing window is open.
    pub pairing: bool,
    /// When the answer came.
    pub heard: Instant,
    /// It came from the address the trusted PC had its last session at (a copy of its
    /// answer sent from elsewhere does not).
    pub at_last: bool,
    /// What the menu's list shows for it (its name, and whether its pairing window is
    /// open), and its address as the user reads it: made once, when it answers
    /// ([`Session::heard`]), not for each frame; with the cable's mark when the PC is
    /// also reachable over USB (made again only when that changes).
    pub label: String,
    pub ip: String,
    /// The USB dial showed this PC at the cable's end: picking it in the list tries
    /// USB first.
    pub usb: bool,
}

/// Everything before trust (see the module).
#[derive(Debug, Default)]
pub struct Search {
    /// PCs that answered lately (within [`HEARD_WITHIN`]), the latest last.
    pub found: Vec<FoundHost>,
    /// A PC that answers but does not accept the connection (a firewall): after
    /// [`UNREACHABLE_AFTER`] dials in a row, until a connection opens.
    pub unreachable: Option<String>,
    /// The address of a PC that answered and was not reached, and how many times in a
    /// row.
    pub(super) missed_at: Option<(SocketAddr, u8)>,
    /// What the search screen says while nothing answers.
    pub hint: Option<Hint>,
    pub attempt: Option<Attempt>,
    /// The PC speaks another protocol: (the PC is newer, its app version). Kept until
    /// a session opens.
    pub update: Option<(bool, String)>,
    /// The PC of another version (see `update`) answered over the cable.
    pub(super) update_at_cable: bool,
    /// Picked in the menu (or typed in): tried before anything else, until a session
    /// opens there.
    pub(super) choice: Option<SocketAddr>,
    /// The PC the pick is for, when the list knew it: a dial of the pick takes no
    /// other (the cable may lead elsewhere by now).
    pub(super) choice_pc: Option<PcId>,
    /// The PCs whose sessions opened from the user's picks: the round goes its own way
    /// again, but for these alone (their answers, their last addresses, and USB when
    /// the handshake shows one of them there), so each is found when it moves or the
    /// cable goes, and another PC is never connected to instead. Which way a PC is
    /// reached is not kept: USB comes first in every round (it is the steadier link),
    /// and a session running over Wi-Fi is never left for it. Until the user picks
    /// again or forgets one. Empty: any trusted PC.
    pub(super) preferred: BTreeSet<PcId>,
    /// "Change PC": nothing reconnects on its own over the network until the user picks
    /// one; a cable is a choice of its own, so USB is still tried.
    pub(super) picking: bool,
    /// The PCs "Change PC" left whose sessions were over USB: the USB dial while
    /// picking does not take them back.
    pub(super) left_usb: Vec<PcId>,
    /// "Change PC" left a PC of another version at the cable: USB is not dialed while
    /// the user picks, or that PC would answer again and bring its page back. Which PC
    /// it is may be unknown (an older handshake never shows its key), so the USB dial
    /// cannot pass it by as it does the PCs of `left_usb`.
    pub(super) usb_held: bool,
    /// The trusted PC at the cable's end, as the last USB dial showed (none: no cable,
    /// or not known).
    pub(super) usb_pc: Option<PcId>,
    /// A USB dial let its PC go (not one wanted): USB is not dialed again before this,
    /// so that PC is not knocked on every second. The user's next pick ends it.
    pub(super) usb_rest: Option<Instant>,
    /// The cable's mark in the list, in the language of the last answer.
    pub(super) cable: String,
    /// The PC the user said "Not now" to (its address, and its number once known):
    /// not dialed on its own until the user picks something, while other trusted PCs
    /// still are.
    pub(super) declined: Option<(SocketAddr, PcId)>,
    /// The user agreed to pair with this PC (until when, or until its session opens).
    pub(super) approved: Option<([u8; 32], Instant)>,
    /// Pairing the other way round: the PC shows the code, the headset asks for it.
    pub(super) pc_shows_code: bool,
    pub(super) round: Round,
    last_step: u32,
    /// Since when this search goes (worn, nothing connected): for how often it asks,
    /// and for the hints.
    pub(super) since: Option<Instant>,
    /// When the last query went.
    asked: Option<Instant>,
    /// When each trusted PC's last address was dialed last.
    pub(super) last_dialed: Vec<(PcId, Instant)>,
}

/// Where the search's round stands.
#[derive(Debug, Clone, Copy, Default)]
pub(super) enum Round {
    /// The next round starts once it is due (`None`: at once).
    #[default]
    Idle,
    Resting(Instant),
    /// Step `step` is with the network thread; `at` is which of the round's steps.
    Waiting {
        step: StepId,
        at: Plan,
    },
    /// A connection the round made is open before trust: the round goes on once it
    /// ends.
    Open {
        step: StepId,
        at: Plan,
    },
}

/// The steps of a round, in their order (see the module).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Plan {
    Usb,
    Choice,
    Ask,
    Answer,
    HostFile,
    LastHost,
    Sole,
}

impl Session {
    /// The next step of the round after `after` (`None`: a new round), handed to the
    /// network thread; the round rests until the next query is due when there is none.
    pub(super) fn step_after(&mut self, after: Option<Plan>, now: Instant) {
        if !self.may_search() {
            self.search.round = Round::Resting(now + RETRY_PAUSE);
            return;
        }
        if let Some(only) = self.only {
            // The fake PC alone: asked, and dialed whether it answered or not (it
            // answers once it gave its find secret in a session). A real PC over USB
            // (`127.0.0.1:47830`, `adb reverse`) is never asked: USB carries TCP only.
            let usb = only.ip().is_loopback() && only.port() == prostir_proto::TCP_PORT;
            match after {
                None if !usb && self.ask_due(now) => {
                    return self.query(Plan::Ask, AskTo::Exactly(only), now);
                }
                None | Some(Plan::Ask) => return self.dial(Plan::Choice, Dest::Addr(only), now),
                Some(_) => {}
            }
            return self.rest(now);
        }
        let s = &self.search;
        let (choice, picking) = (s.choice, s.picking);
        // The user is choosing, or chose: only their choice, and the list of answers.
        let own_way = !picking && choice.is_none();
        // USB once its rest is over (a pick ends the rest): on its own, for a pick of
        // USB, and for a pick on the network while the cable leads to its PC, so a
        // mark gone stale costs one dial and the pick follows.
        let usb_due = s.usb_rest.is_none_or(|t| now >= t)
            && !(picking && s.usb_held)
            && match choice {
                None => true,
                Some(c) if c.ip().is_loopback() => true,
                Some(_) => s.choice_pc.is_some() && s.choice_pc == s.usb_pc,
            };
        // This round's USB step dialed already: a pick of USB is not dialed twice.
        let usb_dialed = after == Some(Plan::Usb);
        let mut at = after;
        loop {
            let next = match at {
                None => Plan::Usb,
                Some(Plan::Usb) => Plan::Choice,
                Some(Plan::Choice) => Plan::Ask,
                Some(Plan::Ask) => Plan::Answer,
                Some(Plan::Answer) => Plan::HostFile,
                Some(Plan::HostFile) => Plan::LastHost,
                Some(Plan::LastHost) => Plan::Sole,
                Some(Plan::Sole) => break,
            };
            at = Some(next);
            match next {
                // USB: it takes only the PCs wanted (see `usb_takes`).
                Plan::Usb if usb_due && !self.declined_addr(usb_addr()) => {
                    let takes = self.usb_takes();
                    return self.dial_taking(next, Dest::Usb, takes, now);
                }
                Plan::Choice => {
                    if let Some(addr) = choice.filter(|c| !(usb_dialed && is_usb(*c))) {
                        let takes = self
                            .search
                            .choice_pc
                            .map_or(Takes::Any, |pc| Takes::Only(vec![pc]));
                        return self.dial_taking(next, Dest::Addr(addr), takes, now);
                    }
                }
                Plan::Ask if self.ask_due(now) => {
                    let also = choice.filter(|c| !c.ip().is_loopback());
                    return self.query(next, AskTo::Around { also }, now);
                }
                Plan::Answer if own_way => {
                    if let Some(addr) = self.trusted_answer() {
                        return self.dial(next, Dest::Addr(addr), now);
                    }
                }
                // Its address is not known here: not while a PC is declined (it may be
                // that one).
                // Not for a PC preferred either (it may be another one).
                Plan::HostFile
                    if own_way
                        && self.search.declined.is_none()
                        && self.search.preferred.is_empty() =>
                {
                    return self.dial(next, Dest::HostFile, now);
                }
                Plan::LastHost if own_way => {
                    if let Some(pc) = self.last_due(now) {
                        self.search.last_dialed.retain(|(p, _)| *p != pc);
                        self.search.last_dialed.push((pc, now));
                        return self.dial(next, Dest::LastOf(pc), now);
                    }
                }
                // Exactly one PC answered everyone and none is trusted: just use it
                // (unknown, it is offered to the user). Several, or trusted PCs to wait
                // for: listed, for the user to pick.
                Plan::Sole if own_way && self.paired.is_empty() => {
                    if let Some(addr) = self.sole_other() {
                        return self.dial(next, Dest::Addr(addr), now);
                    }
                }
                _ => {}
            }
        }
        self.rest(now);
    }

    /// The round is over: the next one goes once the next query is due.
    fn rest(&mut self, now: Instant) {
        let due = self.search.asked.map_or(now, |at| at + self.ask_every(now));
        self.search.round = Round::Resting(due.max(now + RETRY_PAUSE));
    }

    /// How often the search asks at `now`.
    fn ask_every(&self, now: Instant) -> Duration {
        let long = self
            .search
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= ASK_FAST_FOR);
        if long { ASK_EVERY } else { ASK_FAST }
    }

    fn ask_due(&self, now: Instant) -> bool {
        self.search
            .asked
            .is_none_or(|at| now.saturating_duration_since(at) >= self.ask_every(now))
    }

    fn query(&mut self, at: Plan, to: AskTo, now: Instant) {
        let step = self.next_step();
        self.search.asked = Some(now);
        self.search.round = Round::Waiting { step, at };
        self.cmds.push(NetCmd::Ask {
            step,
            to,
            pairing: self.looking_for_new(),
        });
    }

    /// The headset looks for a PC to pair with: it trusts none, or the user picks
    /// another.
    fn looking_for_new(&self) -> bool {
        self.paired.is_empty() || self.search.picking
    }

    /// Whether the search would connect to trusted PC `pc` now: it has no link on its
    /// way or in a session.
    pub(super) fn wants(&self, pc: PcId) -> bool {
        self.paired.iter().any(|p| p.pc == pc)
            && self
                .links
                .get(&pc)
                .is_none_or(|l| matches!(l, Link::Lost { .. }))
    }

    /// Whether the search may connect to PC `pc` on its own: any trusted one, or the
    /// one preferred alone while there is one.
    pub(super) fn may_prefer(&self, pc: PcId) -> bool {
        self.search.preferred.is_empty() || self.search.preferred.contains(&pc)
    }

    /// Which PCs the USB dial takes: the one picked for it; while the user picks, any
    /// but those just left there; else the preferred PCs still wanted (any PC without
    /// a preference).
    fn usb_takes(&self) -> Takes {
        let s = &self.search;
        if s.choice.is_some() {
            return s.choice_pc.map_or(Takes::Any, |pc| Takes::Only(vec![pc]));
        }
        if s.picking {
            return Takes::AllBut(s.left_usb.clone());
        }
        if s.preferred.is_empty() {
            // Not a PC with a link on its way or in a session (over Wi-Fi, say): a handshake with it each round
            // would only be let go, then the rest.
            let linked: Vec<PcId> = self
                .links
                .iter()
                .filter(|(_, l)| !matches!(l, Link::Lost { .. }))
                .map(|(pc, _)| *pc)
                .collect();
            return if linked.is_empty() {
                Takes::Any
            } else {
                Takes::AllBut(linked)
            };
        }
        Takes::Only(
            s.preferred
                .iter()
                .copied()
                .filter(|pc| self.wants(*pc))
                .collect(),
        )
    }

    /// The trusted PC at the cable's end is `pc` now (none: no cable): the list's
    /// marks follow, made again only for the entries that change.
    pub(super) fn at_cable(&mut self, pc: Option<PcId>) {
        let s = &mut self.search;
        if s.usb_pc == pc {
            return;
        }
        s.usb_pc = pc;
        for h in &mut s.found {
            let usb = h.pc.is_some() && h.pc == pc;
            if h.usb != usb {
                h.usb = usb;
                h.ip = shown_ip(h.addr, usb, &s.cable);
            }
        }
    }

    /// The address of a trusted PC that answered and is wanted, the latest first.
    fn trusted_answer(&self) -> Option<SocketAddr> {
        self.search
            .found
            .iter()
            .filter(|h| h.pc.is_some_and(|pc| self.wants(pc) && self.may_prefer(pc)))
            .filter(|h| !self.is_declined(h.addr, h.pc))
            .max_by_key(|h| h.heard)
            .map(|h| h.addr)
    }

    /// Whether the user said "Not now" to the PC that answered from `addr`: a trusted
    /// PC's answer (by its tag, `pc`) by its number alone, so another PC at that
    /// address later (or the declined one over USB) leaves it alone; an answer without
    /// a tag by its address.
    pub(super) fn is_declined(&self, addr: SocketAddr, pc: Option<PcId>) -> bool {
        self.search.declined.is_some_and(|(a, p)| match pc {
            Some(pc) => pc == p,
            None => a == addr,
        })
    }

    fn declined_addr(&self, addr: SocketAddr) -> bool {
        self.search.declined.is_some_and(|(a, _)| a == addr)
    }

    /// The address of the one PC that answered without being a trusted one (it
    /// answers everyone), if exactly one did.
    fn sole_other(&self) -> Option<SocketAddr> {
        let mut others = self.search.found.iter().filter(|h| h.pc.is_none());
        match (others.next(), others.next()) {
            (Some(one), None) => Some(one.addr),
            _ => None,
        }
    }

    /// A trusted PC whose last address is due to be dialed at `now`: wanted, not
    /// dialed there within [`LAST_EVERY`].
    fn last_due(&self, now: Instant) -> Option<PcId> {
        self.paired.iter().map(|p| p.pc).find(|pc| {
            self.wants(*pc)
                && self.may_prefer(*pc)
                && self.search.declined.is_none_or(|(_, d)| d != *pc)
                && self
                    .search
                    .last_dialed
                    .iter()
                    .find(|(p, _)| p == pc)
                    .is_none_or(|(_, at)| now.saturating_duration_since(*at) >= LAST_EVERY)
        })
    }

    /// What the search screen says at `now` (see [`Hint`]).
    pub(super) fn hint(&self, now: Instant) -> Option<Hint> {
        let s = &self.search;
        let long = now.saturating_duration_since(s.since?);
        if self.only.is_some() || s.attempt.is_some() || s.update.is_some() {
            return None;
        }
        if self.looking_for_new() {
            (long >= NEW_HINT_AFTER && s.found.is_empty()).then_some(Hint::NewPc)
        } else {
            let answered = s.found.iter().any(|h| h.pc.is_some());
            (s.choice.is_none() && long >= SILENT_HINT_AFTER && !answered).then_some(Hint::Silent)
        }
    }

    pub(super) fn dial(&mut self, at: Plan, to: Dest, now: Instant) {
        self.dial_taking(at, to, Takes::Any, now);
    }

    fn dial_taking(&mut self, at: Plan, to: Dest, takes: Takes, now: Instant) {
        let step = self.next_step();
        let pair = self
            .search
            .approved
            .filter(|(_, until)| now < *until)
            .map(|(key, _)| key);
        self.search.round = Round::Waiting { step, at };
        self.cmds.push(NetCmd::Dial {
            step,
            to,
            pair,
            pc_shows_code: self.search.pc_shows_code,
            takes,
        });
    }

    fn next_step(&mut self) -> StepId {
        self.search.last_step += 1;
        StepId(self.search.last_step)
    }

    /// The address step `at` of the round dialed, where the round knows it.
    pub(super) fn addr_of(&self, at: Plan) -> Option<SocketAddr> {
        match at {
            Plan::Choice => self.search.choice.or(self.only),
            Plan::Sole => self.sole_other(),
            Plan::Answer => self.trusted_answer(),
            _ => None,
        }
    }
}
