//! `settings.txt`: the settings, and the lines this version does not know, kept. The
//! rights of each headset are in `headsets.txt` (see `peers`); an `access` line here,
//! of an earlier build, is handed to it.

use super::*;

/// The PC's settings, as the person chose them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Mbit/s per monitor.
    pub bitrate: u32,
    /// The person chose the quality (a `bitrate` line): it then holds for every
    /// monitor. Not chosen, a monitor of 2560x1440 or more streams at
    /// [`USB_LARGE`] over USB.
    pub bitrate_chosen: bool,
    /// The clearer-text encoder preset (VA-API's `target-usage` 4), as chosen: on or
    /// off for every monitor. Not chosen (`None`, written as no line): on for every
    /// monitor, where it keeps text far clearer at the same bitrate; a stream that keeps
    /// dropping frames with it goes to the faster setting (see `Keyframer::slow_down`).
    pub sharp: Option<bool>,
    pub codec: Codec,
    /// Encode on the CPU.
    pub software: bool,
    /// PC sound to the headset.
    pub audio: bool,
    /// The laptop screen in the headset.
    pub mirror: bool,
    /// The answer to "Count this PC among users?" (see `usage`): `count unasked`,
    /// `count yes` or `count no`. Nothing is counted until it is yes.
    pub count: Counting,
    /// Starting with the session, as the person chose it (`autostart on|off`); none
    /// yet before the first start, which turns it on (see `platform::autostart`).
    /// Once kept, an update never changes it.
    pub autostart: Option<bool>,
    /// The settings window's look (`window-theme`, `window-palette`,
    /// `window-language`), written only when not the default.
    pub window: prostir_api::WindowLook,
}

impl Settings {
    /// Whether clearer text shows as on: chosen so, or not chosen (on).
    pub fn clear_text(&self) -> bool {
        self.sharp.unwrap_or(true)
    }

    /// Clearer text chosen `on`: a choice only when it changes what shows, so a
    /// headset that sends what it shows changes nothing.
    pub fn choose_clear_text(&mut self, on: bool) {
        if on != self.clear_text() {
            self.sharp = Some(on);
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            bitrate: 30,
            bitrate_chosen: false,
            sharp: None,
            codec: Codec::H265,
            software: false,
            audio: true,
            mirror: true,
            count: Counting::Unasked,
            autostart: None,
            window: prostir_api::WindowLook::default(),
        }
    }
}

fn on_off(v: bool) -> &'static str {
    if v { "on" } else { "off" }
}

fn counting_name(count: Counting) -> &'static str {
    match count {
        Counting::Yes => "yes",
        Counting::No => "no",
        Counting::Unasked | Counting::Other => "unasked",
    }
}

/// The answer a `count` line holds. `on` and `off` are what earlier builds of 0.2
/// wrote, where counting was on until turned off: `off` was the person's choice and
/// stays no, but `on` was mostly the default nobody chose, so it is no answer.
fn parse_counting(value: &str) -> Option<Counting> {
    match value {
        "yes" => Some(Counting::Yes),
        "no" | "off" => Some(Counting::No),
        "unasked" | "on" => Some(Counting::Unasked),
        _ => None,
    }
}

fn codec_name(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "h264",
        Codec::H265 => "h265",
        Codec::Av1 => "av1",
    }
}

/// A palette's or a language's name: one short word of letters, digits and `-`. The 32
/// is this file's own limit for a name, not a protocol field (the longest language a
/// message carries is `MAX_LANGUAGE`, 35, and a message's is not kept here).
pub fn is_word(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The settings in `text`. Before version 3 clearer text was off by default and
/// `sharp off` was written all the same, so it was mostly the default nobody chose:
/// it is no choice (as `count on` is no answer); `sharp on` was chosen and stays. So
/// is `bitrate 30` before version 4, the default (builds of version 3 still wrote it
/// for everyone); another quality was chosen. From those versions on, a `sharp` or
/// `bitrate` line is a choice and there is none without one. 0.1's `monitors.txt` has
/// no version: as the oldest.
pub(super) fn parse_settings(text: &str) -> (Settings, Kept) {
    let mut s = Settings::default();
    let mut kept = Kept::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let value = value.trim();
        let flag = match value {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        let known = match (key, flag) {
            ("version", _) => value.parse().map(|v| kept.version = v).is_ok(),
            ("bitrate", _) => value
                .parse()
                .map(|v| {
                    s.bitrate = bitrate_in_range(v);
                    s.bitrate_chosen = true;
                })
                .is_ok(),
            ("codec", _) => match value {
                "h264" => Some(Codec::H264),
                "h265" => Some(Codec::H265),
                "av1" => Some(Codec::Av1),
                _ => None,
            }
            .map(|c| s.codec = c)
            .is_some(),
            ("sharp", Some(v)) => {
                s.sharp = Some(v);
                true
            }
            ("software", Some(v)) => {
                s.software = v;
                true
            }
            ("audio", Some(v)) => {
                s.audio = v;
                true
            }
            ("mirror", Some(v)) => {
                s.mirror = v;
                true
            }
            ("count", _) => parse_counting(value).map(|c| s.count = c).is_some(),
            ("autostart", Some(v)) => {
                s.autostart = Some(v);
                true
            }
            ("window-theme", _) => match value {
                "system" => Some(prostir_api::ThemeMode::System),
                "light" => Some(prostir_api::ThemeMode::Light),
                "dark" => Some(prostir_api::ThemeMode::Dark),
                _ => None,
            }
            .map(|theme| s.window.theme = theme)
            .is_some(),
            ("window-palette", _) if is_word(value) => {
                value.clone_into(&mut s.window.palette);
                true
            }
            ("window-language", _) if is_word(value) => {
                s.window.language = Some(value.to_owned());
                true
            }
            // Of an earlier build: for the store to hand to `headsets.txt`.
            ("access", _) => {
                kept.old_access.push(line.to_owned());
                true
            }
            _ => false,
        };
        if !known {
            kept.unknown.push(line.to_owned());
        }
    }
    if kept.version < SHARP_CHOSEN && s.sharp == Some(false) {
        s.sharp = None;
    }
    if kept.version < BITRATE_CHOSEN {
        // The default, written for everyone.
        s.bitrate_chosen &= s.bitrate != Settings::default().bitrate;
    }
    (s, kept)
}

/// The first versions of `settings.txt` whose `sharp` and `bitrate` lines are always a
/// choice.
const SHARP_CHOSEN: u32 = 3;
const BITRATE_CHOSEN: u32 = 4;

pub(super) fn settings_text(s: &Settings, kept: &Kept) -> String {
    let mut text = format!(
        "{}codec {}\nsoftware {}\naudio {}\nmirror {}\ncount {}\n",
        kept.head(),
        codec_name(s.codec),
        on_off(s.software),
        on_off(s.audio),
        on_off(s.mirror),
        counting_name(s.count),
    );
    if s.bitrate_chosen {
        let _ = writeln!(text, "bitrate {}", s.bitrate);
    }
    if let Some(on) = s.sharp {
        let _ = writeln!(text, "sharp {}", on_off(on));
    }
    if let Some(on) = s.autostart {
        let _ = writeln!(text, "autostart {}", on_off(on));
    }
    let window = prostir_api::WindowLook::default();
    if s.window.theme != window.theme {
        let _ = writeln!(text, "window-theme {}", s.window.theme.name());
    }
    if s.window.palette != window.palette {
        let _ = writeln!(text, "window-palette {}", s.window.palette);
    }
    if let Some(language) = &s.window.language {
        let _ = writeln!(text, "window-language {language}");
    }
    text
}
