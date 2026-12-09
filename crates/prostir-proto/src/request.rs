//! Requests from the headset, commands from the PC, and the one reply each gets.
//!
//! A request or command is an envelope: the asking side's [`ReqId`](crate::state::ReqId),
//! a `u8` kind, then the kind's fields. A kind the reader does not know reads as
//! [`Asked::Unknown`] with its fields skipped, and is answered with
//! [`ErrorCode::UNSUPPORTED`], so "exactly one reply" holds between any two versions.
//!
//! The envelope runs to the end of its message, so the bytes after a known kind's
//! fields are the message's tail (see the crate root): a later version may add a field
//! at the end of a kind that an older reader can do without (doing what it did before
//! the field). A field without which an older reader would do the wrong thing (and
//! still say `Done`) makes a new kind instead. A new [`Outcome`], or a new meaning of
//! a field, comes only with a new kind or a capability.

use crate::Codec;
use crate::state::{DisplayId, ErrorCode, MAX_DETAIL, MAX_DISPLAY_NAME, MAX_DISPLAYS, Mode};
use crate::wire::{Reader, Wire, WireError, wire_enum, wire_struct};

/// Longest path in [`Outcome::Saved`], in bytes: a path on Linux.
pub const MAX_PATH: usize = 4096;

wire_enum! {
    /// Which display becomes the primary one after [`Request::SetDisplays`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Primary {
        /// The monitor made for `modes[index]`.
        0 => Index { index: u8 },
        /// A display of the PC itself (the laptop's panel, say).
        1 => Display { id: DisplayId },
    }
}

wire_enum! {
    message
    /// What the headset asks the PC to change, from its menu.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Request {
        /// A new monitor: [`Outcome::Added`].
        1 => AddDisplay { mode: Mode },
        2 => RemoveDisplay { id: DisplayId },
        /// The monitors of a profile, left to right: [`Outcome::Ids`] in the order of
        /// `modes`. Monitors of a size that is there already are kept, with their
        /// windows; `shown_physical` are the displays of the PC to show.
        3 => SetDisplays {
            #[wire(max = MAX_DISPLAYS)]
            modes: Vec<Mode>,
            primary: Option<Primary>,
            #[wire(max = MAX_DISPLAYS)]
            shown_physical: Vec<DisplayId>,
        },
        4 => SetPrimary { id: DisplayId },
        /// Shows or hides a display of the PC itself.
        5 => ShowPhysical { id: DisplayId, shown: bool },
        /// How the PC encodes; none leaves that setting as it is. What came of it shows
        /// in `Encoding`.
        9 => SetEncoding {
            bitrate: Option<u16>,
            codec: Option<Codec>,
            software: Option<bool>,
            sharp: Option<bool>,
        },
        /// The PC's sound in the headset, or on the PC.
        40 => SetSound { to_headset: bool },
        /// The PC's active window on a panel of its own: [`Outcome::Added`].
        80 => DetachWindow,
        /// The PC's active window onto display `id`.
        81 => WindowHere { id: DisplayId },
        /// A picture of display `id` saved on the PC: [`Outcome::Saved`].
        10 => Screenshot { id: DisplayId },
        /// Where the mouse is: [`Outcome::Pointer`].
        20 => FindMouse,
        /// Another scale for monitor `id`, percent (one of `Limits.scales`): set in
        /// place where the PC names feature 22, else made anew at it under the same
        /// number, `Starting` until it runs again (from 0.2.0 step 7.10; an older PC
        /// answers `UNSUPPORTED`). It takes the monitor out of "Auto".
        6 => SetScale { id: DisplayId, scale: u16 },
        /// The scale the main headset chose for monitor `id` in "Auto", percent (one
        /// of `Limits.scales`): set in place, the output and its windows as they are.
        /// Done without a change for a monitor not in Auto; `BAD_ARGUMENT` for a
        /// display of the PC or a window panel (from 0.2.0, to a PC with feature 22;
        /// an older PC answers `UNSUPPORTED`).
        7 => AutoScale { id: DisplayId, scale: u16 },
        /// "Auto" on or off for monitor `id` (from 0.2.0, to a PC with feature 22).
        8 => SetScaleAuto { id: DisplayId, on: bool },
    }
}

wire_struct! {
    /// Where to put a monitor's centre, in hundredths of a degree in the frame of the
    /// arrangement, as a [`crate::state::Spot`] says it: right and up above 0.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Angles {
        pub yaw: i32,
        pub pitch: i32,
    }
}

impl Angles {
    /// Whether the headset can put a monitor there: across within ±180°, up or down
    /// within ±90°, the ranges of a [`crate::state::Spot`] (else it answers
    /// `BAD_ARGUMENT`).
    pub fn in_range(&self) -> bool {
        // `unsigned_abs`: `i32::MIN.abs()` overflows.
        self.yaw.unsigned_abs() <= crate::state::MAX_YAW.unsigned_abs()
            && self.pitch.unsigned_abs() <= crate::state::MAX_PITCH.unsigned_abs()
    }
}

wire_enum! {
    message
    /// What the PC (its tray, and later `prostir ctl` and hotkeys) asks the headset to
    /// do: actions of the headset's menu that make sense from outside.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Command {
        /// Bring everything in front.
        50 => Recenter,
        /// Switch to a profile: its name, or its number from 1 as the headset's menu
        /// lists them; answered once it is in place.
        51 => Profile {
            #[wire(max = MAX_DISPLAY_NAME)]
            name: String,
        },
        53 => Cinema { on: bool },
        /// "Focus" (changes `Prefs`).
        1 => FocusMode { on: bool },
        /// A preset arrangement (a number the headset knows, else `BAD_ARGUMENT`).
        54 => Preset { preset: u8 },
        /// "Line up".
        55 => LineUp,
        /// Show where the mouse is.
        20 => ShowMouse,
        /// Follow the head.
        56 => Follow { on: bool },
        /// "Reset the arrangement".
        57 => ResetArrangement,
        /// "No limits" (changes `Prefs`).
        2 => NoLimits { on: bool },
        /// Gives profile `profile` (its name, or its number from 1) the name `name`; an
        /// empty name gives it back the menu's own ("Profile 2"). The headset's
        /// `Profiles` part shows it before the reply (from 0.2.0 step 7.10; an older
        /// headset answers `UNSUPPORTED`).
        52 => RenameProfile {
            #[wire(max = MAX_DISPLAY_NAME)]
            profile: String,
            #[wire(max = MAX_DISPLAY_NAME)]
            name: String,
        },
        /// "Locked" on or off: the monitors stay where they are, and taking one moves
        /// nothing (from 0.2.0 step 8; an older headset answers `UNSUPPORTED`).
        58 => Lock { on: bool },
        /// "Put it here" from the PC's editor: monitor `id` of the PC asking (`pc` 0) or
        /// of another PC (`pc` as the asking PC's [`crate::state::Scene`] numbers it),
        /// its centre `at`, its `distance` from the eye (mm; with no `width` it keeps
        /// the size it looks), its `width` (mm; the distance kept). None of them: `Done`
        /// with nothing changed. The headset puts it the way a hand does (its limits,
        /// not inside another, sticking to a neighbour), then sends the `Scene` and
        /// answers; where it ended up is in the `Scene`. `UNKNOWN_DISPLAY` for a monitor
        /// it does not have, `BAD_ARGUMENT` for a value out of range (see
        /// [`Angles::in_range`]; a distance or width of 0; a `seen` past the newest
        /// `Scene` sent), `BUSY` while the monitor is in a hand or cinema mode is on,
        /// `STALE` when the monitor was moved in the headset after `Scene` number `seen`
        /// (by a hand, a profile, another PC; not by this PC's commands). A field added
        /// later that changes where it goes (a roll, say) comes, like `preview`, with a
        /// capability, so an older headset never drops it silently. Only to a headset
        /// with feature 80.
        59 => Place {
            pc: u8,
            id: DisplayId,
            seen: u32,
            at: Option<Angles>,
            distance: Option<u32>,
            width: Option<u32>,
            /// While the person still drags it: show it there for now, without saving
            /// it or moving the PC's desktop. True only to a headset that names a
            /// capability for it (none yet); any other headset answers such a `Place`
            /// `UNSUPPORTED` and moves nothing. Missing: false.
            #[wire(late)]
            preview: bool,
        },
        /// The curve of the monitors (see [`crate::state::scene::curve`]; another value
        /// `BAD_ARGUMENT`, a headset that shows no curved monitors `UNSUPPORTED`). Only to
        /// a headset with feature 80.
        60 => Curve { curve: u8 },
        /// The distance of the whole arrangement, mm, within the `Scene`'s `near` and
        /// `far` (else, and for 0, `BAD_ARGUMENT`): everything grows or shrinks about
        /// the eye and looks the same. The headset keeps every monitor within its
        /// limits, cutting the change short where it must, and answers `Done` once the
        /// `Scene` shows what came of it; `BUSY` while a monitor is in a hand or cinema
        /// mode is on. Only to a headset with feature 80.
        61 => Radius { radius: u32 },
    }
}

wire_enum! {
    /// How a request or command went: exactly one for each.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Outcome {
        0 => Done,
        /// The display made for it.
        1 => Added { id: DisplayId },
        /// The displays made or kept for it, in the order asked.
        2 => Ids {
            #[wire(max = MAX_DISPLAYS)]
            ids: Vec<DisplayId>,
        },
        /// Where it was saved on the PC.
        3 => Saved {
            #[wire(max = MAX_PATH)]
            path: String,
        },
        /// Display `id`, the point `u`, `v` across it (0..=65535 from the top left).
        4 => Pointer { id: DisplayId, u: u16, v: u16 },
        /// It did not happen: why, and the detail for a code the reader does not know.
        5 => Failed {
            error: ErrorCode,
            #[wire(max = MAX_DETAIL)]
            detail: String,
        },
    }
}

impl Outcome {
    /// A failure with `detail` cut to fit.
    pub fn failed(error: ErrorCode, detail: &str) -> Self {
        Self::Failed {
            error,
            detail: crate::state::clip(detail, MAX_DETAIL),
        }
    }
}

/// The areas kinds of requests and commands are given out in (see `PROTOCOL.md`,
/// "Numbers"): a new kind takes the next free number of its area.
pub mod area {
    use std::ops::RangeInclusive;
    pub const DISPLAYS: RangeInclusive<u8> = 1..=19;
    pub const INPUT: RangeInclusive<u8> = 20..=39;
    pub const SOUND: RangeInclusive<u8> = 40..=49;
    pub const LAYOUT: RangeInclusive<u8> = 50..=79;
    pub const WINDOWS: RangeInclusive<u8> = 80..=99;
    pub const MULTI_PC: RangeInclusive<u8> = 100..=129;
    pub const DIAGNOSTICS: RangeInclusive<u8> = 130..=149;
}

/// A request or command as read: a kind this build knows, or another one, whose
/// fields were skipped. It runs to the end of its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked<T> {
    Known(T),
    Unknown { kind: u8 },
}

/// The kinds of an envelope ([`Request`], [`Command`]).
pub trait Kinds: Sized {
    fn kind(&self) -> u8;
    fn put_kind_fields(&self, out: &mut Vec<u8>) -> Result<(), WireError>;
    fn get_kind(kind: u8, r: &mut Reader<'_>) -> Result<Option<Self>, WireError>;
}

macro_rules! kinds {
    ($($t:ty),*) => {$(
        impl Kinds for $t {
            fn kind(&self) -> u8 {
                self.wire_tag()
            }
            fn put_kind_fields(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
                self.put_fields(out)
            }
            fn get_kind(kind: u8, r: &mut Reader<'_>) -> Result<Option<Self>, WireError> {
                Self::get_fields(kind, r)
            }
        }
    )*};
}

kinds!(Request, Command);

impl<T: Kinds> Wire for Asked<T> {
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        match self {
            Self::Known(k) => {
                out.push(k.kind());
                k.put_kind_fields(out)
            }
            // Only tests send what nobody knows.
            Self::Unknown { kind } => {
                out.push(*kind);
                Ok(())
            }
        }
    }

    fn get(r: &mut Reader<'_>) -> Result<Self, WireError> {
        let kind = u8::get(r)?;
        match T::get_kind(kind, r)? {
            Some(k) => Ok(Self::Known(k)),
            None => {
                r.rest();
                Ok(Self::Unknown { kind })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{decode, encode};

    #[test]
    fn a_known_kind_reads_back_and_an_unknown_one_is_skipped() {
        let asked = Asked::Known(Request::SetDisplays {
            modes: vec![Mode::new(2560, 1440), Mode::new(5120, 1440)],
            primary: Some(Primary::Index { index: 1 }),
            shown_physical: vec![DisplayId(100)],
        });
        let bytes = encode(&asked).unwrap();
        assert_eq!(bytes[0], 3);
        assert_eq!(decode::<Asked<Request>>(&bytes).unwrap(), asked);
        // A kind from a newer headset, with fields this build cannot read.
        let unknown = [200, 1, 2, 3, 4, 5];
        assert_eq!(
            decode::<Asked<Request>>(&unknown).unwrap(),
            Asked::Unknown { kind: 200 }
        );
        // A known kind read as a value alone stays strict: in a message, the bytes
        // after it are the message's tail (see `tests.rs`).
        let mut longer = bytes;
        longer.push(0);
        assert!(decode::<Asked<Request>>(&longer).is_err());
        let mut r = Reader::new(&longer);
        assert_eq!(Asked::<Request>::get(&mut r).unwrap(), asked);
        assert_eq!(r.remaining(), 1, "left for the tail");
    }

    /// Every kind lies in its area, and a kind nobody has reads as unknown, so its
    /// sender gets `UNSUPPORTED`.
    #[test]
    fn kinds_lie_in_their_areas() {
        let areas = [
            area::DISPLAYS,
            area::INPUT,
            area::SOUND,
            area::LAYOUT,
            area::WINDOWS,
            area::MULTI_PC,
            area::DIAGNOSTICS,
        ];
        for kind in Request::TAGS.iter().chain(Command::TAGS) {
            assert!(areas.iter().any(|a| a.contains(kind)), "kind {kind}");
        }
        for (kind, area) in [
            (Request::FindMouse.kind(), area::INPUT),
            (Request::SetSound { to_headset: true }.kind(), area::SOUND),
            (Request::DetachWindow.kind(), area::WINDOWS),
            (Command::Recenter.kind(), area::LAYOUT),
            (Command::ShowMouse.kind(), area::INPUT),
            (Command::Radius { radius: 1 }.kind(), area::LAYOUT),
        ] {
            assert!(area.contains(&kind), "kind {kind}");
        }
        assert_eq!(
            decode::<Asked<Command>>(&[149, 1]).unwrap(),
            Asked::Unknown { kind: 149 }
        );
    }

    /// `Place` with every set of what it may leave as it is, and with a monitor of
    /// another PC.
    #[test]
    fn place_round_trips_with_every_choice() {
        let at = Angles {
            yaw: -17_999,
            pitch: 9_000,
        };
        assert!(at.in_range());
        assert!(!Angles { yaw: 18_001, ..at }.in_range());
        // The most negative angles, whose `abs()` overflows: out of range.
        assert!(
            !Angles {
                yaw: i32::MIN,
                ..at
            }
            .in_range()
        );
        assert!(
            !Angles {
                pitch: i32::MIN,
                ..at
            }
            .in_range()
        );
        assert!(
            !Angles {
                pitch: -9_001,
                ..at
            }
            .in_range()
        );
        for bits in 0..16u8 {
            let c = Command::Place {
                pc: bits % 3,
                id: DisplayId(u32::from(bits)),
                seen: u32::MAX - u32::from(bits),
                at: (bits & 1 != 0).then_some(at),
                distance: (bits & 2 != 0).then_some(1_250),
                width: (bits & 4 != 0).then_some(600),
                preview: bits & 8 != 0,
            };
            let asked = Asked::Known(c);
            let bytes = encode(&asked).unwrap();
            assert_eq!(bytes[0], 59);
            assert_eq!(decode::<Asked<Command>>(&bytes).unwrap(), asked);
        }
    }

    #[test]
    fn commands_and_outcomes_round_trip() {
        for c in [
            Command::Curve { curve: 2 },
            Command::Radius { radius: 6_000 },
            Command::Recenter,
            Command::Profile {
                name: "Робота".into(),
            },
            Command::NoLimits { on: true },
            Command::Lock { on: true },
            Command::RenameProfile {
                profile: "2".into(),
                name: "Робота".into(),
            },
        ] {
            let asked = Asked::Known(c);
            assert_eq!(
                decode::<Asked<Command>>(&encode(&asked).unwrap()).unwrap(),
                asked
            );
        }
        for o in [
            Outcome::Done,
            Outcome::Added { id: DisplayId(7) },
            Outcome::Ids {
                ids: vec![DisplayId(1), DisplayId(9)],
            },
            Outcome::Saved {
                path: "~/Pictures/a.png".into(),
            },
            Outcome::Pointer {
                id: DisplayId(2),
                u: 0,
                v: 65535,
            },
            Outcome::failed(ErrorCode::LIMIT, "6"),
        ] {
            assert_eq!(decode::<Outcome>(&encode(&o).unwrap()).unwrap(), o);
        }
        // An outcome is strict: a new one comes only with a new kind of request.
        assert!(decode::<Outcome>(&[6]).is_err());
        let long = Outcome::failed(ErrorCode::OTHER, &"ї".repeat(MAX_DETAIL));
        assert!(encode(&long).is_ok(), "a long detail is cut to fit");
    }
}
