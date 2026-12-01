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
//!   window of the program appears, or another one becomes full screen, but only while the
//!   chosen one is not full screen itself.
//! - Of several programs that play, the stream that started playing last wins, if its
//!   program has a window. A stream that has only just started takes the direction from
//!   another one only once it has played in two looks in a row, so that a short sound of
//!   notification does not turn it; with nothing chosen before, at once. When it stops,
//!   the direction goes back to the stream before it and to the window it had.

use std::collections::HashMap;

use crate::platform::{AppWindow, OutputKey};

/// A stream that is playing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    /// Its index in PulseAudio (the sink input's): what it is called for as long as it
    /// exists.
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

/// What is known of a stream that plays.
#[derive(Debug)]
struct Stream {
    /// The look at which it was first seen playing, with no break since.
    first_look: u64,
    /// Who plays it, to tell it from another stream that gets the index later.
    pid: u32,
    name: String,
}

/// The window chosen for a program, and what its windows were like at the last look.
#[derive(Debug)]
struct Chosen {
    window: String,
    /// Window id to whether it was full screen.
    seen: HashMap<String, bool>,
}

/// What it remembers between looks. Everything in it is about what plays and what exists
/// at the last look: what is gone is dropped at the next one.
#[derive(Debug, Default)]
pub struct Chooser {
    /// Looks made so far.
    looks: u64,
    /// Streams that played at the last look, by index.
    streams: HashMap<u32, Stream>,
    /// The chosen window of each program that plays and has windows.
    programs: HashMap<Program, Chosen>,
    /// The stream that gave the direction at the last look: its index and the look it
    /// started at (an index that comes back for another stream is not the same stream).
    leader: Option<(u32, u64)>,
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

        // A stream that was not here at the last look started playing now, even where
        // its index is an old one (it was paused, or it is another program's). A stream
        // that was is the same, and keeps the look it started at.
        let before = std::mem::take(&mut self.streams);
        for p in playing {
            let first_look = match before.get(&p.index) {
                Some(old) if old.pid == p.pid && old.name == p.name => old.first_look,
                _ => now,
            };
            let stream = Stream {
                first_look,
                pid: p.pid,
                name: p.name.clone(),
            };
            self.streams.insert(p.index, stream);
        }

        // The streams whose program has a window, with the windows of that program.
        let mut windowed: Vec<(u64, u32, Program)> = Vec::new();
        let mut found: HashMap<Program, Vec<&AppWindow>> = HashMap::new();
        for (&index, stream) in &self.streams {
            let Some((program, own)) = locate(stream.pid, &stream.name, windows, parent) else {
                continue;
            };
            found.entry(program.clone()).or_insert(own);
            windowed.push((stream.first_look, index, program));
        }
        // The one that started last first; of those that started at the same look, the
        // higher index.
        windowed.sort_by_key(|(first_look, index, _)| std::cmp::Reverse((*first_look, *index)));

        // The window of each program that plays, kept or chosen again.
        let before = std::mem::take(&mut self.programs);
        let mut outputs: HashMap<Program, OutputKey> = HashMap::new();
        for (program, own) in &found {
            let Some((window, chosen)) = choose(before.get(program), own) else {
                continue;
            };
            outputs.insert(program.clone(), window.output.clone());
            self.programs.insert(program.clone(), chosen);
        }

        // The stream that gives the direction is the one that started last. One that
        // has played in this look only (a short sound, say) does not take it from the
        // stream that has it, unless nothing had it, or that stream has stopped and no
        // older one is left.
        let leader = match self.leader {
            None => windowed.first(),
            Some(held) => windowed
                .iter()
                .find(|(first_look, index, _)| (*index, *first_look) == held || *first_look < now)
                .or_else(|| windowed.first()),
        };
        self.leader = leader.map(|(first_look, index, _)| (*index, *first_look));
        leader.and_then(|(_, _, program)| outputs.get(program).cloned())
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
        let own: Vec<_> = windows.iter().filter(|w| w.pid == id).collect();
        if !own.is_empty() {
            return Some((Program::Process(id), own));
        }
        process = parent(id).filter(|&p| p > 1);
    }
    // Else a window whose class is the program's name.
    let name = name.to_lowercase();
    if name.is_empty() {
        return None;
    }
    let own: Vec<_> = windows
        .iter()
        .filter(|w| {
            let class = w.class.to_lowercase();
            !class.is_empty() && (class.contains(&name) || name.contains(&class))
        })
        .collect();
    (!own.is_empty()).then_some((Program::Class(name), own))
}

/// The window of a program: the one it had (`was`) while it fits, else the best of its
/// windows `own` (never empty), and what to remember. `None` for no windows.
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
    let seen = own.iter().map(|w| (w.id.clone(), w.fullscreen)).collect();
    let chosen = Chosen {
        window: window.id.clone(),
        seen,
    };
    Some((window, chosen))
}

/// Whether a window of `own` is new since the last look, or has become full screen.
fn stirred(was: &Chosen, own: &[&AppWindow]) -> bool {
    own.iter().any(|w| match was.seen.get(&w.id) {
        None => true,
        Some(&full) => w.fullscreen && !full,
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
        // Alone, it gives nothing.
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
        // It comes again: a new start, so one look is not enough again.
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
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
    fn a_stream_that_plays_again_after_a_pause_started_later_than_a_higher_index() {
        let list = two_programs();
        let mut c = Chooser::default();
        // The video (index 11) plays all along; the call (index 10) is paused and plays
        // again, so it started later even though its index is the lower.
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-1".into()));
        // The call pauses, the video goes on: the video again.
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-2".into()));
        // The call plays again: later than the video by now. Two looks.
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-2".into()));
        assert_eq!(look(&mut c, &[video(), call()], &list), Some("DP-1".into()));
    }

    #[test]
    fn when_the_newer_stream_stops_the_direction_goes_back_to_the_older_one() {
        let list = two_programs();
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call(), video()], &list), Some("DP-2".into()));
        // The video stops: back to the call at once.
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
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
        assert_eq!(look(&mut c, &[call()], &closed), Some("DP-4".into()));
    }

    #[test]
    fn a_stream_that_has_just_begun_waits_even_when_the_leader_has_just_stopped() {
        // Three programs. The video (11) leads; it stops just as a notification (12)
        // begins: the direction goes back to the call, not to the notification.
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
        // The video stops while the notification has just begun: the call, not the
        // notification (it has not played twice in a row).
        assert_eq!(
            look(&mut c, &[call(), note.clone()], &list),
            Some("DP-1".into())
        );
        // The second look of the notification: it is the newest and takes over.
        assert_eq!(look(&mut c, &[call(), note], &list), Some("DP-3".into()));
    }

    #[test]
    fn when_the_leader_stops_and_only_new_streams_remain_the_newest_wins_at_once() {
        let list = two_programs();
        let mut c = Chooser::default();
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
        // The call stops as the video begins: nothing older is left to go back to.
        assert_eq!(look(&mut c, &[video()], &list), Some("DP-2".into()));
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
        assert_eq!(look(&mut c, &[call()], &list), Some("DP-1".into()));
    }

    #[test]
    fn a_stream_index_that_comes_back_for_another_program_is_a_new_stream() {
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
        // The call stops and the sound system gives index 5 to another program. That is
        // a stream that has just begun, and not the call that had the direction: the
        // direction goes back to the video until it has played twice.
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
        assert_eq!((c.streams.len(), c.programs.len()), (2, 2));
        assert!(c.leader.is_some());
        // The video stops.
        let _ = look(&mut c, &[call()], &list);
        assert_eq!((c.streams.len(), c.programs.len()), (1, 1));
        // The call's window goes: its stream plays, but it has no program with a window.
        let _ = look(&mut c, &[call()], &[]);
        assert_eq!((c.streams.len(), c.programs.len()), (1, 0));
        // Nothing plays.
        assert_eq!(look(&mut c, &[], &list), None);
        assert_eq!((c.streams.len(), c.programs.len()), (0, 0));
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
            assert!(c.streams.len() <= 2 && c.programs.len() <= 1);
            if let Some(chosen) = c.programs.values().next() {
                assert!(chosen.seen.len() <= 3);
            }
        }
    }
}
