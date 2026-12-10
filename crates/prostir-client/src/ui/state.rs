//! The menu's state: what the app tells the menu to show (`UiState`) and the words around it.

use prostir_proto::Codec;
use prostir_proto::state::{Encoding, ErrorCode, Limits};

use crate::clarity::Dev;
use crate::ids::DisplayKey;
use crate::lang::Texts;
use crate::note::Note;
use crate::platform::store::UpdateHint;
use crate::settings::Settings;
use crate::ui::action::Tab;

/// A change of how the PC encodes, from the menu: `None` leaves a setting as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncodingChange {
    pub bitrate: Option<u16>,
    pub codec: Option<Codec>,
    pub software: Option<bool>,
    pub sharp: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonitorEntry {
    pub id: DisplayKey,
    /// What the user reads for it (see [`display_label`]); never the id.
    pub label: String,
    pub width: u32,
    pub height: u32,
    /// Where it stands around the user, to tell monitors apart.
    pub place: Place,
    /// As seen from where the user sits, in radians: centre (right, up) and half
    /// size, for the map in the menu.
    pub seen: Option<[f32; 4]>,
    /// Its scale, percent (100: one pixel of the picture is one of the desktop).
    pub scale: u16,
    /// How its picture is.
    pub picture: Picture,
}

/// How a monitor's picture is, said under its name in the menu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Picture {
    #[default]
    Shows,
    /// No picture since its video failed; being recovered.
    Recovering,
    /// It cannot be shown, for this reason (in the menu's words).
    NotShown(String),
    /// The PC paused it for a while (its lock screen, a UAC prompt), for this reason
    /// (in the menu's words): nothing is wrong, so it is not drawn as a fault.
    Paused(String),
    /// Its picture is fine, but the compositor takes too few layers to show it with
    /// everything else now (see `layers`).
    NoRoom,
}

/// A display of the PC itself, with its switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalEntry {
    pub id: DisplayKey,
    /// What the person calls it (see `physical::label`).
    pub name: String,
    /// Its connector (`HDMI-A-1`), shown smaller under a name of its own.
    pub connector: Option<String>,
    /// Shown in the headset (as asked, while the PC has not answered yet).
    pub shown: bool,
    /// Connected now: one that is not (a closed laptop's panel) shows nothing, and
    /// counts for no limit.
    pub connected: bool,
}

/// Profiles on one page of the Profiles tab.
pub const PROFILES_PER_PAGE: usize = 10;

/// What the user reads for a display named `name` by the PC: the number the PC's
/// desktop gives its output (`Prostir-3` is monitor 3, as in the PC's display
/// settings), or the PC's own name for a display of the PC (`eDP-1`). Never the
/// display's id, which is the PC's bookkeeping and grows with every monitor made.
pub fn display_label(name: &str) -> String {
    match name.strip_prefix("Prostir-") {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => n.to_owned(),
        _ => name.to_owned(),
    }
}

/// Where a monitor stands, as seen by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    #[default]
    Unknown,
    Left,
    Center,
    Right,
    Above,
    Below,
}

impl Place {
    /// The message that names it; none where it is not known.
    pub(super) fn name(self) -> Option<&'static str> {
        Some(match self {
            Place::Unknown => return None,
            Place::Left => "headset-place-left",
            Place::Center => "headset-place-middle",
            Place::Right => "headset-place-right",
            Place::Above => "headset-place-above",
            Place::Below => "headset-place-below",
        })
    }
}

/// Pairing with a new PC: either show `code` (the PC asks for it) or let the user
/// type the PC's code into `typed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingView {
    pub host: String,
    pub code: Option<String>,
    pub typed: String,
    /// The last attempt's codes did not match.
    pub failed: bool,
    /// Another headset pairs with the PC now: this one dials it again by itself.
    pub busy: bool,
}

/// Why the headset asks whether to pair with a PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferWhy {
    /// A PC this headset has not paired with.
    New,
    /// The last pairing stopped after several wrong codes.
    WrongCodes,
    /// The PC forgot this headset and ended the session.
    Forgotten,
    /// The PC did not take part in pairing (it has no dialog for the code, the code
    /// was not typed there, another headset is pairing): its own words are in the
    /// error line. `pc_shows`: the PC was to show the code.
    PcRefused { pc_shows: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiState {
    pub pairing: Option<PairingView>,
    /// A PC that announces itself but does not accept the connection (a firewall).
    pub unreachable: Option<String>,
    /// A PC to pair with: its name, and why the headset asks.
    pub pair_offer: Option<(String, OfferWhy)>,
    /// Name of the connected PC, `None` while searching.
    pub host: Option<String>,
    /// PCs seen on the network while not connected: (name, address).
    pub found: Vec<(String, String)>,
    /// IP being typed on the keypad.
    pub ip_input: Option<String>,
    /// What the search screen says while no PC answers.
    pub hint: Option<crate::session::Hint>,
    /// The PC's virtual monitors, sorted by id.
    pub monitors: Vec<MonitorEntry>,
    /// The monitor picked on the map (its actions show under it).
    pub selected: Option<DisplayKey>,
    /// The PC's own displays shown, on the map: centre and half size as seen, in
    /// radians, and what they are called.
    pub physical_seen: Vec<([f32; 4], String)>,
    /// The PC's own displays, each with its switch, those connected first.
    pub physical: Vec<PhysicalEntry>,
    /// Which of them the Monitors tab shows, when there are more than fit.
    pub physical_page: u8,
    pub primary: Option<DisplayKey>,
    /// The screen picked for cinema (see `layout::cinema_choice`).
    pub cinema_screen: Option<DisplayKey>,
    /// PC sound goes to the headset.
    pub audio_wanted: bool,
    pub mic_wanted: bool,
    /// Access to the microphone was refused in the system.
    pub mic_denied: bool,
    /// How the PC encodes and what it can encode with (while connected).
    pub pc: Option<Encoding>,
    /// The monitors the PC makes for this headset (while connected).
    pub limits: Option<Limits>,
    /// The streams of every PC together, shown or being added, and the most this
    /// headset shows at once (`Caps::streams_max`).
    pub streams: usize,
    pub streams_max: u8,
    /// The PC makes monitors at another scale (`caps::pc::SCALE`): the menu offers its
    /// scales.
    pub can_scale: bool,
    /// The scale a monitor added gets, percent.
    pub add_scale: u16,
    /// The PC changes scales in place (`caps::pc::SCALE_IN_PLACE`): the menu offers "Auto".
    pub can_auto: bool,
    /// A monitor added is in Auto (else at `add_scale`).
    pub add_auto: bool,
    /// The monitors in Auto.
    pub auto: Vec<DisplayKey>,
    /// Window panels shown (detached PC windows).
    pub windows: Vec<MonitorEntry>,
    /// The PC can move the mouse (for following the gaze).
    pub can_move_mouse: bool,
    /// Names of the PCs this headset is paired with.
    pub paired: Vec<String>,
    /// The headset's battery: percent, charging.
    pub battery: Option<(u8, bool)>,
    /// Local time, `14:05`, and the date, `Ср, 18 лист.`, for the palm menu.
    pub clock: std::sync::Arc<str>,
    pub date: std::sync::Arc<str>,
    /// The paired PC waiting for a second press to be forgotten.
    pub confirm_forget: Option<usize>,
    pub settings: Settings,
    pub room_available: bool,
    pub panorama_available: bool,
    /// The user put a `background.jpg/png` on the headset.
    pub custom_available: bool,
    pub curve_available: bool,
    /// The headset can show a passthrough window onto the keyboard.
    pub keyboard_available: bool,
    /// The headset tracks the person's keyboard: the window settles over it.
    pub keyboard_tracking: bool,
    /// The window lies over the tracked keyboard now.
    pub keyboard_follows: bool,
    /// The headset tracks hands: the choice of what they do shows.
    pub hands_available: bool,
    /// The display rates to choose from, usual and saving the battery, in hertz (none:
    /// the runtime chooses, the choice is hidden).
    pub display_rates: Option<(u16, u16)>,
    /// The display rate now, as the runtime says.
    pub display_rate_now: Option<u16>,
    pub error: Option<String>,
    /// Monitor whose "×" was pressed once and now asks for confirmation.
    pub confirm_remove: Option<DisplayKey>,
    /// A profile whose "Save here" was pressed once (press again to overwrite).
    pub confirm_save: Option<usize>,
    /// "Reset" of the layout was pressed once and now asks for confirmation.
    pub confirm_reset: bool,
    /// A profile whose "×" was pressed once (press again to delete it).
    pub confirm_delete: Option<usize>,
    pub tab: Tab,
    /// The menu's language.
    pub texts: Texts,
    /// The languages there are files for.
    pub languages: std::sync::Arc<[crate::lang::Known]>,
    /// Which eight of them the Language page shows, when there are more than nine.
    pub language_page: u8,
    /// First run: show the tips page instead of the tabs.
    pub intro: bool,
    /// The PC speaks another protocol: (the PC is newer, the PC app's version).
    pub update: Option<(bool, String)>,
    /// Where this build of the headset app is updated (from its store).
    pub update_from: UpdateHint,
    /// The profiles saved, by the names the menu shows (the one given, or "Profile 2").
    pub profiles: Vec<String>,
    /// Which of them the Profiles tab shows (see [`PROFILES_PER_PAGE`]).
    pub profile_page: u8,
    /// The profile last switched to (until something is changed by hand).
    pub active_profile: Option<usize>,
    /// What the menu says under the button pressed last: done, waiting for the PC, or
    /// why it failed (see `note`).
    pub note: Option<Note>,
    /// "For development", in the preview build only (`None`: no such part).
    pub dev: Option<DevView>,
}

/// What "For development" shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevView {
    pub dev: Dev,
    /// The headset's pixels per degree are known: the sizes by them can be chosen.
    pub known: bool,
    /// "Reset" has something to put back.
    pub can_reset: bool,
    /// The line Auto's scale reaches, in hundredths (see `autoscale::LINES`).
    pub auto_line: u8,
    /// "Hands (trial)".
    pub hands: DevHands,
}

/// What "Hands (trial)" shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DevHands {
    pub trial: crate::interaction::trial::Trial,
    /// The seconds of the recording of the input left (`None`: not recording).
    pub recording: Option<u8>,
    /// What reading `feel.txt` came to: found, the numbers changed, the lines not
    /// taken (`None`: not read yet).
    pub feel: Option<(bool, u8, u8)>,
    /// Which of its [`DEV_HANDS_PAGES`] pages is shown (the monitors; how things look
    /// and the input).
    pub page: u8,
}

/// How many pages "Hands (trial)" has.
#[cfg(feature = "preview")]
pub const DEV_HANDS_PAGES: usize = 2;

/// Which control asked the PC for something: its answer is said under the button pressed
/// for it (see `note::Notes::asked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    AddMonitor,
    Remove(DisplayKey),
    MakePrimary(DisplayKey),
    /// A display of the PC itself shown or hidden.
    Physical(DisplayKey),
    /// A monitor's scale.
    Scale(DisplayKey),
    /// A monitor's scale chosen in Auto, not by a button: nothing said in the menu.
    AutoScale(DisplayKey),
    Sound,
    Encoding,
    DetachWindow,
    WindowHere,
    Screenshot,
    FindMouse,
    Profile(usize),
}

/// Why a request failed: the PC's code, or something on this side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Pc(ErrorCode),
    /// Not sent: no connection.
    NotConnected,
    /// The connection broke before the answer.
    Disconnected,
    /// No answer in time.
    TimedOut,
}

impl Failure {
    /// The message the person reads; `None` where only the PC's detail says what
    /// happened.
    pub fn text(self) -> Option<&'static str> {
        Some(match self {
            Self::NotConnected => "headset-failure-not-connected",
            Self::Disconnected => "headset-failure-disconnected",
            Self::TimedOut => "headset-failure-timed-out",
            Self::Pc(code) => match code.known() {
                ErrorCode::UNSUPPORTED => "headset-failure-unsupported",
                ErrorCode::NOT_ALLOWED => "headset-failure-not-allowed",
                ErrorCode::UNKNOWN_DISPLAY => "headset-failure-unknown-display",
                ErrorCode::LIMIT => "headset-failure-limit",
                ErrorCode::BAD_SIZE => "headset-failure-bad-size",
                ErrorCode::LAST_DISPLAY => "headset-failure-last-display",
                ErrorCode::NO_WINDOW => "headset-failure-no-window",
                ErrorCode::DESKTOP => "headset-failure-desktop",
                ErrorCode::ENCODER => "headset-failure-encoder",
                ErrorCode::CAPTURE => "headset-failure-capture",
                ErrorCode::SOUND => "headset-failure-sound",
                ErrorCode::NOT_ON_DISPLAYS => "headset-failure-not-on-displays",
                ErrorCode::NO_SUCH_PROFILE => "headset-failure-no-such-profile",
                ErrorCode::BAD_ARGUMENT => "headset-failure-bad-argument",
                _ => return None,
            },
        })
    }
}
