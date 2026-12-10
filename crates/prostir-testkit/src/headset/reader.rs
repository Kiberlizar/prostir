//! The fake headset's threads: the reader, which takes what the PC sends and answers at
//! once what a headset answers, and the pinger.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prostir_proto::link::{Closer, RecordReceiver, RecordSender};
use prostir_proto::packet::Assembler;
use prostir_proto::request::{Asked, Command, Outcome};
use prostir_proto::state::{DisplayId, ErrorCode, Prefs};
use prostir_proto::{ClientMsg, HostMsg};

use super::{ACK_EVERY, Arrived, PING_EVERY, Shared, monotonic_ns, send, send_with_tail};
use crate::lock;

/// What the reader reads: the PC's messages that came before the snapshot, then the
/// connection.
pub(super) struct Reading {
    pub(super) receiver: Box<dyn RecordReceiver>,
    pub(super) packets: Assembler,
    pub(super) early: Vec<HostMsg>,
}

/// Reads everything the PC sends on a thread of its own, acknowledging frames as
/// shown (at most every [`ACK_EVERY`] per stream). The channel closes with the
/// connection.
pub(super) fn spawn_reader(
    reading: Reading,
    writer: Arc<Mutex<Box<dyn RecordSender>>>,
    shared: Arc<Shared>,
    closer: Closer,
    read_rate: Option<u64>,
) -> std::io::Result<Receiver<Arrived>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("fake-headset".into())
        .spawn(move || {
            // However reading stops, the connection closes with it, as in the Quest app.
            struct Close(Closer);
            impl Drop for Close {
                fn drop(&mut self) {
                    self.0.close();
                }
            }
            let _close = Close(closer.clone());
            let mut acked: BTreeMap<DisplayId, Instant> = BTreeMap::new();
            // Bytes read but not yet waited for, when reading at a set rate.
            let mut unpaid = 0u64;
            let Reading {
                mut receiver,
                mut packets,
                early,
            } = reading;
            let mut early = early.into_iter();
            loop {
                let (msg, between_fragments) = if let Some(msg) = early.next() {
                    (msg, false)
                } else {
                    shared.wait_while_stalled();
                    let record = match receiver.recv() {
                        Ok(record) => record,
                        Err(e) => {
                            *lock(&shared.end) = Some(e.kind());
                            return;
                        }
                    };
                    if let Some(rate) = read_rate {
                        unpaid += record.len() as u64;
                        let owed = Duration::from_secs_f64(unpaid as f64 / rate as f64);
                        if owed >= Duration::from_millis(2) {
                            std::thread::sleep(owed);
                            unpaid = 0;
                        }
                    }
                    let complete = match packets.push(record) {
                        Ok(complete) => complete,
                        Err(e) => {
                            *lock(&shared.end) = Some(std::io::Error::from(e).kind());
                            return;
                        }
                    };
                    let Some(m) = complete else {
                        // Half a message in: hang up now if asked to.
                        if shared.cut_mid_message.load(Ordering::Relaxed) {
                            *lock(&shared.end) = Some(std::io::ErrorKind::ConnectionAborted);
                            return;
                        }
                        continue;
                    };
                    let between_fragments = packets.assembling() > 0;
                    let msg = match HostMsg::from_message(m) {
                        Ok(Some(msg)) => msg,
                        Ok(None) => continue,
                        Err(e) => {
                            *lock(&shared.end) = Some(e.kind());
                            return;
                        }
                    };
                    (msg, between_fragments)
                };
                let (at, monotonic_ns) = (Instant::now(), monotonic_ns());
                let mut round_trip = None;
                match &msg {
                    // Answered at once, from here, as the Quest app does.
                    HostMsg::Ping { seq } => {
                        let pong = ClientMsg::Pong { seq: *seq };
                        let _ = send(&mut **lock(&writer), pong);
                    }
                    HostMsg::Pong { seq } => {
                        round_trip = lock(&shared.pings).pong(*seq, at);
                    }
                    // Takes the PC's level as the headset app does (to its next step
                    // the way the slider moved), unless its own change crossed it.
                    HostMsg::VolumeAsk { asked } => {
                        let answer = lock(&shared.volume).as_mut().map(|(v, s)| {
                            let level = v.now().level;
                            v.asked(asked, |to, muted| (s.take(level, to, at), muted))
                        });
                        if let Some(part) = answer {
                            let _ = send(&mut **lock(&writer), ClientMsg::Volume { part });
                        }
                    }
                    // Done, as far as a fake headset does anything; a kind it does not
                    // know is unsupported, as the Quest app answers it.
                    HostMsg::Command { req, asked } if !shared.silent.load(Ordering::Relaxed) => {
                        let refused = *lock(&shared.refuse);
                        let outcome = match asked {
                            Asked::Known(_) if let Some(code) = refused => {
                                Outcome::failed(code, "refused by the fake headset")
                            }
                            // The arrangement's commands: the scene first, then the reply.
                            Asked::Known(command) => {
                                let done = lock(&shared.arrangement)
                                    .as_mut()
                                    .and_then(|a| a.command(*req, command));
                                match done {
                                    Some((outcome, scene)) => {
                                        if let Some(part) = scene {
                                            let msg = ClientMsg::Scene { part };
                                            let _ = send(&mut **lock(&writer), msg);
                                        }
                                        outcome
                                    }
                                    None => Outcome::Done,
                                }
                            }
                            Asked::Unknown { .. } => Outcome::failed(ErrorCode::UNSUPPORTED, ""),
                        };
                        // "No limits" changes its preferences, which it says first, as
                        // the Quest app does.
                        if let (Asked::Known(Command::NoLimits { on }), Outcome::Done) =
                            (asked, &outcome)
                        {
                            let part = Prefs {
                                no_limits: *on,
                                ..Prefs::default()
                            };
                            let _ = send(&mut **lock(&writer), ClientMsg::Prefs { part });
                        }
                        // A profile named anew (by its number), said before the answer.
                        let renamed = match (asked, &outcome) {
                            (
                                Asked::Known(Command::RenameProfile { profile, name }),
                                Outcome::Done,
                            ) => {
                                let mut profiles = lock(&shared.profiles);
                                profile
                                    .parse::<usize>()
                                    .ok()
                                    .and_then(|n| {
                                        profiles.as_mut()?.list.get_mut(n.checked_sub(1)?)
                                    })
                                    .map(|p| name.trim().clone_into(&mut p.name))
                                    .and_then(|()| profiles.clone())
                            }
                            _ => None,
                        };
                        let outcome = match (asked, renamed) {
                            (_, Some(part)) => {
                                let _ = send(&mut **lock(&writer), ClientMsg::Profiles { part });
                                outcome
                            }
                            (Asked::Known(Command::RenameProfile { profile, .. }), None)
                                if outcome == Outcome::Done =>
                            {
                                Outcome::failed(ErrorCode::NO_SUCH_PROFILE, profile)
                            }
                            _ => outcome,
                        };
                        let reply = ClientMsg::Reply { req: *req, outcome };
                        let tail = lock(&shared.reply_tail).clone();
                        let _ = send_with_tail(&mut **lock(&writer), &reply, &tail);
                    }
                    _ => {}
                }
                if let HostMsg::Frame {
                    id,
                    generation,
                    seq,
                    ..
                } = &msg
                    && acked.get(id).is_none_or(|t| t.elapsed() >= ACK_EVERY)
                {
                    acked.insert(*id, Instant::now());
                    let shown = ClientMsg::FrameShown {
                        id: *id,
                        generation: *generation,
                        seq: *seq,
                    };
                    let _ = send(&mut **lock(&writer), shown);
                }
                let arrived = Arrived {
                    msg,
                    at,
                    monotonic_ns,
                    round_trip,
                    between_fragments,
                };
                if tx.send(arrived).is_err() {
                    return;
                }
            }
        })?;
    Ok(rx)
}

/// Pings the PC every [`PING_EVERY`] (but not while stalled) until the connection
/// closes.
pub(super) fn spawn_pinger(
    writer: Arc<Mutex<Box<dyn RecordSender>>>,
    shared: Arc<Shared>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("fake-headset-ping".into())
        .spawn(move || {
            loop {
                std::thread::sleep(PING_EVERY);
                shared.wait_while_stalled();
                let seq = lock(&shared.pings).ping(Instant::now());
                if send(&mut **lock(&writer), ClientMsg::Ping { seq }).is_err() {
                    return;
                }
            }
        })?;
    Ok(())
}
