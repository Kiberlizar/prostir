//! Scenarios of what the network thread reports (see `news.rs`): the answers to a query
//! and which PC is dialed for one, a PC offered for pairing and the user's answer, pairing
//! and its retries, and how a session ended.

use super::*;

/// A trusted PC's answer leads to its connection at once, while the query still waits
/// for more; the one PC that answers everyone is dialed at the end of the round, and
/// refusing the connection in two rounds in a row, it is most likely behind a firewall.
#[test]
fn answers_lead_to_the_pc() {
    let mut sim = Sim::new(MAX_PCS);
    sim.paired(&[1]);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.missed(s);
    let (_, _) = sim.asked(None);
    sim.answer(Some(1), addr(5));
    let (s, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Addr(addr(5)), "at once");
    sim.reach(s, 1, addr(5));
    assert_eq!(sim.s.host(), Some("PC 1"), "named as it answered");
    let _ = sim.cmds();
    // A session: no queries at all, however long.
    for _ in 0..60 {
        sim.after(Duration::from_secs(1));
        assert!(sim.cmds().is_empty(), "nothing asked during a session");
    }
    // Unpaired, one PC answers everyone: it is dialed after the typed address.
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.missed(s);
    let (s, pairing) = sim.asked(None);
    assert!(
        pairing,
        "no trusted PC: the query carries the headset's name"
    );
    sim.answer(None, addr(7));
    assert!(
        sim.cmds().is_empty(),
        "an unknown PC waits for the end of the query"
    );
    sim.missed(s);
    let (s, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::HostFile);
    sim.missed(s);
    let (s, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Addr(addr(7)));
    sim.missed(s);
    assert_eq!(
        sim.s.search().unreachable,
        None,
        "once may be a connection slower than a dial waits"
    );
    // The next round the same.
    sim.after(ASK_FAST);
    let (s, _) = sim.step();
    sim.missed(s);
    let (s, _) = sim.asked(None);
    sim.answer(None, addr(7));
    sim.missed(s);
    let (s, _) = sim.step();
    sim.missed(s);
    let (s, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Addr(addr(7)));
    sim.missed(s);
    assert_eq!(
        sim.s.search().unreachable.as_deref(),
        Some("Desk"),
        "it answers but refuses again: a firewall"
    );
    // Any connection that opens takes it back.
    sim.s.dialed(StepId(999), addr(7));
    assert_eq!(sim.s.search().unreachable, None);
    // Two of them: none is picked for the user.
    sim.after(ASK_FAST);
    let (s, _) = sim.step();
    sim.missed(s);
    let (s, _) = sim.asked(None);
    sim.answer(None, addr(7));
    sim.answer(None, addr(8));
    sim.missed(s);
    let (s, _) = sim.step();
    sim.missed(s);
    assert!(sim.cmds().is_empty(), "two PCs: the user picks");
    assert_eq!(sim.s.search().found.len(), 2);
    // Answers go from the list once not heard for a while.
    sim.after(HEARD_WITHIN);
    assert!(sim.s.search().found.is_empty());
}

/// Connected, the search stops (one PC at a time); the session ending starts it again,
/// at once after a session that ran a while and broke off, after the usual pause
/// otherwise, and after 10 s when the PC refused or speaks another version.
#[test]
fn after_a_session_the_search_rests_as_it_ended() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.reach(s, 1, usb());
    assert_eq!(sim.s.main(), Some(pc(1)));
    assert_eq!(sim.s.host(), Some("PC (USB)"));
    assert_eq!(sim.cmds(), [NetCmd::MediaTo(Some(pc(1)))]);
    sim.after(Duration::from_secs(60));
    assert!(sim.cmds().is_empty(), "no search during the session");
    // Broke off after a minute: again at once.
    let broke = Ended {
        opened: true,
        ..Ended::default()
    };
    let ended = sim.end(s, Some(1), &broke, Duration::from_secs(60));
    assert!(ended.offline);
    assert!(matches!(sim.s.links()[&pc(1)], Link::Lost { .. }));
    assert_eq!(sim.cmds(), [NetCmd::MediaTo(None)]);
    sim.after(Duration::ZERO);
    let (s, _) = sim.step();
    sim.reach(s, 1, usb());
    let _ = sim.cmds();
    // Right after it opened: the usual pause.
    sim.end(s, Some(1), &broke, Duration::from_millis(500));
    let _ = sim.cmds();
    sim.after(RETRY_PAUSE - MS);
    assert!(sim.cmds().is_empty());
    sim.after(MS);
    let (s, _) = sim.step();
    // The PC said what is wrong and hung up: 10 s.
    sim.s.dialed(s, usb());
    let refused = Ended {
        refused: Some(sim.now),
        ..Ended::default()
    };
    sim.end(s, None, &refused, Duration::from_millis(50));
    sim.after(REFUSED_PAUSE - MS);
    assert!(sim.cmds().is_empty());
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.incompatible(true, "0.3.0".into());
    let other = Ended {
        incompatible: true,
        ..Ended::default()
    };
    sim.end(s, None, &other, Duration::from_millis(50));
    assert_eq!(sim.s.search().update, Some((true, "0.3.0".into())));
    sim.after(REFUSED_PAUSE - MS);
    assert!(sim.cmds().is_empty());
    sim.after(MS);
    let (s, _) = sim.step();
    sim.reach(s, 1, usb());
    assert_eq!(
        sim.s.search().update,
        None,
        "a session opened: nothing to update"
    );
}

/// A PC of another version over the cable and one of this version on the network:
/// from the page that says which side to update, the other PC is picked and its
/// session opens, with nothing left to update; the pause after the refusal does not
/// hold the pick back.
#[test]
fn another_version_leaves_the_other_pc_to_pick() {
    let mut sim = Sim::new(MAX_PCS);
    sim.paired(&[1, 2]);
    sim.after(MS);
    let (s, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Usb);
    sim.s.dialed(s, usb());
    sim.s.incompatible(true, "0.3.0".into());
    let other = Ended {
        incompatible: true,
        ..Ended::default()
    };
    sim.end(s, None, &other, Duration::from_millis(50));
    assert_eq!(sim.s.search().update, Some((true, "0.3.0".into())));
    // The page lists what answered: the other PC, on the network.
    sim.answer(Some(2), addr(7));
    let i = sim
        .s
        .search()
        .found
        .iter()
        .position(|h| h.pc == Some(pc(2)))
        .expect("the other PC is listed");
    sim.s.pick_found(i, sim.now);
    sim.after(Duration::ZERO);
    let (s, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Addr(addr(7)), "the pick, at once");
    sim.reach(s, 2, addr(7));
    assert_eq!(sim.s.search().update, None);
}

/// An unknown PC is offered to the user, and nothing connects until they answer;
/// "Pair" dials it again with its key, for as long as the answer holds.
#[test]
fn an_unknown_pc_waits_for_the_users_answer() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.offered(key(5), usb(), OfferWhy::New, &sim.texts);
    sim.end(s, None, &Ended::default(), Duration::from_millis(80));
    assert!(matches!(
        &sim.s.search().attempt,
        Some(Attempt::PairOffer { label, why: OfferWhy::New, .. }) if label == "PC (USB)"
    ));
    sim.after(Duration::from_secs(30));
    assert!(sim.cmds().is_empty(), "waiting for the answer");
    sim.s.answer_offer(true, sim.now);
    sim.after(Duration::ZERO);
    let (s, cmd) = sim.step();
    let NetCmd::Dial { to, pair, .. } = cmd else {
        unreachable!()
    };
    assert_eq!((to, pair), (Dest::Usb, Some(key(5))));
    // Pairing, with the PC showing the code: swapped, it starts over.
    sim.s.dialed(s, usb());
    sim.s.pairing(s, key(5), usb(), None, &sim.texts);
    sim.s.pairing_mut().unwrap().typed.push('1');
    sim.s.switch_pairing_side(sim.now);
    assert_eq!(sim.cmds(), [NetCmd::Hangup]);
    sim.end(s, None, &Ended::default(), Duration::from_secs(5));
    sim.after(RETRY_PAUSE);
    let (s, cmd) = sim.step();
    assert!(matches!(
        cmd,
        NetCmd::Dial {
            pc_shows_code: true,
            pair: Some(_),
            ..
        }
    ));
    sim.s.dialed(s, usb());
    sim.s
        .pairing(s, key(5), usb(), Some("123 456".into()), &sim.texts);
    sim.s.pairing_failed();
    sim.s
        .pairing(s, key(5), usb(), Some("654 321".into()), &sim.texts);
    assert!(
        sim.s.pairing_mut().unwrap().failed,
        "the last codes did not match"
    );
    sim.reach(s, 5, usb());
    assert!(sim.s.search().attempt.is_none());
    assert!(sim.s.connected(pc(5)));
    // Later, the answer no longer holds: an unknown PC is offered again.
    sim.end(s, Some(5), &Ended::default(), Duration::from_secs(1));
    sim.after(APPROVAL);
    let (_, cmd) = sim.step();
    assert!(matches!(cmd, NetCmd::Dial { pair: None, .. }));
    // "Not now": wait for the user to pick a PC, only asking (to list the PCs).
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s
        .offered(key(5), usb(), OfferWhy::Forgotten, &sim.texts);
    sim.end(s, None, &Ended::default(), MS);
    sim.s.answer_offer(false, sim.now);
    sim.after(RETRY_PAUSE);
    let (s, pairing) = sim.asked(None);
    assert!(pairing);
    sim.missed(s);
    assert!(sim.cmds().is_empty(), "nothing dialed");
}

/// The PC forgot the headset: it asks to pair again when the session opens, inside the
/// trusted link. Pairing then (with the user's approval), and the session after it
/// ends the attempt; a second dial of the same PC changes nothing of its link.
#[test]
fn pairing_again_inside_the_link() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.reached(s, pc(1), usb(), sim.now);
    // Asked to pair: the user is asked, the link ends without a session.
    sim.s.offered(key(1), usb(), OfferWhy::New, &sim.texts);
    let ended = sim.end(s, Some(1), &Ended::default(), Duration::from_millis(50));
    assert!(!ended.offline, "no session was had");
    sim.s.answer_offer(true, sim.now);
    sim.after(Duration::ZERO);
    let (s, cmd) = sim.step();
    assert!(matches!(cmd, NetCmd::Dial { pair: Some(k), .. } if k == key(1)));
    sim.s.dialed(s, usb());
    sim.s.reached(s, pc(1), usb(), sim.now);
    sim.s.pairing(s, key(1), usb(), None, &sim.texts);
    assert!(sim.s.pairing_mut().is_some());
    // The same PC again, by another way: its link stays as it is.
    sim.s.reached(StepId(99), pc(1), addr(7), sim.now);
    assert!(matches!(sim.s.links()[&pc(1)], Link::Connecting { addr: a } if a == usb()));
    sim.s.connected_to(pc(1), usb(), &sim.texts);
    assert!(sim.s.search().attempt.is_none(), "the pairing is over");
    assert!(sim.s.connected(pc(1)));
}

/// A PC that answers again keeps its place in the list (a press picks the PC shown),
/// and the list says what it shows once, when the answer comes; the time alone
/// changing the list or the hint is told.
#[test]
fn the_list_keeps_its_order() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let mut pairing = found("Desk".into(), addr(7), None, sim.now);
    pairing.pairing = true;
    sim.s.heard(pairing, sim.now, &sim.texts);
    sim.answer(None, addr(8));
    sim.now += Duration::from_secs(2);
    sim.answer(None, addr(7));
    let listed: Vec<_> = sim
        .s
        .search()
        .found
        .iter()
        .map(|h| (h.addr, h.label.as_str(), h.ip.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            (addr(7), "Desk", "192.168.1.7"),
            (addr(8), "Desk", "192.168.1.8")
        ]
    );
    let mut open = found("Desk".into(), addr(8), None, sim.now);
    open.pairing = true;
    sim.s.heard(open, sim.now, &sim.texts);
    assert_eq!(sim.s.search().found[1].label, "Desk · pairing open");
    // While the answers are fresh, nothing changes with the time.
    assert!(!sim.s.tick(sim.now), "nothing changed");
    sim.now += HEARD_WITHIN;
    assert!(sim.s.tick(sim.now), "the answers went: the menu changes");
    assert!(sim.s.search().found.is_empty());
}

/// A decline is the PC's, not its address's: a trusted PC's answer from the address of
/// a PC declined is taken; the declined PC offered again is let go without asking.
/// A trusted PC's answer from its last address stays before a copy from elsewhere.
#[test]
fn a_decline_is_the_pcs_and_the_last_address_wins() {
    let mut sim = Sim::new(MAX_PCS);
    sim.paired(&[1]);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.offered(key(5), usb(), OfferWhy::New, &sim.texts);
    sim.end(s, None, &Ended::default(), MS);
    sim.s.answer_offer(false, sim.now);
    // The declined PC comes again (another way): let go, nothing asked.
    sim.s.offered(key(5), addr(9), OfferWhy::New, &sim.texts);
    assert!(sim.s.search().attempt.is_none());
    assert_eq!(sim.cmds(), [NetCmd::Hangup]);
    // The trusted PC answers.
    sim.after(ASK_FAST);
    let (_, _) = sim.asked(None);
    let mut at_last = found("PC 1".into(), addr(5), Some(pc(1)), sim.now);
    at_last.at_last = true;
    // First a copy of its answer from elsewhere, then from its last address.
    sim.s.heard(
        found("PC 1".into(), addr(6), Some(pc(1)), sim.now),
        sim.now,
        &sim.texts,
    );
    let (_, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Addr(addr(6)), "the only one so far");
    sim.s.heard(at_last, sim.now, &sim.texts);
    sim.s.heard(
        found("PC 1".into(), addr(6), Some(pc(1)), sim.now),
        sim.now,
        &sim.texts,
    );
    let listed: Vec<_> = sim.s.search().found.iter().map(|h| h.addr).collect();
    assert_eq!(listed, [addr(5)], "its last address kept");
    let mut sim = Sim::new(MAX_PCS);
    sim.paired(&[1]);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.offered(key(5), usb(), OfferWhy::New, &sim.texts);
    sim.end(s, None, &Ended::default(), MS);
    sim.s.answer_offer(false, sim.now);
    sim.after(ASK_FAST);
    let (_, _) = sim.asked(None);
    sim.answer(Some(1), usb());
    let (_, cmd) = sim.step();
    assert_eq!(
        dest(&cmd),
        Dest::Addr(usb()),
        "a trusted PC at the declined address"
    );
}

/// Told that another headset pairs with the PC, the pairing screen says so and stays
/// while the search rests and dials the PC again to pair, with no question to the
/// user; once the agreement to pair runs out, it is gone.
#[test]
fn pairing_while_another_headset_does_tries_again() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.offered(key(5), usb(), OfferWhy::New, &sim.texts);
    sim.end(s, None, &Ended::default(), MS);
    sim.s.answer_offer(true, sim.now);
    let agreed = sim.now;
    let mut busy_dials = 0;
    loop {
        sim.after(Duration::ZERO);
        let (s, cmd) = sim.step();
        let NetCmd::Dial { to, pair, .. } = cmd else {
            panic!("{cmd:?}")
        };
        assert_eq!((to, pair), (Dest::Usb, Some(key(5))), "the PC, to pair");
        sim.s.dialed(s, usb());
        sim.s.pairing(s, key(5), usb(), None, &sim.texts);
        sim.s.pairing_busy(s);
        let refused = Ended {
            refused: Some(sim.now),
            ..Ended::default()
        };
        sim.end(s, None, &refused, MS);
        busy_dials += 1;
        let view = sim.s.pairing_mut().expect("the pairing screen stays");
        assert!(view.busy && !view.failed && view.typed.is_empty());
        sim.after(REFUSED_PAUSE - MS);
        assert!(sim.cmds().is_empty(), "resting");
        if sim.now + REFUSED_PAUSE >= agreed + APPROVAL {
            break;
        }
        sim.after(MS);
    }
    assert!(busy_dials > 10, "{busy_dials}");
    sim.after(REFUSED_PAUSE);
    assert!(sim.s.pairing_mut().is_none(), "the agreement ran out");
}

/// Waiting while another headset pairs ends when the user turns elsewhere: "Change
/// PC" leaves the pairing screen, and the PC is not dialed to pair any more.
#[test]
fn waiting_to_pair_ends_with_change_pc() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.offered(key(5), usb(), OfferWhy::New, &sim.texts);
    sim.end(s, None, &Ended::default(), MS);
    sim.s.answer_offer(true, sim.now);
    sim.after(Duration::ZERO);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    sim.s.pairing(s, key(5), usb(), None, &sim.texts);
    sim.s.pairing_busy(s);
    let refused = Ended {
        refused: Some(sim.now),
        ..Ended::default()
    };
    sim.end(s, None, &refused, MS);
    sim.s.change_pc();
    assert!(sim.s.pairing_mut().is_none());
    for _ in 0..3 {
        sim.after(REFUSED_PAUSE);
        for cmd in sim.cmds() {
            assert!(
                !matches!(cmd, NetCmd::Dial { pair: Some(_), .. }),
                "{cmd:?}"
            );
        }
    }
}

/// The PC refused to pair (no dialog for the code): "the other way round" on the
/// offer pairs again at once, with the other side showing the code.
#[test]
fn the_other_way_after_a_refusal_pairs_again() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.dialed(s, usb());
    let why = OfferWhy::PcRefused { pc_shows: false };
    sim.s.offered(key(5), usb(), why, &sim.texts);
    let refused = Ended {
        refused: Some(sim.now),
        ..Ended::default()
    };
    sim.end(s, None, &refused, MS);
    sim.after(Duration::from_secs(1));
    assert!(sim.cmds().is_empty(), "waiting for the user");
    sim.s.switch_pairing_side(sim.now);
    sim.after(Duration::ZERO);
    let (_, cmd) = sim.step();
    assert!(
        matches!(
            cmd,
            NetCmd::Dial {
                pair: Some(k),
                pc_shows_code: true,
                ..
            } if k == key(5)
        ),
        "{cmd:?}"
    );
}
