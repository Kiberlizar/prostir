//! Which window the sound of the PC comes from. Only the choice is here: it takes what
//! the sound system and the desktop said at one look and what it chose before, and calls
//! no `pactl`, no desktop and no clock, so it can be tested with plain values. "Two
//! looks in a row" is a count of looks, not a time.
//!
//! What it chooses is a hint, not knowledge: a stream does not say which window plays
//! it. The rules:
//!
//! - Of the windows of the program that plays, minimised ones are not taken while one is
//!   not minimised, a full screen one comes first, and then the one that is higher in the
//!   list (the list says which that is).
//! - The window stays chosen, by its id, while it exists and is not minimised, and its
//!   program plays. Clicking or raising another window of the program changes nothing,
//!   and a window that moves takes the direction with it. It is chosen again when a new
//!   window of the program appears, or another one becomes full screen (a minimised one
//!   that is restored counts), but only while the chosen one is not full screen itself.
//! - Of several programs that play, the one that started playing last wins, if it has a
//!   window. A program that has only just started takes the direction from another one
//!   only once it has played in two looks in a row, so that a short sound of
//!   notification does not turn it; with nothing chosen before, at once. When it stops,
//!   the direction goes back to the program before it and to the window it had.
//!
//! The unit is the program, not the stream: a browser or a player opens a new stream
//! (with a new index) for each video or track, and a program may play several at once.
//! A program has played since its first look as long as one of its streams plays, and
//! it is not lost by one look without any (the gap between two tracks).

use std::collections::HashMap;

use crate::platform::{AppWindow, OutputKey};

/// A stream that is playing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    /// Its index in PulseAudio (the sink input's). Never reused while the sound system
    /// runs, and a program gets a new one for each track, so it only tells streams of
    /// one look apart.
    pub index: u32,
    /// The process that plays it (0 when not known).
    pub pid: u32,
    /// The program's name.
    pub name: String,
}

/// A program that has windows, as the streams find it. Never compared with the other
/// kind, nor are ids of windows of one program looked for in another's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Program {
    /// The process (or the nearest parent of the stream's process) that has windows.
    Process(u32),
    /// A window class that looks like the stream's program name, lower case.
    Class(String),
}

/// What is known of a program that plays (or played at the look before).
#[derive(Debug)]
struct Known {
    /// The look at which it began to play: one of its streams has played in every look
    /// since, but for gaps of one look.
    first_look: u64,
    /// The look at which one of its streams played last.
    last_seen: u64,
    /// How many looks in a row one of its streams has played (2 is all that counts).
    streak: u8,
    /// The highest index of its streams at that look: of programs that began at the same
    /// look, the one with the higher index goes first.
    index: u32,
    /// The window chosen for it.
    chosen: Chosen,
}

/// The window chosen for a program, and what its windows were like at the last look.
#[derive(Debug)]
struct Chosen {
    window: String,
    /// Window id to whether it was full screen and not minimised.
    seen: HashMap<String, bool>,
}

/// What it remembers between looks. Everything in it is about what plays and what exists
/// at the last look or the one before: what is gone is dropped at the next one.
#[derive(Debug, Default)]
pub struct Chooser {
    /// Looks made so far.
    looks: u64,
    /// The programs that played at the last look, and those that played at the one before
    /// it and not at the last (kept for that one look).
    programs: HashMap<Program, Known>,
    /// The program that gave the direction at the last look.
    leader: Option<Program>,
}

impl Chooser {
    /// One look: the streams that play now, the desktop's windows (topmost, or most
    /// recently used, first) and the parent of a process (`None` where there is none or
    /// it cannot be read). The output the sound comes from, if one can be told.
    pub fn look(
        &mut self,
        playing: &[Playing],
        windows: &[AppWindow],
        parent: &dyn Fn(u32) -> Option<u32>,
    ) -> Option<OutputKey> {
        self.looks += 1;
        let now = self.looks;

        // The programs that play and have a window, with those windows and the highest
        // index of their streams. A program with no window is not here: it never wins
        // and never holds up one that has one.
        let mut active: HashMap<Program, (Vec<&AppWindow>, u32)> = HashMap::new();
        for p in playing {
            if let Some((program, own)) = locate(p.pid, &p.name, windows, parent) {
                let entry = active.entry(program).or_insert((own, p.index));
                entry.1 = entry.1.max(p.index);
            }
        }

        // Each program's window, kept or chosen again. A program that played at the last
        // look and has no stream now is kept for this one look: a player that opens
        // the next track has none for a moment, and that must not change the direction.
        // What `before` still has after this is two looks old or more, and is dropped.
        let mut before = std::mem::take(&mut self.programs);
        let mut outputs: HashMap<Program, OutputKey> = HashMap::new();
        for (program, (own, index)) in &active {
            let old = before.remove(program);
            let Some((window, chosen)) = choose(old.as_ref().map(|k| &k.chosen), own) else {
                continue;
            };
            outputs.insert(program.clone(), window.output.clone());
            let known = match old {
                Some(old) if old.last_seen + 1 == now => Known {
                    streak: old.streak.saturating_add(1).min(2),
                    last_seen: now,
                    index: *index,
                    chosen,
                    ..old
                },
                // New, or back after a gap of one look: it began at the first look it
                // had, but its run of looks in a row starts again.
                old => Known {
                    first_look: old.map_or(now, |k| k.first_look),
                    last_seen: now,
                    streak: 1,
                    index: *index,
                    chosen,
                },
            };
            self.programs.insert(program.clone(), known);
        }
        for (program, old) in before {
            if old.last_seen + 1 != now {
                continue;
            }
            let own = windows_of(&program, windows);
            let Some((window, chosen)) = choose(Some(&old.chosen), &own) else {
                continue;
            };
            outputs.insert(program.clone(), window.output.clone());
            self.programs.insert(program, Known { chosen, ..old });
        }

        // The program that gives the direction is the one that started last. One that
        // has played in this look only (a short sound, say) does not take it from the
        // program that has it, unless nothing had it, or that program has stopped for
        // more than a look and no older one is left. A program that has it and has just
        // none for a look keeps it (the gap between two tracks).
        let mut order: Vec<(u64, u32, &Program, bool)> = self
            .programs
            .iter()
            .filter(|(program, known)| {
                known.last_seen == now || self.leader.as_ref() == Some(*program)
            })
            .map(|(program, known)| (known.first_look, known.index, program, known.streak >= 2))
            .collect();
        order.sort_by_key(|(first_look, index, _, _)| std::cmp::Reverse((*first_look, *index)));
        let leader = match &self.leader {
            None => order.first(),
            Some(held) => order
                .iter()
                .find(|(_, _, program, ready)| *program == held || *ready)
                .or_else(|| order.first()),
        };
        let leader = leader.map(|(_, _, program, _)| (*program).clone());
        let output = leader
            .as_ref()
            .and_then(|program| outputs.get(program).cloned());
        self.leader = leader;
        output
    }
}

/// The program of a stream (by its process or one of its parents, else by its name) and
/// the windows of that program in the order of `windows`, if it has any.
fn locate<'a>(
    pid: u32,
    name: &str,
    windows: &'a [AppWindow],
    parent: &dyn Fn(u32) -> Option<u32>,
) -> Option<(Program, Vec<&'a AppWindow>)> {
    // The process itself or one of its parents (browsers play from a helper process).
    let mut process = (pid > 0).then_some(pid);
    for _ in 0..6 {
        let Some(id) = process else { break };
        let program = Program::Process(id);
        let own = windows_of(&program, windows);
        if !own.is_empty() {
            return Some((program, own));
        }
        process = parent(id).filter(|&p| p > 1);
    }
    // Else a window whose class is the program's name.
    let name = name.to_lowercase();
    if name.is_empty() {
        return None;
    }
    let program = Program::Class(name);
    let own = windows_of(&program, windows);
    (!own.is_empty()).then_some((program, own))
}

/// The windows of a program, in the order of `windows`.
fn windows_of<'a>(program: &Program, windows: &'a [AppWindow]) -> Vec<&'a AppWindow> {
    match program {
        Program::Process(id) => windows.iter().filter(|w| w.pid == *id).collect(),
        Program::Class(name) => windows
            .iter()
            .filter(|w| {
                let class = w.class.to_lowercase();
                !class.is_empty() && (class.contains(name) || name.contains(&class))
            })
            .collect(),
    }
}

/// The window of a program: the one it had (`was`) while it fits, else the best of its
/// windows `own`, and what to remember. `None` for no windows.
fn choose<'a>(was: Option<&Chosen>, own: &[&'a AppWindow]) -> Option<(&'a AppWindow, Chosen)> {
    // Not minimised, then full screen, then the first in the list.
    let best = *own
        .iter()
        .enumerate()
        .min_by_key(|(place, w)| (w.minimised, !w.fullscreen, *place))?
        .1;
    let window = match was {
        Some(was) => {
            let kept = own
                .iter()
                .copied()
                .find(|w| w.id == was.window)
                .filter(|w| !w.minimised);
            match kept {
                // A window that is new, or has become full screen since the last look,
                // makes the choice again, unless the chosen one is full screen itself.
                Some(kept) if kept.fullscreen || !stirred(was, own) => kept,
                _ => best,
            }
        }
        None => best,
    };
    let seen = own.iter().map(|w| (w.id.clone(), shows_full(w))).collect();
    let chosen = Chosen {
        window: window.id.clone(),
        seen,
    };
    Some((window, chosen))
}

/// Whether a window fills its output in view: a minimised one does not, so that it
/// counts as becoming full screen when it is restored.
fn shows_full(w: &AppWindow) -> bool {
    w.fullscreen && !w.minimised
}

/// Whether a window of `own` is new since the last look, or has become full screen.
fn stirred(was: &Chosen, own: &[&AppWindow]) -> bool {
    own.iter().any(|w| match was.seen.get(&w.id) {
        None => true,
        Some(&full) => shows_full(w) && !full,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: &str, pid: u32, class: &str, output: &str) -> AppWindow {
        AppWindow {
            id: id.into(),
            pid,
            class: class.into(),
            output: OutputKey::new(output),
            fullscreen: false,
            minimised: false,
        }
    }

    fn full(mut w: AppWindow) -> AppWindow {
        w.fullscreen = true;
        w
    }

    fn hidden(mut w: AppWindow) -> AppWindow {
        w.minimised = true;
        w
    }

    fn stream(index: u32, pid: u32, name: &str) -> Playing {
        Playing {
            index,
            pid,
            name: name.into(),
        }
    }

    /// Looks with no parents to find, and says the output's name.
    fn look(c: &mut Chooser, streams: &[Playing], windows: &[AppWindow]) -> Option<String> {
        c.look(streams, windows, &|_| None).map(|o| o.to_string())
    }

    /// The same program everywhere: pid 100, "telegram".
    fn telegram(index: u32) -> Playing {
        stream(index, 100, "telegram")
    }

    #[test]
    fn nothing_playing_is_nothing() {
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[], &[window("a", 100, "t", "DP-1")]), None);
    }

    /// The bug that was found: Telegram has a full screen window on one output (on top,
    /// not the active one) and an ordinary one on another. The old rule took the first
    /// of the list that had the process, which here is the ordinary one.
    #[test]
    fn the_full_screen_window_wins_over_the_ordinary_one_first_in_the_list() {
        let list = [
            window("ordinary", 100, "org.telegram", "Virtual-Prostir-2"),
            full(window(
                "fullscreen",
                100,
                "org.telegram",
                "Virtual-Prostir-1",
            )),
        ];
        let mut c = Chooser::default();
        assert_eq!(
            look(&mut c, &[telegram(7)], &list),
            Some("Virtual-Prostir-1".into())
        );
    }

    #[test]
    fn the_bug_as_it_was_seen_on_kde_with_the_stacking_order() {
        // From the top down: the full screen window, then the active ordinary one.
        let list = [
            full(window(
                "fullscreen",
                100,
                "org.telegram",
                "Virtual-Prostir-1",
            )),
            window("ordinary", 100, "org.telegram", "Virtual-Prostir-2"),
        ];
        let mut c = Chooser::default();
        assert_eq!(
            look(&mut c, &[telegram(7)], &list),
            Some("Virtual-Prostir-1".into())
        );
    }

    #[test]
    fn minimised_windows_are_not_taken_while_one_is_not() {
        let list = [
            hidden(full(window("a", 100, "t", "DP-1"))),
            hidden(window("b", 100, "t", "DP-2")),
            window("c", 100, "t", "DP-3"),
        ];
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-3".into()));
        // All minimised: still one, by the same order (full screen first).
        let list = [
            hidden(window("b", 100, "t", "DP-2")),
            hidden(full(window("a", 100, "t", "DP-1"))),
        ];
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
    }

    #[test]
    fn full_screen_first_and_then_the_higher_window() {
        let list = [
            window("top", 100, "t", "DP-1"),
            window("under", 100, "t", "DP-2"),
            full(window("full-under", 100, "t", "DP-3")),
            full(window("full-lower", 100, "t", "DP-4")),
        ];
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-3".into()));
        let mut c = Chooser::default();
        assert_eq!(
            look(&mut c, &[telegram(1)], &list[..2]),
            Some("DP-1".into())
        );
    }

    #[test]
    fn raising_or_focusing_another_window_changes_nothing() {
        let mut list = vec![window("a", 100, "t", "DP-1"), window("b", 100, "t", "DP-2")];
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        // The click raises b: it is first in the list now.
        list.swap(0, 1);
        for _ in 0..3 {
            assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        }
    }

    #[test]
    fn a_moved_window_takes_the_direction_with_it() {
        let mut c = Chooser::default();
        let list = [window("a", 100, "t", "DP-1"), window("b", 100, "t", "DP-2")];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        let list = [window("a", 100, "t", "DP-3"), window("b", 100, "t", "DP-2")];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-3".into()));
    }

    #[test]
    fn a_closed_or_minimised_window_is_chosen_again() {
        let mut c = Chooser::default();
        let list = [window("a", 100, "t", "DP-1"), window("b", 100, "t", "DP-2")];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        // Closed.
        let list = [window("b", 100, "t", "DP-2")];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-2".into()));
        // The window that is chosen is minimised: the other one, and not back to it when
        // it returns.
        let list = [
            hidden(window("b", 100, "t", "DP-2")),
            window("c", 100, "t", "DP-3"),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-3".into()));
        let list = [window("b", 100, "t", "DP-2"), window("c", 100, "t", "DP-3")];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-3".into()));
    }

    #[test]
    fn a_new_window_makes_it_choose_again_unless_the_chosen_one_is_full_screen() {
        let mut c = Chooser::default();
        let list = [window("a", 100, "t", "DP-1")];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        // A new window on top.
        let list = [
            window("new", 100, "t", "DP-2"),
            window("a", 100, "t", "DP-1"),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-2".into()));

        // The chosen one is full screen: it stays.
        let mut c = Chooser::default();
        let list = [full(window("a", 100, "t", "DP-1"))];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        let list = [
            window("new", 100, "t", "DP-2"),
            full(window("a", 100, "t", "DP-1")),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
    }

    #[test]
    fn another_window_becoming_full_screen_makes_it_choose_again() {
        let mut c = Chooser::default();
        let list = [window("a", 100, "t", "DP-1"), window("b", 100, "t", "DP-2")];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        let list = [
            window("a", 100, "t", "DP-1"),
            full(window("b", 100, "t", "DP-2")),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-2".into()));
    }

    #[test]
    fn a_window_that_was_full_screen_already_does_not_make_it_choose_again() {
        let mut c = Chooser::default();
        // Two windows are full screen, the first one is chosen.
        let list = [
            full(window("a", 100, "t", "DP-1")),
            full(window("b", 100, "t", "DP-2")),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        // The chosen one leaves full screen. The other one was full screen at the last
        // look, so it did not become so now: the direction stays.
        let list = [
            window("a", 100, "t", "DP-1"),
            full(window("b", 100, "t", "DP-2")),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
    }

    #[test]
    fn a_window_that_stays_full_screen_does_not_turn_the_direction() {
        let mut c = Chooser::default();
        let list = [
            full(window("a", 100, "t", "DP-1")),
            window("b", 100, "t", "DP-2"),
        ];
        for _ in 0..3 {
            assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        }
    }

    #[test]
    fn a_stream_with_no_window_never_wins_and_never_blocks() {
        let mut c = Chooser::default();
        let list = [window("a", 100, "telegram", "DP-1")];
        let nobody = stream(9, 555, "pipewire-thing");
        // The newer stream has no window: the older one with a window is heard.
        assert_eq!(
            look(&mut c, &[telegram(1), nobody.clone()], &list),
            Some("DP-1".into())
        );
        assert_eq!(
            look(&mut c, &[telegram(1), nobody.clone()], &list),
            Some("DP-1".into())
        );
        // Alone, it gives nothing (after the one look that the direction is kept for).
        assert_eq!(
            look(&mut c, std::slice::from_ref(&nobody), &list),
            Some("DP-1".into())
        );
        assert_eq!(look(&mut c, std::slice::from_ref(&nobody), &list), None);
        // And it does not hold up one that has a window, at once, as nothing was chosen.
        assert_eq!(
            look(&mut c, &[nobody, telegram(1)], &list),
            Some("DP-1".into())
        );
    }

    /// Discord (a call, pid 200) and mpv (a video, pid 300) each with a window.
    fn two_programs() -> [AppWindow; 2] {
        [
            window("mpv-window", 300, "mpv", "DP-2"),
            window("call-window", 200, "discord", "DP-1"),
        ]
    }

    fn call() -> Playing {
        stream(10, 200, "discord")
    }

    fn video() -> Playing {
        stream(11, 300, "mpv")
    }

    #[test]
    fn a_newer_stream_takes_over_after_two_looks_in_a_row() {
        let list = two_programs();
        let mut c = Chooser::default();
        // The call plays alone.
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        // The video starts: not yet.
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        // The second look in a row: now.
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
    }

    #[test]
    fn a_short_sound_does_not_turn_the_direction() {
        let list = two_programs();
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        // One look of a notification, then it is gone.
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        // It comes again: one look is not enough again.
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
    }

    #[test]
    fn a_sound_that_comes_every_other_look_never_turns_the_direction() {
        // The gap that is not held against a program does not make a run of looks.
        let list = two_programs();
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        for _ in 0..6 {
            assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
            assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        }
    }

    #[test]
    fn with_nothing_chosen_before_the_newer_stream_wins_at_once() {
        let list = two_programs();
        let mut c = Chooser::default();
        // Both start at the very first look: the higher index first.
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        // Nothing plays, then both again: the same.
        assert_eq!(look(&mut c, &[], &[]), None);
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-2".into()));
        // A video that plays while the call comes later, when nothing was chosen: at once.
        assert_eq!(look(&mut c, &[], &[]), None);
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[], &[]), None);
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
    }

    #[test]
    fn streams_first_seen_at_one_look_go_by_the_higher_index() {
        let list = two_programs();
        let mut c = Chooser::default();
        // The call's index is the lower one here and the video's the higher one.
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-2".into()));
        let mut c = Chooser::default();
        let later_call = stream(30, 200, "discord");
        assert_eq!(
            look(&mut c, &[video(), later_call], &list),
            Some("DP-1".into())
        );
    }

    #[test]
    fn a_program_that_plays_again_after_a_pause_started_later_than_a_higher_index() {
        let list = two_programs();
        let mut c = Chooser::default();
        // The video (index 11) plays all along; the call (index 10) is paused for two
        // looks and plays again, so it started later even though its index is the lower.
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-1".into()));
        // The call pauses: the direction stays for one look, then the video has it.
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-2".into()));
        // The call plays again: later than the video by now. Two looks.
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-1".into()));
    }

    #[test]
    fn when_the_newer_program_stops_the_direction_goes_back_to_the_older_one() {
        let list = two_programs();
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        // The video has no stream for one look (as between two tracks): it keeps the
        // direction. Longer than that, the direction goes back to the call.
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
    }

    #[test]
    fn a_video_whose_stream_is_replaced_keeps_the_direction() {
        let list = two_programs();
        // A player opens a new stream (a new index) for each track.
        let track = |index| stream(index, 300, "mpv");
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(
            look(&mut c, &[call(), track(11)], &list),
            Some("DP-1".into())
        );
        assert_eq!(
            look(&mut c, &[call(), track(11)], &list),
            Some("DP-2".into())
        );
        // The next track starts as the last one ends, at once and with a look with no
        // stream between two others: at no look does the output change.
        let looks = [
            vec![call(), track(11), track(12)],
            vec![call(), track(12)],
            vec![call(), track(12)],
            vec![call()],
            vec![call(), track(13)],
            vec![call(), track(13)],
            vec![call(), track(14)],
        ];
        for streams in &looks {
            assert_eq!(look(&mut c, streams, &list), Some("DP-2".into()));
        }
    }

    #[test]
    fn a_second_stream_of_the_older_program_does_not_take_the_direction() {
        let list = two_programs();
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        // A sound of the call lasts for four looks, and then another: the call is the
        // older program, and the video that started later keeps the direction.
        let sound = stream(13, 200, "discord");
        let more = stream(14, 200, "discord");
        for streams in [
            vec![call(), sound.clone(), video()],
            vec![call(), sound.clone(), video()],
            vec![call(), sound, video()],
            vec![call(), more.clone(), video()],
            vec![call(), more, video()],
        ] {
            assert_eq!(look(&mut c, &streams, &list), Some("DP-2".into()));
        }
    }

    #[test]
    fn a_program_that_stops_for_longer_than_the_gap_loses_the_direction() {
        let list = two_programs();
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        // Two looks with no stream of the video: it is lost, and when it plays again it
        // is a start like any other.
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
    }

    /// The windows of the call (the first one on `first_on`, if it is there, and one on
    /// DP-4) and of the video.
    fn windows_of_both(first_on: Option<&str>) -> Vec<AppWindow> {
        let mut list: Vec<_> = first_on
            .map(|output| window("c1", 200, "discord", output))
            .into_iter()
            .collect();
        list.push(window("c2", 200, "discord", "DP-4"));
        list.push(window("v", 300, "mpv", "DP-2"));
        list
    }

    /// The call and the video play, the video has the direction from the second look.
    fn video_leads(c: &mut Chooser, list: &[AppWindow]) {
        assert_eq!(look(c, &[call()], list), Some("DP-1".into()));
        assert_eq!(look(c, &[call(), video()], list), Some("DP-1".into()));
        assert_eq!(look(c, &[call(), video()], list), Some("DP-2".into()));
    }

    #[test]
    fn going_back_the_call_has_the_window_it_had_even_if_it_moved() {
        let mut c = Chooser::default();
        video_leads(&mut c, &windows_of_both(Some("DP-1")));
        // The call's window moves while the video leads: the direction follows it when
        // the video stops, and it is not the call's other window.
        let moved = windows_of_both(Some("DP-5"));
        assert_eq!(
            look(&mut c, &[call(), video()], &moved),
            Some("DP-2".into())
        );
        assert_eq!(look(&mut c, &[call()], &moved), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call()], &moved), Some("DP-5".into()));
    }

    #[test]
    fn going_back_a_window_that_is_gone_is_chosen_again() {
        let mut c = Chooser::default();
        video_leads(&mut c, &windows_of_both(Some("DP-1")));
        // The window the call had is closed meanwhile: the rule picks again.
        let closed = windows_of_both(None);
        assert_eq!(
            look(&mut c, &[call(), video()], &closed),
            Some("DP-2".into())
        );
        assert_eq!(look(&mut c, &[call()], &closed), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call()], &closed), Some("DP-4".into()));
    }

    #[test]
    fn a_program_that_has_just_begun_waits_even_when_the_leader_has_just_stopped() {
        // Three programs. The video leads; it stops, and a notification begins just as the
        // direction would leave it: it goes back to the call, not to the notification.
        let list = [
            window("n", 400, "notify", "DP-3"),
            window("v", 300, "mpv", "DP-2"),
            window("c", 200, "discord", "DP-1"),
        ];
        let note = stream(12, 400, "notify");
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-2".into()));
        // The video has been gone for two looks while the notification has just begun:
        // the call, not the notification (it has not played twice in a row).
        assert_eq!(
            look(&mut c, &[call(), note.clone()], &list),
            Some("DP-1".into())
        );
        // The second look of the notification: it is the newest and takes over.
        assert_eq!(look(&mut c, &[call(), note], &list), Some("DP-3".into()));
    }

    #[test]
    fn when_the_leader_has_stopped_and_only_new_programs_remain_the_newest_wins() {
        let list = [
            window("c", 200, "discord", "DP-1"),
            window("v", 300, "mpv", "DP-2"),
            window("k", 400, "kate", "DP-3"),
        ];
        let kate = stream(12, 400, "kate");
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        // The call stops as the video begins: the direction stays for a look.
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-1".into()));
        // Then the video is gone too and a third program has begun: nothing older that
        // has played twice is left to go back to, so it wins at once.
        assert_eq!(look(&mut c, &[kate], &list), Some("DP-3".into()));
    }

    #[test]
    fn a_full_screen_window_that_is_minimised_and_restored_wins_the_direction_back() {
        let mut c = Chooser::default();
        let other = || window("b", 100, "t", "DP-2");
        let list = [full(window("a", 100, "t", "DP-1")), other()];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        // The video is minimised: the other window.
        let list = [hidden(full(window("a", 100, "t", "DP-1"))), other()];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-2".into()));
        // It is restored, in full screen: it became full screen now.
        let list = [full(window("a", 100, "t", "DP-1")), other()];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
    }

    #[test]
    fn the_chosen_full_screen_window_stays_when_a_window_above_it_becomes_full_screen() {
        let mut c = Chooser::default();
        // The chosen window is below the other one in the list.
        let list = [
            window("above", 100, "t", "DP-2"),
            full(window("chosen", 100, "t", "DP-1")),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
        // The one above it becomes full screen: the chosen one is full screen itself, so
        // it stays (without that the first full screen one in the list would win).
        let list = [
            full(window("above", 100, "t", "DP-2")),
            full(window("chosen", 100, "t", "DP-1")),
        ];
        assert_eq!(look(&mut c, &[telegram(1)], &list), Some("DP-1".into()));
    }

    #[test]
    fn programs_are_found_by_a_parent_process_and_by_class() {
        // A browser plays from a helper (pid 501) whose parent (500) has the windows.
        let parents = |p: u32| match p {
            501 => Some(500),
            500 => Some(1),
            _ => None,
        };
        let list = [window("w", 500, "firefox", "DP-1")];
        let mut c = Chooser::default();
        let out = c
            .look(&[stream(1, 501, "firefox")], &list, &parents)
            .map(|o| o.to_string());
        assert_eq!(out, Some("DP-1".into()));
        // A program whose process has no window but whose class is its name.
        let list = [window("s", 900, "Spotify", "DP-2")];
        let mut c = Chooser::default();
        assert_eq!(
            look(&mut c, &[stream(2, 0, "spotify")], &list),
            Some("DP-2".into())
        );
        // A name that is only a piece of the class works as before, either way.
        let list = [window("s", 900, "org.kde.kate", "DP-3")];
        let mut c = Chooser::default();
        assert_eq!(
            look(&mut c, &[stream(2, 0, "kate")], &list),
            Some("DP-3".into())
        );
        // A class that is empty matches nothing.
        let list = [window("e", 900, "", "DP-3")];
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[stream(2, 0, "kate")], &list), None);
    }

    #[test]
    fn an_id_is_never_compared_across_programs() {
        // Two programs whose windows have the very same id (a desktop that numbered
        // them from one each): each one holds its own.
        let list = [
            window("1", 300, "mpv", "DP-2"),
            window("1", 200, "discord", "DP-1"),
        ];
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
    }

    #[test]
    fn a_stream_index_that_comes_back_for_another_program_is_a_new_program() {
        let list = [
            window("v", 300, "mpv", "DP-2"),
            window("c", 200, "discord", "DP-1"),
            window("k", 400, "kate", "DP-3"),
        ];
        let video = stream(4, 300, "mpv");
        let mut c = Chooser::default();
        assert_eq!(
            look(&mut c, std::slice::from_ref(&video), &list),
            Some("DP-2".into())
        );
        // The call (index 5) starts, and leads from its second look.
        let call = stream(5, 200, "discord");
        assert_eq!(
            look(&mut c, &[video.clone(), call.clone()], &list),
            Some("DP-2".into())
        );
        assert_eq!(
            look(&mut c, &[video.clone(), call], &list),
            Some("DP-1".into())
        );
        // The call stops for two looks, and the index 5 comes back for another program:
        // not the call that had the direction, so it waits for its second look.
        assert_eq!(
            look(&mut c, std::slice::from_ref(&video), &list),
            Some("DP-1".into())
        );
        assert_eq!(
            look(&mut c, std::slice::from_ref(&video), &list),
            Some("DP-2".into())
        );
        let other = stream(5, 400, "kate");
        assert_eq!(
            look(&mut c, &[video.clone(), other.clone()], &list),
            Some("DP-2".into())
        );
        assert_eq!(look(&mut c, &[video, other], &list), Some("DP-3".into()));
    }

    #[test]
    fn what_is_gone_is_forgotten() {
        let list = two_programs();
        let mut c = Chooser::default();
        let _ = look(&mut c, &[call(), video()], &list);
        let _ = look(&mut c, &[call(), video()], &list);
        assert_eq!(c.programs.len(), 2);
        assert!(c.leader.is_some());
        // The video stops: it is kept for one look.
        let _ = look(&mut c, &[call()], &list);
        assert_eq!(c.programs.len(), 2);
        let _ = look(&mut c, &[call()], &list);
        assert_eq!(c.programs.len(), 1);
        // The call's window goes: its stream plays, but it has no program with a window.
        let _ = look(&mut c, &[call()], &[]);
        assert_eq!(c.programs.len(), 0);
        assert_eq!(c.leader, None);
        // Nothing plays.
        let _ = look(&mut c, &[call()], &list);
        assert_eq!(look(&mut c, &[], &[]), None);
        assert_eq!(c.programs.len(), 0);
        assert_eq!(c.leader, None);
    }

    #[test]
    fn the_memory_does_not_grow_with_the_streams_and_windows_that_came_and_went() {
        let mut c = Chooser::default();
        for n in 0..500u32 {
            let windows: Vec<_> = (0..3)
                .map(|k| window(&format!("w{n}-{k}"), 1000 + n, "app", "DP-1"))
                .collect();
            let streams = [
                stream(n, 1000 + n, "app"),
                stream(n + 100_000, 1000 + n, "app"),
            ];
            let _ = look(&mut c, &streams, &windows);
            // This program and the one of the look before.
            assert!(c.programs.len() <= 2);
            assert!(
                c.programs
                    .values()
                    .all(|known| known.chosen.seen.len() <= 3)
            );
        }
    }
}
