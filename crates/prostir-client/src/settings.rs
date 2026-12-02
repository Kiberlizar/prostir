//! Headset-side preferences chosen in the menu, kept between launches.

#![forbid(unsafe_code)]

pub use crate::background::Sky;
use crate::lang::{Lang, Language};
use crate::persist::Kept;

/// The keys of `settings.txt` this version reads, whatever the value: any other key is
/// a newer version's, and its line is kept (see [`Settings::read`]).
const KEYS: [&str; 29] = [
    "preset",
    "curve",
    "focus",
    "cinema",
    "intro",
    "keyboard-window",
    "mic",
    "tab",
    "follow",
    "magnet",
    "drag",
    "move-all",
    "locked",
    "sound-from-screen",
    "clock",
    "date",
    "menu-button",
    "brightness",
    "gaze-mouse",
    "large-menu",
    "left-handed",
    "battery-saver",
    "notifications",
    "no-limits",
    "rest-every",
    "language",
    "pc-language",
    "hands",
    "background",
];

/// Keys of earlier versions that were taken away on purpose: read as no key at all and
/// not written again, where an unknown key is kept. `cinema-screen`: the screen cinema
/// shows is `layout.txt`'s now. A key listed here is never given a new meaning: a file
/// of an older version still has it, and would read the new one as the old.
const RETIRED_KEYS: [&str; 1] = ["cinema-screen"];

/// Whether `value` is one this version reads for `key`: a key whose line says
/// something else (a way a newer version has) is not read, and its line is kept until
/// the key is changed (see [`Settings::read`]).
fn value_is_known(key: &str, value: &str) -> bool {
    let on_off = matches!(value, "on" | "off");
    match key {
        "preset" => matches!(value, "arc" | "wall" | "overhead"),
        "curve" => matches!(value, "flat" | "gentle" | "strong"),
        "background" => matches!(
            value,
            "black"
                | "room"
                | "room-dim"
                | "custom"
                | "panorama"
                | "sky-night"
                | "sky-sunset"
                | "sky-space"
                | "sky-aurora"
        ),
        "hands" => matches!(value, "hidden" | "visible" | "on" | "control"),
        "date" => matches!(value, "like-menu" | "uk" | "en" | "numbers"),
        "drag" => Drag::from_word(value).is_some(),
        "clock" => matches!(value, "12h" | "24h"),
        "intro" => matches!(value, "seen" | "new"),
        "language" => matches!(value, "like-pc" | "like-system") || Lang::new(value).is_some(),
        "pc-language" => value.is_empty() || Lang::from_tag(value).is_some(),
        "tab" => value.trim().parse::<u8>().is_ok(),
        "brightness" => value.trim().parse::<u8>().is_ok(),
        "rest-every" => value.trim().parse::<u16>().is_ok(),
        "focus" | "cinema" | "keyboard-window" | "mic" | "follow" | "magnet" | "move-all"
        | "locked" | "sound-from-screen" | "menu-button" | "gaze-mouse" | "large-menu"
        | "left-handed" | "battery-saver" | "notifications" | "no-limits" => on_off,
        _ => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Around the user: wherever a monitor is put, it turns to face them.
    Arc,
    /// A flat wall: all monitors in one plane, facing the same way, for walking along.
    Wall,
    /// Above the head, for lying down.
    Overhead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    Flat,
    Gentle,
    Strong,
}

impl Curve {
    /// Cylinder radius as a multiple of the monitor's distance from the user; `None` is flat.
    pub fn radius_factor(self) -> Option<f32> {
        match self {
            Curve::Flat => None,
            Curve::Gentle => Some(2.0),
            Curve::Strong => Some(1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    Black,
    /// Passthrough cameras.
    Room,
    /// The room, darker: the monitors stand out more.
    RoomDim,
    /// A built-in panorama.
    Sky(Sky),
    /// The user's own `background.jpg/png`.
    Custom,
}

impl Background {
    /// Shows the room through the cameras.
    pub fn is_room(self) -> bool {
        matches!(self, Background::Room | Background::RoomDim)
    }

    /// How much of the room shows behind the monitors (1: all; less darkens it).
    pub fn room_opacity(self) -> f32 {
        if self == Background::RoomDim {
            0.4
        } else {
            1.0
        }
    }
}

/// How the date on the palm menu is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateStyle {
    /// In the menu's language.
    #[default]
    LikeMenu,
    /// `Ср, 18 лист.`
    Ukrainian,
    /// `Wed, Nov 18`
    English,
    /// `18.11.2026`
    Numbers,
}

/// How a hand moves monitors (the menu's "Drag"; "Locked" is [`Settings::locked`], which
/// leaves the way chosen here to come back to).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Drag {
    /// The monitor taken, and no other.
    #[default]
    One,
    /// The monitor taken; and when it is the main one of a row of monitors stuck
    /// together (see `World::take_group`), the whole row with it.
    Row,
    /// The whole arrangement, as one piece.
    All,
}

impl Drag {
    /// How `settings.txt` writes it.
    fn word(self) -> &'static str {
        match self {
            Drag::One => "one",
            Drag::Row => "row",
            Drag::All => "all",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word {
            "one" => Some(Drag::One),
            "row" => Some(Drag::Row),
            "all" => Some(Drag::All),
            _ => None,
        }
    }
}

/// What tracked hands do in the headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandMode {
    /// Not drawn and not tracked by the app (saves rendering every frame).
    Hidden,
    /// Drawn, e.g. to see them over the keyboard, but they do not click or drag.
    Visible,
    /// Drawn and point, click and drag. Off by default: hands over a keyboard
    /// would otherwise click things while typing.
    Control,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub preset: Preset,
    pub curve: Curve,
    pub background: Background,
    pub hands: HandMode,
    /// Dim the monitors the mouse is not on.
    pub focus: bool,
    /// One big screen further away; the other monitors are hidden.
    pub cinema: bool,
    /// The first-run tips were shown and dismissed.
    pub intro_seen: bool,
    /// A passthrough window onto the real keyboard.
    pub keyboard_window: bool,
    /// The headset microphone may be used by the PC. Decided here, on the headset:
    /// the PC can only ask.
    pub mic: bool,
    /// The menu tab shown last (see `app::tab_code`).
    pub last_tab: u8,
    /// The monitors come along when the user turns or moves away.
    pub follow: bool,
    /// A monitor let go almost against another sticks to it.
    pub magnet: bool,
    /// How a hand moves monitors, when they are not locked.
    pub drag: Drag,
    /// "Locked": the monitors stay where they are, a hand or a controller takes none
    /// (the menu's own arranging, and the PC's, still move them). The way in `drag` is
    /// kept under it, for the PC's "lock off" to come back to.
    pub locked: bool,
    /// Sound placed on the side of the monitor whose window plays it.
    pub sound_from_screen: bool,
    /// The clock in 12-hour time (2:05 PM) rather than 24-hour (14:05).
    pub clock_12h: bool,
    /// How the date is written (see [`DateStyle`]).
    pub date_style: DateStyle,
    /// The round ☰ button under the main monitor.
    pub menu_button: bool,
    /// How bright the monitors are, percent (40 to 100).
    pub brightness: u8,
    /// The mouse goes to the monitor the user looks at (where the PC allows it).
    pub gaze_mouse: bool,
    /// A bigger menu, easier to read and hit.
    pub large_menu: bool,
    /// Left-handed: the wrist menu on the right wrist, touched with the left hand.
    pub left_handed: bool,
    /// The headset display at 72 Hz instead of 90 (the video is 60 frames a second).
    pub battery_saver: bool,
    /// The PC's desktop notifications shown in the headset.
    pub notifications: bool,
    /// "No limits": more monitors and displays than the safe budgets allow (the PC
    /// reads it and puts its own hard limits on top).
    pub no_limits: bool,
    /// Rest reminders: minutes of wearing between them (0: none).
    pub rest_every: u16,
    pub language: Language,
    /// The language of the PC last connected to (for "like the PC" before connecting).
    pub pc_language: Option<Lang>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            preset: Preset::Arc,
            curve: Curve::Flat,
            background: Background::Black,
            hands: HandMode::Visible,
            focus: false,
            cinema: false,
            intro_seen: false,
            keyboard_window: false,
            mic: true,
            last_tab: 0,
            follow: false,
            magnet: true,
            drag: Drag::One,
            locked: false,
            sound_from_screen: false,
            clock_12h: false,
            date_style: DateStyle::LikeMenu,
            menu_button: true,
            brightness: 100,
            gaze_mouse: false,
            large_menu: false,
            left_handed: false,
            battery_saver: false,
            notifications: false,
            no_limits: false,
            rest_every: 0,
            language: Language::LikePc,
            pc_language: None,
        }
    }
}

impl Settings {
    /// Reads `key value` lines; unknown keys are ignored and missing ones default.
    pub fn parse(text: &str) -> Self {
        Self::read(text).0
    }

    /// [`Settings::parse`], and what a newer version's file has that this version does
    /// not read, kept (see [`Kept`]): the lines whose key it does not know, to be
    /// written after its own, except those of keys taken away on purpose; and a line
    /// of a key it knows with a value it does not (`preset dome`: read as the usual
    /// one), which stands in place of the line written for that key until the key is
    /// changed.
    pub fn read(text: &str) -> (Self, Kept) {
        let mut kept = Kept::default();
        // The last line of each known key whose value is not read.
        let mut unread: Vec<(&str, &str)> = Vec::new();
        let mut s = Self::default();
        // How a hand moves monitors: `drag` says it; a file from before it (and one
        // from a newer version whose word is not known here) has `move-all`, which is
        // "all together" when on and one monitor otherwise.
        let (mut drag, mut move_all) = (None, false);
        for line in text.lines() {
            if let Some((key, value)) = line.split_once(' ')
                && KEYS.contains(&key)
            {
                unread.retain(|(k, _)| *k != key);
                if !value_is_known(key, value) {
                    unread.push((key, line));
                }
            }
            match line.split_once(' ') {
                Some(("preset", v)) => {
                    s.preset = match v {
                        "wall" => Preset::Wall,
                        "overhead" => Preset::Overhead,
                        _ => Preset::Arc,
                    }
                }
                Some(("curve", v)) => {
                    s.curve = match v {
                        "gentle" => Curve::Gentle,
                        "strong" => Curve::Strong,
                        _ => Curve::Flat,
                    }
                }
                Some(("focus", v)) => s.focus = v == "on",
                Some(("cinema", v)) => s.cinema = v == "on",
                Some(("intro", v)) => s.intro_seen = v == "seen",
                Some(("keyboard-window", v)) => s.keyboard_window = v == "on",
                Some(("mic", v)) => s.mic = v != "off",
                Some(("tab", v)) => s.last_tab = v.trim().parse().unwrap_or(0),
                Some(("follow", v)) => s.follow = v == "on",
                Some(("magnet", v)) => s.magnet = v != "off",
                Some(("drag", v)) => drag = Drag::from_word(v),
                Some(("move-all", v)) => move_all = v == "on",
                Some(("locked", v)) => s.locked = v == "on",
                Some(("sound-from-screen", v)) => s.sound_from_screen = v == "on",
                Some(("clock", v)) => s.clock_12h = v == "12h",
                Some(("date", v)) => {
                    s.date_style = match v {
                        "uk" => DateStyle::Ukrainian,
                        "en" => DateStyle::English,
                        "numbers" => DateStyle::Numbers,
                        _ => DateStyle::LikeMenu,
                    }
                }
                Some(("menu-button", v)) => s.menu_button = v != "off",
                Some(("brightness", v)) => {
                    s.brightness = v.trim().parse::<u8>().unwrap_or(100).clamp(40, 100);
                }
                Some(("gaze-mouse", v)) => s.gaze_mouse = v == "on",
                Some(("large-menu", v)) => s.large_menu = v == "on",
                Some(("left-handed", v)) => s.left_handed = v == "on",
                Some(("battery-saver", v)) => s.battery_saver = v == "on",
                Some(("notifications", v)) => s.notifications = v == "on",
                Some(("no-limits", v)) => s.no_limits = v == "on",
                Some(("rest-every", v)) => s.rest_every = v.trim().parse().unwrap_or(0),
                Some(("language", v)) => {
                    s.language = match v {
                        "like-pc" => Language::LikePc,
                        "like-system" => Language::LikeSystem,
                        code => Lang::new(code).map_or(Language::LikePc, Language::Fixed),
                    }
                }
                Some(("pc-language", v)) => s.pc_language = Lang::from_tag(v),
                Some(("hands", v)) => {
                    s.hands = match v {
                        "hidden" => HandMode::Hidden,
                        "on" | "control" => HandMode::Control,
                        _ => HandMode::Visible,
                    }
                }
                Some(("background", v)) => {
                    s.background = match v {
                        "room" => Background::Room,
                        "room-dim" => Background::RoomDim,
                        "custom" => Background::Custom,
                        "panorama" | "sky-night" => Background::Sky(Sky::Night),
                        "sky-sunset" => Background::Sky(Sky::Sunset),
                        "sky-space" => Background::Sky(Sky::Space),
                        "sky-aurora" => Background::Sky(Sky::Aurora),
                        _ => Background::Black,
                    }
                }
                _ => {
                    let key = line.split_once(' ').map_or(line, |(key, _)| key);
                    if !line.trim().is_empty()
                        && !KEYS.contains(&key)
                        && !RETIRED_KEYS.contains(&key)
                    {
                        kept.line(line);
                    }
                }
            }
        }
        s.drag = drag.unwrap_or(if move_all { Drag::All } else { Drag::One });
        if !unread.is_empty() {
            let written = s.to_text();
            for (key, original) in unread {
                let line = written
                    .lines()
                    .find(|l| l.split(' ').next() == Some(key))
                    .unwrap_or_default();
                kept.unread(key, line, original);
            }
        }
        (s, kept)
    }

    /// The text of `settings.txt`.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        self.write_text(&mut text);
        text
    }

    /// [`Settings::to_text`] added to `out` (a buffer kept between saves).
    pub fn write_text(&self, out: &mut String) {
        use std::fmt::Write as _;
        let preset = match self.preset {
            Preset::Arc => "arc",
            Preset::Wall => "wall",
            Preset::Overhead => "overhead",
        };
        let curve = match self.curve {
            Curve::Flat => "flat",
            Curve::Gentle => "gentle",
            Curve::Strong => "strong",
        };
        let background = match self.background {
            Background::Black => "black",
            Background::Room => "room",
            Background::RoomDim => "room-dim",
            Background::Custom => "custom",
            Background::Sky(Sky::Night) => "sky-night",
            Background::Sky(Sky::Sunset) => "sky-sunset",
            Background::Sky(Sky::Space) => "sky-space",
            Background::Sky(Sky::Aurora) => "sky-aurora",
        };
        let hands = match self.hands {
            HandMode::Hidden => "hidden",
            HandMode::Visible => "visible",
            HandMode::Control => "control",
        };
        let on = |b: bool| if b { "on" } else { "off" };
        let _ = write!(
            out,
            "preset {preset}\ncurve {curve}\nbackground {background}\nhands {hands}\n\
             focus {}\ncinema {}\nlanguage {}\npc-language {}\nintro {}\nkeyboard-window {}\nmic {}\ntab {}\nfollow {}\n\
             gaze-mouse {}\nlarge-menu {}\nleft-handed {}\nbattery-saver {}\nnotifications {}\nrest-every {}\nmagnet {}\ndrag {}\nmove-all {}\nlocked {}\nsound-from-screen {}\nclock {}\ndate {}\nmenu-button {}\nbrightness {}\nno-limits {}\n",
            on(self.focus),
            on(self.cinema),
            match &self.language {
                Language::LikePc => "like-pc",
                Language::LikeSystem => "like-system",
                Language::Fixed(l) => l.as_str(),
            },
            self.pc_language.as_ref().map_or("", Lang::as_str),
            if self.intro_seen { "seen" } else { "new" },
            on(self.keyboard_window),
            on(self.mic),
            self.last_tab,
            on(self.follow),
            on(self.gaze_mouse),
            on(self.large_menu),
            on(self.left_handed),
            on(self.battery_saver),
            on(self.notifications),
            self.rest_every,
            on(self.magnet),
            self.drag.word(),
            // For a version before `drag`: it has "all together" or one monitor (which
            // carried the row, as Row does here).
            on(self.drag == Drag::All),
            on(self.locked),
            on(self.sound_from_screen),
            if self.clock_12h { "12h" } else { "24h" },
            match self.date_style {
                DateStyle::LikeMenu => "like-menu",
                DateStyle::Ukrainian => "uk",
                DateStyle::English => "en",
                DateStyle::Numbers => "numbers",
            },
            on(self.menu_button),
            self.brightness,
            on(self.no_limits)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let s = Settings {
            preset: Preset::Overhead,
            curve: Curve::Gentle,
            background: Background::Sky(Sky::Aurora),
            hands: HandMode::Control,
            focus: true,
            cinema: true,
            intro_seen: true,
            keyboard_window: true,
            mic: false,
            last_tab: 2,
            follow: true,
            magnet: false,
            drag: Drag::Row,
            locked: true,
            sound_from_screen: true,
            clock_12h: true,
            date_style: DateStyle::Numbers,
            menu_button: false,
            brightness: 60,
            gaze_mouse: true,
            large_menu: true,
            left_handed: true,
            battery_saver: true,
            notifications: true,
            no_limits: true,
            rest_every: 20,
            language: Language::Fixed(Lang::FALLBACK),
            pc_language: Lang::new("uk"),
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
        // Written into a buffer that held a longer text: only the new text is read.
        let mut out = Settings::default().to_text().repeat(2);
        out.clear();
        s.write_text(&mut out);
        assert_eq!(out, s.to_text());
        // Which screen cinema shows is the arrangement's now (`layout.txt`): a line
        // of an older version is passed over.
        let older = format!("cinema-screen 2\n{}", s.to_text());
        assert_eq!(Settings::parse(&older), s);
        assert!(!s.to_text().contains("cinema-screen"));
    }

    /// Keys of a newer version are kept as lines, in their order, to be written after
    /// this version's own (see `persist`); a key of this version's, with or without a
    /// value, is not, nor is one taken away on purpose, which is passed over for good.
    /// What is read is what `parse` reads.
    #[test]
    fn keys_of_a_newer_version_are_kept() {
        let text = "mic off\nlens 2\ncinema-screen 3\nfuture-key a b\n\nbrightness 70\nmic\n\
                    cinema-screen\ntab\n";
        let (s, kept) = Settings::read(text);
        assert!(!s.mic && s.brightness == 70);
        assert_eq!(kept.as_str(), "lens 2\nfuture-key a b\n");
        assert_eq!(Settings::parse(text), s);
        // Written back, once, after the rest, and read again as it was.
        let mut out = s.to_text();
        let mut kept = kept;
        kept.apply(&mut out);
        assert!(
            out.ends_with("no-limits off\nlens 2\nfuture-key a b\n"),
            "{out}"
        );
        let (again, kept_again) = Settings::read(&out);
        assert_eq!((again, kept_again.as_str()), (s, kept.as_str()));
        assert!(Settings::read("").1.is_empty());
    }

    /// A value this version does not read for a key it knows (`preset dome`, a way a newer
    /// version has) is read as the usual one, and its line stands in place of the line
    /// written for that key until the key is changed: then it is the user's, and the old
    /// line does not come back, not even when the key goes back to the usual value. The
    /// other keys are written as always.
    #[test]
    fn a_value_not_read_stays_until_the_key_is_changed() {
        let text = "preset dome\ncurve gentle\nbrightness 70\nlanguage a-very-long-language-code\n\
                    drag circle\nmove-all on\nmic maybe\nclock 12h\n";
        let (s, mut kept) = Settings::read(text);
        assert_eq!(s.preset, Preset::Arc, "the usual one");
        assert_eq!(
            (s.curve, s.brightness, s.clock_12h),
            (Curve::Gentle, 70, true)
        );
        assert_eq!(s.language, Language::LikePc);
        assert_eq!(s.drag, Drag::All, "what the old line says");
        assert!(s.mic);
        assert!(kept.as_str().is_empty(), "no line of an unknown key");
        let write = |s: &Settings, kept: &mut Kept| {
            let mut out = s.to_text();
            kept.apply(&mut out);
            out
        };
        let out = write(&s, &mut kept);
        assert!(
            out.starts_with("preset dome\ncurve gentle\nbackground black\n"),
            "{out}"
        );
        for line in [
            "language a-very-long-language-code",
            "drag circle",
            "mic maybe",
            "clock 12h",
            "move-all on",
        ] {
            assert!(out.contains(&format!("\n{line}\n")), "{line}: {out}");
        }
        for gone in ["preset arc", "language like-pc", "drag all", "mic on"] {
            assert!(!out.contains(gone), "{gone}: {out}");
        }
        // Read again, it is the same, and written again, the same text.
        let (again, mut kept_again) = Settings::read(&out);
        assert_eq!(again, s);
        assert_eq!(write(&again, &mut kept_again), out);
        // Written again from the model, as the saver does it each time: the same.
        assert_eq!(write(&s, &mut kept), out);
        // The preset chosen: the user's line, and the others still stand.
        let wall = Settings {
            preset: Preset::Wall,
            ..s
        };
        let out = write(&wall, &mut kept);
        assert!(out.starts_with("preset wall\ncurve gentle\n"), "{out}");
        assert!(!out.contains("dome") && out.contains("\nmic maybe\n"));
        // Back to the usual one: it is the usual one, not the old line.
        let out = write(&s, &mut kept);
        assert!(
            out.starts_with("preset arc\n") && !out.contains("dome"),
            "{out}"
        );
        // A value that is read is no business of this: nothing is kept for it.
        let (_, kept) =
            Settings::read("preset wall\nhands on\nbackground panorama\nbrightness 150\n");
        assert!(kept.is_empty(), "{kept:?}");
    }

    /// The keys this version writes are the ones it knows (so that none of its own is
    /// ever kept as a newer version's), and none taken away on purpose is among them.
    #[test]
    fn the_keys_written_are_the_keys_known() {
        let text = Settings::default().to_text();
        let mut written: Vec<&str> = text.lines().filter_map(|l| l.split(' ').next()).collect();
        let mut known = KEYS.to_vec();
        written.sort_unstable();
        known.sort_unstable();
        assert_eq!(written, known);
        for key in RETIRED_KEYS {
            assert!(!KEYS.contains(&key), "{key}");
        }
        // Every one reads, and none is kept as a key this version does not know,
        // whatever its value or none.
        for key in KEYS {
            for line in [format!("{key} x\n"), format!("{key}\n")] {
                assert!(Settings::read(&line).1.as_str().is_empty(), "{line:?}");
            }
        }
    }

    /// How a hand moves monitors: one monitor unless chosen otherwise; each way is kept
    /// and read back, with Locked besides; a file from before the four ways (it has
    /// `move-all` and `locked`) is read as before: locked stays locked, all together
    /// stays all together, anything else is one monitor; the new line wins where both
    /// are there, and a word this version does not know leaves the old line to say.
    #[test]
    fn dragging() {
        assert_eq!(Settings::default().drag, Drag::One);
        assert!(!Settings::default().locked);
        for drag in [Drag::One, Drag::Row, Drag::All] {
            for locked in [false, true] {
                let s = Settings {
                    drag,
                    locked,
                    ..Settings::default()
                };
                let text = s.to_text();
                let back = Settings::parse(&text);
                assert_eq!((back.drag, back.locked), (drag, locked), "{text}");
            }
        }
        let read = |lines: &str| {
            let s = Settings::parse(lines);
            (s.drag, s.locked)
        };
        // A file of an earlier version.
        assert_eq!(read(""), (Drag::One, false));
        assert_eq!(read("move-all off\nlocked off\n"), (Drag::One, false));
        assert_eq!(read("move-all on\nlocked off\n"), (Drag::All, false));
        assert_eq!(read("move-all off\nlocked on\n"), (Drag::One, true));
        assert_eq!(read("move-all on\nlocked on\n"), (Drag::All, true));
        // Both: the new line wins.
        assert_eq!(read("move-all on\ndrag row\n"), (Drag::Row, false));
        assert_eq!(read("drag one\nmove-all on\n"), (Drag::One, false));
        // A way of a newer version: what the old line says.
        assert_eq!(read("drag circle\nmove-all on\n"), (Drag::All, false));
        assert_eq!(read("drag circle\n"), (Drag::One, false));
        // What is written holds for a version before it: all together is `move-all on`
        // there, locked is `locked on`, and one monitor and a row are its one monitor.
        for (drag, locked, move_all) in [
            (Drag::One, false, "off"),
            (Drag::Row, false, "off"),
            (Drag::All, false, "on"),
            (Drag::Row, true, "off"),
        ] {
            let text = Settings {
                drag,
                locked,
                ..Settings::default()
            }
            .to_text();
            assert!(text.contains(&format!("\nmove-all {move_all}\n")), "{text}");
            assert!(
                text.contains(&format!("\nlocked {}\n", if locked { "on" } else { "off" })),
                "{text}"
            );
        }
    }

    /// Any language code is kept, and the two "like" choices; what is not a code is
    /// "like the PC", as before.
    #[test]
    fn languages() {
        let read = |v: &str| Settings::parse(&format!("language {v}\n")).language;
        assert_eq!(read("uk"), Language::Fixed(Lang::new("uk").unwrap()));
        assert_eq!(read("pt-BR"), Language::Fixed(Lang::new("pt-BR").unwrap()));
        assert_eq!(read("like-system"), Language::LikeSystem);
        assert_eq!(read("like-pc"), Language::LikePc);
        assert_eq!(read("../../etc"), Language::LikePc);
        for language in [
            Language::LikeSystem,
            Language::Fixed(Lang::new("de").unwrap()),
        ] {
            let s = Settings {
                language,
                ..Settings::default()
            };
            assert_eq!(Settings::parse(&s.to_text()).language, language);
        }
        let pc = Settings::parse("pc-language uk_UA.UTF-8\n").pc_language;
        assert_eq!(pc.map(|l| l.to_string()).as_deref(), Some("uk-UA"));
    }
}
