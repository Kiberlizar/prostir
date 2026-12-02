//! A newer headset's messages with fields this build does not know: the bytes after
//! the fields it knows (the message's tail, see `prostir_proto`) are skipped, and the
//! session goes on with what the known fields say.

use prostir_proto::ClientMsg;
use prostir_proto::request::{Asked, Command, Outcome, Request};
use prostir_proto::state::{Prefs, ReqId};
use prostir_testkit::FakeHeadset;

use crate::pc::{Options, Pc, TestDir};
use crate::{SOON, TWO_MONITORS};

/// `Open` whose `Prefs` part has a tail opens the session; `Prefs` on its own with a
/// tail is taken; a request with a tail is answered; a reply to a command with a tail
/// is the answer to that command.
#[test]
fn a_newer_headsets_tails_are_skipped() {
    let dir = TestDir::new("tails");
    dir.save_monitors(TWO_MONITORS);
    let mut keys = dir.pair();
    let mut pc = Pc::start(&dir, &Options::default());
    let mut headset = FakeHeadset::connect_with_tail(pc.addr, &mut keys, &[7; 40])
        .unwrap_or_else(|e| panic!("connecting: {e}"));
    let before = headset.view().pc.limits.clone().unwrap();
    let free = Prefs {
        no_limits: true,
        ..Prefs::default()
    };
    headset
        .send_with_tail(&ClientMsg::Prefs { part: free }, &[1, 2, 3])
        .unwrap();
    headset
        .wait(SOON, "more allowed", |v| {
            v.pc.limits.as_ref().unwrap().virtual_max > before.virtual_max
        })
        .unwrap();
    let sound = ClientMsg::request(ReqId(77), Request::SetSound { to_headset: true });
    headset.send_with_tail(&sound, &[9; 300]).unwrap();
    assert_eq!(headset.reply(ReqId(77), SOON).unwrap(), Outcome::Done);
    headset
        .wait(SOON, "the sound in the headset", |v| {
            v.pc.sound.as_ref().is_some_and(|s| s.to_headset)
        })
        .unwrap();
    headset.reply_with_tail(&[5; 7]);
    pc.tray("recenter");
    headset
        .wait(SOON, "the tray's command", |v| {
            v.commands.contains(&Asked::Known(Command::Recenter))
        })
        .unwrap();
    let answered = pc.wait_log(SOON, "(Known(Recenter)): ");
    assert!(answered.ends_with("Done"), "{answered}");
    assert!(
        pc.lines("ignoring").is_empty(),
        "{:?}",
        pc.lines("ignoring")
    );
    // Still in the session.
    let ping = headset.ask(Request::FindMouse);
    assert!(ping.is_ok(), "{ping:?}");
}
