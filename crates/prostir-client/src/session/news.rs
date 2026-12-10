//! What the network thread reports to the session. Each report is a method of
//! [`Session`]: the trusted PCs, an answer to a query, a dial that found nothing or
//! opened a connection, a PC offered for pairing, the pairing itself, a session that
//! opened and one that ended. A report changes the search and the links and may start
//! the next step; the thread decides nothing itself. They have a file of their own so
//! that a change to how a report is taken does not touch `mod.rs`.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use prostir_proto::state::PcState;

use super::search::{Plan, Round};
use super::{
    Attempt, Dest, FOUND_MAX, FoundHost, LAST_EVERY, Link, LinkEnded, NetCmd, PairedPc, Pc,
    REFUSED_PAUSE, REFUSED_WITHIN, Session, StepId, UNREACHABLE_AFTER, is_usb, link_addr,
    offer_label, shown_ip,
};
use crate::connecting::{Ended, RETRY_PAUSE};
use crate::ids::PcId;
use crate::lang::Texts;
use crate::pending::Asks;
use crate::ui::{OfferWhy, PairingView};

impl Session {
    // ---- What the network thread says ----

    /// The trusted PCs, as the network thread's file says (at the start and after each
    /// change).
    pub fn paired_list(&mut self, list: Vec<PairedPc>) {
        self.paired = list;
        let paired = &self.paired;
        // Forgotten: nothing to put back, nor to prefer.
        if self
            .forgetting
            .as_ref()
            .is_some_and(|f| paired.iter().all(|p| p.pc != f.pc))
        {
            self.forgetting = None;
        }
        self.search
            .preferred
            .retain(|pc| paired.iter().any(|p| p.pc == *pc));
        self.search
            .last_dialed
            .retain(|(pc, _)| paired.iter().any(|p| p.pc == *pc));
        let gone = |pc: PcId| self.paired.iter().all(|p| p.pc != pc);
        if self.search.usb_pc.is_some_and(gone) {
            self.at_cable(None);
        }
    }

    /// A PC answered a query at `now`: listed (where its earlier answer was, so the list
    /// keeps its order and a press picks the PC shown; a new one last), and a trusted
    /// one is connected to at once while the round waits for answers.
    pub fn heard(&mut self, mut host: FoundHost, now: Instant, texts: &Texts) {
        host.label = if host.pairing {
            format!(
                "{} · {}",
                host.name,
                texts.t("headset-connect-pairing-open")
            )
        } else {
            host.name.clone()
        };
        let cable = texts.t("headset-found-cable");
        if self.search.cable != cable {
            cable.clone_into(&mut self.search.cable);
        }
        host.usb = host.pc.is_some() && host.pc == self.search.usb_pc;
        host.ip = shown_ip(host.addr, host.usb, &self.search.cable);
        let (mut addr, pc) = (host.addr, host.pc);
        let found = &mut self.search.found;
        let same = |h: &FoundHost| h.addr == addr || (pc.is_some() && h.pc == pc);
        match found.iter().position(same) {
            // A trusted PC's answer from its last address stays before one from
            // elsewhere (a copy of its answer, or another way to it): kept, as fresh.
            Some(i)
                if pc.is_some()
                    && found[i].pc == pc
                    && found[i].addr != addr
                    && found[i].at_last
                    && !host.at_last =>
            {
                found[i].heard = host.heard;
                addr = found[i].addr;
            }
            Some(i) => {
                found[i] = host;
                // Another entry of the same PC (it moved): one is enough.
                let mut k = 0;
                found.retain(|h| {
                    k += 1;
                    k - 1 == i || !same(h)
                });
            }
            None => {
                if found.len() >= FOUND_MAX
                    && let Some(oldest) = (0..found.len()).min_by_key(|&i| found[i].heard)
                {
                    found.remove(oldest);
                }
                found.push(host);
            }
        }
        // An answer ends the hint at once, not at the next pass.
        self.search.hint = self.hint(now);
        let Round::Waiting { at: Plan::Ask, .. } = self.search.round else {
            return;
        };
        if let Some(only) = self.only {
            if pc.is_some() {
                self.dial(Plan::Choice, Dest::Addr(only), now);
            }
        } else if self.search.choice.is_none()
            && !self.search.picking
            && pc.is_some_and(|pc| self.wants(pc) && self.may_prefer(pc))
            && !self.is_declined(addr, pc)
        {
            self.dial(Plan::Answer, Dest::Addr(addr), now);
        }
    }

    /// Nothing answered at step `step` (or the wait for answers to its query is over):
    /// the round goes on.
    pub fn missed(&mut self, step: StepId, now: Instant) {
        let Round::Waiting { step: waiting, at } = self.search.round else {
            return;
        };
        if waiting != step {
            return;
        }
        if let Some(addr) = self.addr_of(at)
            && let Some(h) = self.search.found.iter().find(|h| h.addr == addr)
        {
            // It answers but refuses the connection again and again: most likely a
            // firewall.
            let times = match self.search.missed_at {
                Some((a, n)) if a == addr => n.saturating_add(1),
                _ => 1,
            };
            self.search.missed_at = Some((addr, times));
            if times >= UNREACHABLE_AFTER {
                self.search.unreachable = Some(h.name.clone());
            }
        }
        // Nothing at the cable's end (or a session holds it already).
        if at == Plan::Usb
            && !self
                .links
                .values()
                .any(|l| link_addr(l).is_some_and(is_usb))
        {
            self.at_cable(None);
        }
        if matches!(
            self.search.attempt,
            Some(Attempt::Dialing { step: s, .. }) if s == step
        ) {
            self.search.attempt = None;
        }
        self.step_after(Some(at), now);
    }

    /// The connection of step `step` is open (TCP): an attempt until the PC's key
    /// says whose it is.
    pub fn dialed(&mut self, step: StepId, addr: SocketAddr) {
        // A connection opened: no firewall in the way.
        self.search.unreachable = None;
        self.search.missed_at = None;
        let Round::Waiting { step: s, at } = self.search.round else {
            return;
        };
        if s != step {
            return;
        }
        self.search.round = Round::Open { step, at };
        match &mut self.search.attempt {
            Some(Attempt::PairOffer { .. }) => {}
            // Waiting while another headset pairs: the pairing screen stays through the
            // next dial of its PC, which pairs again; a dial elsewhere leaves it be.
            Some(Attempt::Pairing {
                step: s,
                addr: a,
                view,
                ..
            }) if view.busy => {
                if *a == addr {
                    *s = step;
                }
            }
            attempt => *attempt = Some(Attempt::Dialing { step, addr }),
        }
    }

    /// The PC at `addr` of step `step` is trusted (or was just paired with): its
    /// session opens. The round is over.
    pub fn reached(&mut self, step: StepId, pc: PcId, addr: SocketAddr, now: Instant) {
        if matches!(
            self.search.attempt,
            Some(Attempt::Dialing { step: s, .. } | Attempt::Pairing { step: s, .. }) if s == step
        ) {
            self.search.attempt = None;
        }
        if is_usb(addr) {
            self.at_cable(Some(pc));
        }
        // A PC already on its way or in a session keeps that link (the network thread
        // never makes a second connection to it).
        if self
            .links
            .get(&pc)
            .is_none_or(|l| matches!(l, Link::Lost { .. }))
        {
            self.links.insert(pc, Link::Connecting { addr });
        }
        if matches!(self.search.round, Round::Open { step: s, .. } | Round::Waiting { step: s, .. } if s == step)
        {
            self.search.round = Round::Resting(now + RETRY_PAUSE);
        }
    }

    /// A PC this headset does not trust answered: the user is asked whether to pair
    /// with it (`why`); its connection is closed meanwhile.
    pub fn offered(&mut self, key: [u8; 32], addr: SocketAddr, why: OfferWhy, texts: &Texts) {
        // Said "Not now" to already: let go without asking again.
        if self
            .search
            .declined
            .is_some_and(|(_, pc)| pc == PcId::of(&key))
        {
            self.cmds.push(NetCmd::Hangup);
            return;
        }
        let label = offer_label(&self.label(addr, texts), addr);
        self.search.approved = None;
        self.search.attempt = Some(Attempt::PairOffer {
            key,
            addr,
            label,
            why,
        });
    }

    /// Pairing with the PC of step `step` (key `key`) goes on: the code it shows the
    /// user, or (`None`) the user is to type the code the PC shows.
    pub fn pairing(
        &mut self,
        step: StepId,
        key: [u8; 32],
        addr: SocketAddr,
        code: Option<String>,
        texts: &Texts,
    ) {
        let failed = matches!(
            &self.search.attempt,
            Some(Attempt::Pairing { view, .. }) if view.failed && !view.busy
        );
        let host = self.label(addr, texts);
        self.search.attempt = Some(Attempt::Pairing {
            step,
            key,
            addr,
            view: PairingView {
                host,
                code,
                typed: String::new(),
                failed,
                busy: false,
            },
        });
    }

    /// The codes did not match; a new attempt follows.
    pub fn pairing_failed(&mut self) {
        if let Some(view) = self.pairing_mut() {
            view.failed = true;
            view.typed.clear();
        }
    }

    /// Pairing at step `step` waits: another headset pairs with the PC now. The
    /// pairing screen says so and stays while the search rests and dials the PC again
    /// (the user's agreement to pair holds), until that pairs, the PC refuses
    /// otherwise, the agreement runs out or the user turns elsewhere.
    pub fn pairing_busy(&mut self, step: StepId) {
        if let Some(Attempt::Pairing { step: s, view, .. }) = &mut self.search.attempt
            && *s == step
        {
            view.busy = true;
            view.failed = false;
            view.code = None;
            view.typed.clear();
        }
    }

    /// The PC speaks another protocol version: which side to update.
    pub fn incompatible(&mut self, pc_newer: bool, pc_app: String) {
        self.search.update = Some((pc_newer, pc_app));
    }

    /// The session with PC `pc` opened at `addr`: the link is connected, with its
    /// state from the parts that follow.
    pub fn connected_to(&mut self, pc: PcId, addr: SocketAddr, texts: &Texts) {
        // Paired again inside the session's opening (the PC had forgotten the
        // headset), or dialed there: that attempt is over.
        let its = match &self.search.attempt {
            Some(Attempt::Pairing { key, .. }) => PcId::of(key) == pc,
            Some(Attempt::Dialing { addr: a, .. }) => *a == addr,
            _ => false,
        };
        if its {
            self.search.attempt = None;
        }
        // A pick and an agreement to pair are for one connection: once its session is
        // open, the search goes its own way again (the answers with a trusted tag, the
        // last address), so the PC is found when it moves or the cable goes; but for
        // the PCs picked alone (see `Search::preferred`). The pick may open over USB
        // (its PC at the cable). While the user picks after "Change PC", a session over
        // the cable is the user's choice too: picking is over, or the search would
        // wait for a tap once the cable goes.
        let s = &mut self.search;
        // Only the cable counts: a session queued for a link that "Change PC" or
        // forgetting just left (over Wi-Fi, or the PC left at the cable) is no choice.
        let picked_at_cable = s.picking && is_usb(addr) && !s.left_usb.contains(&pc);
        if s.choice == Some(addr) || s.choice_pc == Some(pc) || picked_at_cable {
            s.choice = None;
            s.choice_pc = None;
            s.picking = false;
            s.left_usb.clear();
            s.usb_held = false;
            s.preferred.insert(pc);
        }
        if is_usb(addr) {
            self.at_cable(Some(pc));
        }
        if self
            .search
            .approved
            .is_some_and(|(key, _)| PcId::of(&key) == pc)
        {
            self.search.approved = None;
        }
        let label = self.label(addr, texts);
        self.links.insert(
            pc,
            Link::Connected(Box::new(Pc {
                addr,
                label,
                state: PcState::default(),
                asks: Asks::default(),
                input_off_said: false,
            })),
        );
        self.search.update = None;
        self.search.unreachable = None;
        self.offline_since = None;
        self.media_due();
    }

    /// The connection of step `step` (and of PC `pc`, if it got that far) ended at
    /// `now`, after `lasted`, as `ended` says. The link is lost (what waited for an
    /// answer gets none), and the search rests for as long as the way it ended asks.
    pub fn ended(
        &mut self,
        step: StepId,
        pc: Option<PcId>,
        ended: &Ended,
        lasted: Duration,
        now: Instant,
    ) -> LinkEnded {
        let mut out = LinkEnded::default();
        let at = match self.search.round {
            Round::Open { step: s, at } | Round::Waiting { step: s, at } if s == step => Some(at),
            _ => None,
        };
        let via_usb = at == Some(Plan::Usb)
            || matches!(
                self.search.attempt,
                Some(Attempt::Dialing { step: s, addr }) if s == step && is_usb(addr)
            );
        if ended.incompatible {
            self.search.update_at_cable = via_usb;
        }
        // Let go after the handshake (not a PC this dial takes): nothing opened, and
        // the round goes on at once with its next step.
        if let Some(other) = ended.let_go {
            if via_usb {
                // A PC this headset does not trust is no mark in the list.
                let trusted = self.paired.iter().any(|p| p.pc == other);
                self.at_cable(trusted.then_some(other));
                if self.search.choice.is_none() {
                    self.search.usb_rest = Some(now + LAST_EVERY);
                }
            }
            if matches!(
                self.search.attempt,
                Some(Attempt::Dialing { step: s, .. }) if s == step
            ) {
                self.search.attempt = None;
            }
            if let Some(at) = at {
                self.step_after(Some(at), now);
            }
            return out;
        }
        let refused = ended
            .refused
            .is_some_and(|t| now.saturating_duration_since(t) < REFUSED_WITHIN)
            || ended.incompatible;
        // The USB dial opened and closed with no PC behind it, before any word: an
        // `adb reverse` left from a PC where Prostir no longer runs. Nothing is at the
        // cable, so the round goes on with its next step as after a miss (starting
        // over at USB would never reach the network).
        let stale_usb = pc.is_none()
            && !refused
            && !ended.opened
            && matches!(self.search.round, Round::Open { step: s, at: Plan::Usb } if s == step)
            && matches!(
                self.search.attempt,
                Some(Attempt::Dialing { step: s, .. }) if s == step
            );
        if stale_usb {
            self.search.attempt = None;
            if !self
                .links
                .values()
                .any(|l| link_addr(l).is_some_and(is_usb))
            {
                self.at_cable(None);
            }
            self.step_after(Some(Plan::Usb), now);
            return out;
        }
        if let Some(pc) = pc
            && let Some(link) = self.links.get_mut(&pc)
        {
            let was_connected = matches!(link, Link::Connected(_));
            // The cable may be gone with it: the next USB dial says who is there.
            let over_usb = link_addr(link).is_some_and(is_usb);
            if let Link::Connected(p) = link {
                out.waited = p.asks.disconnected();
            }
            *link = Link::Lost { since: now };
            // Offline only after a session: a link that never opened (the PC asked to
            // pair again, say) changes nothing the user had.
            out.offline = was_connected && self.main().is_none();
            if out.offline {
                self.offline_since = Some(now);
            }
            if over_usb && self.search.usb_pc == Some(pc) {
                self.at_cable(None);
            }
            self.media_due();
        }
        let ended_its = match &self.search.attempt {
            Some(Attempt::Dialing { step: s, .. }) => *s == step,
            // Waiting while another headset pairs: the screen stays for the next dial.
            Some(Attempt::Pairing { step: s, view, .. }) => *s == step && !view.busy,
            _ => false,
        };
        if ended_its {
            self.search.attempt = None;
        }
        let pause = if refused {
            REFUSED_PAUSE
        } else if ended.retry_at_once(lasted) {
            Duration::ZERO
        } else {
            RETRY_PAUSE
        };
        match self.search.round {
            Round::Open { step: s, .. } | Round::Waiting { step: s, .. } if s == step => {
                self.search.round = Round::Resting(now + pause);
            }
            // The round was over once the PC was reached; the next one waits as long.
            Round::Resting(_) | Round::Idle if pc.is_some() => {
                self.search.round = Round::Resting(now + pause);
            }
            _ => {}
        }
        out
    }

    /// Part of PC `pc`'s state came (checked by the network thread already).
    pub fn part(&mut self, pc: PcId, part: prostir_proto::HostMsg) -> Result<(), String> {
        let Some(p) = self.pc_mut(pc) else {
            return Ok(());
        };
        p.state.take(part).map(|_| ()).map_err(|e| e.to_string())
    }
}
