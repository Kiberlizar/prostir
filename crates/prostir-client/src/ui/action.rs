//! What the menu's buttons do (`Action`), and the pages they switch between (`Tab`, `Section`).

#[cfg(feature = "preview")]
use crate::clarity::{Filter, MonitorSize};
use crate::ids::DisplayKey;
use crate::lang::Language;
use crate::settings::{Background, Curve, Drag, HandMode, Preset};
use crate::ui::state::EncodingChange;

/// Pages of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// Large tiles for what is used every day.
    #[default]
    Quick,
    Monitors,
    /// Every profile: switched to, saved, deleted, a new one.
    Profiles,
    Settings(Section),
}

/// A part of the Settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Look,
    /// Hands, the mouse, menu size and handedness.
    Controls,
    Sound,
    Language,
    Pc,
    /// The PCs this headset is paired with.
    Paired,
    Help,
    /// "For development": in the preview build only (see `UiState::dev`).
    #[cfg(feature = "preview")]
    Dev,
    /// "Hands (trial)", the second part of it.
    #[cfg(feature = "preview")]
    DevHands,
}

impl Tab {
    pub(in crate::ui) fn section(self) -> Option<Section> {
        match self {
            Tab::Settings(s) => Some(s),
            _ => None,
        }
    }

    /// The same top-level tab (any section of Settings counts as Settings).
    pub(in crate::ui) fn same_page(self, other: Tab) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Add {
        width: u32,
        height: u32,
    },
    Remove(DisplayKey),
    MakePrimary(DisplayKey),
    /// Move a monitor left (-1) or right (+1) in the row.
    Move {
        id: DisplayKey,
        delta: i32,
    },
    /// Show (`true`) or hide a display of the PC itself.
    ShowPhysical(DisplayKey, bool),
    /// The scale a monitor added gets, percent.
    AddScale(u16),
    /// A monitor added is in Auto.
    AddAuto,
    /// Another scale for a monitor, percent.
    SetScale(DisplayKey, u16),
    /// A monitor's scale in Auto: chosen by the headset from how large it is shown.
    ScaleAuto(DisplayKey),
    /// "No limits": more monitors and displays than the PC advises.
    NoLimits(bool),
    SetAudio(bool),
    SetMic(bool),
    Preset(Preset),
    Curve(Curve),
    Background(Background),
    Hands(HandMode),
    Focus(bool),
    KeyboardWindow(bool),
    Cinema(bool),
    /// Which monitor (position in the row) cinema mode shows.
    CinemaScreen(DisplayKey),
    ApplyProfile(usize),
    /// Save the setup over profile `n` (second press confirms).
    SaveProfile(usize),
    /// Save the setup as a new profile, at the end of the list.
    NewProfile,
    /// Delete profile `n` (second press confirms).
    DeleteProfile(usize),
    /// Show these profiles on the Profiles tab (see `UiState::profile_page`).
    ProfilePage(u8),
    /// Show these displays of the PC on the Monitors tab (see
    /// `UiState::physical_page`).
    PhysicalPage(u8),
    Tab(Tab),
    /// Lay everything out again in front of the user, where they look now.
    Recenter,
    /// Put the arrangement back as the layout makes it, in front of the user, the
    /// monitors at their standard size (from the menu, the second press confirms).
    ResetArrangement,
    /// The first-run tips were read.
    IntroDone,
    Language(Language),
    /// Show these languages on the Language page (see `UiState::language_page`).
    LanguagePage(u8),
    /// Connect to the n-th PC in `UiState::found`.
    ConnectTo(usize),
    ShowKeypad,
    Key(char),
    Backspace,
    ConnectTyped,
    CancelKeypad,
    /// Disconnect and pick another PC.
    ChangeHost,
    /// Pair the other way round (swap which side shows the code).
    PairOtherWay,
    /// Answer to "Pair with this PC?".
    PairAnswer(bool),
    /// Ask for microphone access again after it was refused.
    AskMic,
    /// Change how the PC encodes.
    SetEncoding(EncodingChange),
    /// Show the first-run tips again.
    ShowTips,
    /// The monitors follow the head.
    Follow(bool),
    /// A monitor let go almost against another sticks to it.
    Magnet(bool),
    /// How a hand moves monitors (and they are not locked then).
    Drag(Drag),
    /// "Locked": the monitors stay where they are, no hand takes one.
    Lock(bool),
    /// Put the PC's active window on a panel of its own.
    DetachWindow,
    /// Move the PC's active window to the monitor in front.
    WindowHere,
    /// Save a picture of the monitor in front on the PC.
    Screenshot,
    /// Close a window panel (its window goes back to the monitors).
    CloseWindow(DisplayKey),
    /// Pick a monitor on the map.
    SelectMonitor(DisplayKey),
    /// What the A button does: take the seams out of the arrangement.
    Tidy,
    /// Open the main menu (from the wrist menu).
    OpenMenu,
    /// Show where the mouse is.
    FindMouse,
    /// The mouse follows the gaze.
    GazeMouse(bool),
    LargeMenu(bool),
    LeftHanded(bool),
    /// 72 Hz display to save battery.
    BatterySaver(bool),
    /// Show the PC's notifications in the headset.
    Notifications(bool),
    /// Rest reminders every so many minutes of wearing (0: none).
    RestEvery(u16),
    /// Forget paired PC number `n` (second press confirms).
    ForgetPc(usize),
    /// Sound comes from the monitor of the window playing it.
    SoundFromScreen(bool),
    /// 12-hour clock.
    Clock12h(bool),
    DateStyle(crate::settings::DateStyle),
    /// Show the round ☰ button under the main monitor.
    MenuButton(bool),
    /// How bright the monitors are, percent.
    Brightness(u8),
    /// The note under a button was pressed: it goes.
    HideNote,
    /// "For development": how large the monitors are made (laid out again at once).
    #[cfg(feature = "preview")]
    DevSize(MonitorSize),
    /// "For development": the monitors back where they stood before another size;
    /// those added in between stay where they were put.
    #[cfg(feature = "preview")]
    DevSizeReset,
    /// "For development": the layers' supersampling and sharpening.
    #[cfg(feature = "preview")]
    DevSuperSampling(Filter),
    #[cfg(feature = "preview")]
    DevSharpening(Filter),
    /// "For development": the numbers next to the monitor looked at.
    #[cfg(feature = "preview")]
    DevMetrics(bool),
    /// "For development": the line Auto's scale reaches, in hundredths.
    #[cfg(feature = "preview")]
    DevAutoLine(u8),
    /// "Hands (trial)": monitors touched and clicked (step 8), how a hand takes one,
    /// how the hands and the effects are drawn.
    #[cfg(feature = "preview")]
    DevMonitors(bool),
    #[cfg(feature = "preview")]
    DevTake(crate::interaction::Take),
    #[cfg(feature = "preview")]
    DevMovement(crate::interaction::trial::Movement),
    #[cfg(feature = "preview")]
    DevHandLook(crate::interaction::trial::HandLook),
    #[cfg(feature = "preview")]
    DevFx(crate::interaction::trial::FxSet),
    /// "Hands (trial)": the hands and controllers drawn as balls and dots even where
    /// the runtime models them (to compare).
    #[cfg(feature = "preview")]
    DevOwnModels(bool),
    /// "Hands (trial)": the input recorded for 30 seconds, into a file.
    #[cfg(feature = "preview")]
    DevRecord,
    /// "Hands (trial)": `feel.txt` read again.
    #[cfg(feature = "preview")]
    DevReadFeel,
    /// "Hands (trial)": show this page of it (see [`DevHands::page`]).
    #[cfg(feature = "preview")]
    DevHandsPage(u8),
    Close,
}

impl Action {
    /// The same control as `other`: the same action, or a switch whose one button
    /// turns it on and off (a tile on the Quick page), which after a press stands for
    /// the other value.
    pub fn same_control(self, other: Action) -> bool {
        use Action::{Cinema, Focus, KeyboardWindow, SetAudio, SetMic};
        self == other
            || matches!(
                (self, other),
                (Focus(_), Focus(_))
                    | (Cinema(_), Cinema(_))
                    | (KeyboardWindow(_), KeyboardWindow(_))
                    | (SetAudio(_), SetAudio(_))
                    | (SetMic(_), SetMic(_))
            )
    }
}
