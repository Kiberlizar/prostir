//! What the headset does for a command from the PC (its tray, later `prostir ctl` and
//! hotkeys): the menu's own actions, so a command does nothing the menu could not. The
//! headset's microphone switch is not among them: only the user changes it, in the
//! headset (the command that once set it is retired: a PC that sends one is answered
//! `UNSUPPORTED`).

#![forbid(unsafe_code)]

use prostir_proto::request::{Asked, Command};
use prostir_proto::state::ErrorCode;

use crate::profiles::{self, Slots};
use crate::settings::Preset;
use crate::ui::Action;

/// What a command comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Does {
    /// What the menu does for it; answered once done.
    Act(Action),
    /// Switch to profile `index`: answered once the PC answered its monitors.
    Profile(usize),
    /// Profile `index` named so (none: by its number again).
    Rename(usize, Option<String>),
    /// Answered with this failure, and nothing changes.
    Fail(ErrorCode, String),
}

/// What to do for `asked`, with `profiles` saved and `menu_name(n)` what the menu
/// calls profile `n` ("Profile 2", for a command that names it so; see
/// `profiles::find`). A kind this app does not know is unsupported.
pub fn what_to_do(
    asked: &Asked<Command>,
    profiles: &Slots,
    menu_name: &dyn Fn(usize) -> String,
) -> Does {
    let Asked::Known(command) = asked else {
        return Does::Fail(ErrorCode::UNSUPPORTED, String::new());
    };
    match command {
        Command::Recenter => Does::Act(Action::Recenter),
        Command::Profile { name } => match profiles::find(profiles, name, menu_name) {
            Some(i) => Does::Profile(i),
            None => Does::Fail(ErrorCode::NO_SUCH_PROFILE, name.clone()),
        },
        // A number names a profile by its place: never a name.
        Command::RenameProfile { name, .. } if profiles::is_number(name) => {
            Does::Fail(ErrorCode::BAD_ARGUMENT, name.clone())
        }
        Command::RenameProfile { profile, name } => {
            match profiles::find(profiles, profile, menu_name) {
                Some(i) => Does::Rename(i, profiles::clean_name(name)),
                None => Does::Fail(ErrorCode::NO_SUCH_PROFILE, profile.clone()),
            }
        }
        Command::Cinema { on } => Does::Act(Action::Cinema(*on)),
        Command::FocusMode { on } => Does::Act(Action::Focus(*on)),
        Command::Preset { preset } => match preset {
            0 => Does::Act(Action::Preset(Preset::Arc)),
            1 => Does::Act(Action::Preset(Preset::Wall)),
            2 => Does::Act(Action::Preset(Preset::Overhead)),
            _ => Does::Fail(ErrorCode::BAD_ARGUMENT, preset.to_string()),
        },
        Command::LineUp => Does::Act(Action::Tidy),
        Command::ResetArrangement => Does::Act(Action::ResetArrangement),
        Command::ShowMouse => Does::Act(Action::FindMouse),
        Command::Follow { on } => Does::Act(Action::Follow(*on)),
        Command::Lock { on } => Does::Act(Action::Lock(*on)),
        Command::NoLimits { on } => Does::Act(Action::NoLimits(*on)),
        // The editor's commands go only to a headset that names feature 80; this one
        // does not yet.
        Command::Place { .. } | Command::Curve { .. } | Command::Radius { .. } => {
            Does::Fail(ErrorCode::UNSUPPORTED, String::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prostir_proto::wire::decode;

    /// Whatever the PC sends, the headset's microphone switch stays as the user left
    /// it: no command of any kind, with any fields, comes to the switch, and the kind
    /// that once set it is unsupported.
    #[test]
    fn the_pc_cannot_turn_the_microphone_on() {
        let bodies: [&[u8]; 4] = [&[], &[0], &[1], &[1, 1]];
        for kind in 0..=u8::MAX {
            for body in bodies {
                let mut bytes = vec![kind];
                bytes.extend_from_slice(body);
                let Ok(asked) = decode::<Asked<Command>>(&bytes) else {
                    continue;
                };
                let does = what_to_do(&asked, &Vec::new(), &menu_name);
                assert!(
                    !matches!(does, Does::Act(Action::SetMic(_) | Action::AskMic)),
                    "kind {kind} {body:?} comes to {does:?}"
                );
            }
        }
        let set_mic = decode::<Asked<Command>>(&[9, 1]).unwrap();
        assert_eq!(set_mic, Asked::Unknown { kind: 9 });
        assert_eq!(
            what_to_do(&set_mic, &Vec::new(), &menu_name),
            Does::Fail(ErrorCode::UNSUPPORTED, String::new())
        );
    }

    /// How a menu in a language of its own calls profile `n`.
    fn menu_name(n: usize) -> String {
        format!("Профайл {n}")
    }

    /// Three profiles, the second named "Робота".
    fn three() -> Slots {
        let p = profiles::Profile {
            name: None,
            auto: Vec::new(),
            monitors: vec![prostir_proto::state::Mode::new(1920, 1080)],
            primary: 0,
            shown: Vec::new(),
            shown_places: Vec::new(),
            places: Vec::new(),
            frame: None,
            rows: Vec::new(),
            extra: Vec::new(),
            tails: std::collections::BTreeMap::new(),
        };
        let mut work = p.clone();
        work.name = Some("Робота".into());
        vec![p.clone(), work, p]
    }

    /// A profile is named by its number from 1 (alone, or with the word a menu calls
    /// it by in any language) or by the name it was given, exactly; renamed so, or by
    /// its number again with an empty name; a number is never a name.
    #[test]
    fn profiles_by_number_or_name() {
        let mut profiles = three();
        let does = |c: Command, p: &Slots| what_to_do(&Asked::Known(c), p, &menu_name);
        for name in [" Робота ", "2", "Profile 2", "Профіль 2", "Профайл 2"] {
            assert_eq!(
                does(Command::Profile { name: name.into() }, &profiles),
                Does::Profile(1),
                "{name}"
            );
        }
        // A typo, another word before the number, another case: none of them.
        for name in ["Робта", "робота", "Monitor 2", "Prfile 2"] {
            assert!(
                matches!(
                    does(Command::Profile { name: name.into() }, &profiles),
                    Does::Fail(ErrorCode::NO_SUCH_PROFILE, _)
                ),
                "{name}"
            );
        }
        // Profile 3 named "1" (as an older build could keep it): "1" is profile 1.
        profiles[2].name = Some("1".into());
        assert_eq!(
            does(Command::Profile { name: "1".into() }, &profiles),
            Does::Profile(0)
        );
        assert!(matches!(
            does(
                Command::RenameProfile {
                    profile: "3".into(),
                    name: " 1 ".into(),
                },
                &profiles
            ),
            Does::Fail(ErrorCode::BAD_ARGUMENT, _)
        ));
        let profiles = three();
        let does = |c: Command| what_to_do(&Asked::Known(c), &profiles, &menu_name);
        assert_eq!(
            does(Command::RenameProfile {
                profile: "3".into(),
                name: " Ігри\n".into(),
            }),
            Does::Rename(2, Some("Ігри".into()))
        );
        assert_eq!(
            does(Command::RenameProfile {
                profile: "Робота".into(),
                name: "  ".into(),
            }),
            Does::Rename(1, None)
        );
        assert!(matches!(
            does(Command::RenameProfile {
                profile: "Кіно".into(),
                name: "x".into(),
            }),
            Does::Fail(ErrorCode::NO_SUCH_PROFILE, _)
        ));
    }

    #[test]
    fn commands_are_the_menus_actions() {
        let profiles = three();
        let does = |c: Command| what_to_do(&Asked::Known(c), &profiles, &menu_name);
        assert_eq!(does(Command::LineUp), Does::Act(Action::Tidy));
        for name in [" 2 ", "Profile 2", "Профіль 2"] {
            assert_eq!(
                does(Command::Profile { name: name.into() }),
                Does::Profile(1),
                "{name}"
            );
        }
        assert!(matches!(
            does(Command::Profile {
                name: "Cinema".into()
            }),
            Does::Fail(ErrorCode::NO_SUCH_PROFILE, _)
        ));
        assert_eq!(
            does(Command::Profile { name: "3".into() }),
            Does::Profile(2)
        );
        assert!(matches!(
            does(Command::Profile { name: "4".into() }),
            Does::Fail(ErrorCode::NO_SUCH_PROFILE, _)
        ));
        assert!(matches!(
            does(Command::Preset { preset: 7 }),
            Does::Fail(ErrorCode::BAD_ARGUMENT, _)
        ));
        assert_eq!(
            does(Command::NoLimits { on: true }),
            Does::Act(Action::NoLimits(true))
        );
        assert_eq!(
            what_to_do(&Asked::Unknown { kind: 200 }, &profiles, &menu_name),
            Does::Fail(ErrorCode::UNSUPPORTED, String::new())
        );
    }
}
