//! The tray: the icon and what it shows, its commands, and the commands for the
//! headset waiting to go.

use super::*;

/// The tray icon, what it shows, and the commands for the headset waiting to go.
pub(super) struct Control {
    pub(crate) tray: Option<tray::Handle>,
    pub(crate) shown: Option<TrayStatus>,
    /// The settings the tray shows: quality, the text preset, the counter.
    pub(crate) shown_settings: Option<(u32, bool, bool)>,
    /// The battery the tray shows.
    pub(crate) shown_battery: Option<Option<(u8, bool)>>,
    /// Commands for the headset from the tray and the local API, and who waits for
    /// what came of each.
    pub(crate) for_headset: VecDeque<(Asked<Command>, Option<api::Reply>)>,
    /// The name of the headset the tray asks about: may it use the mouse and
    /// keyboard (see `allow_input`).
    pub(crate) input_ask: Option<([u8; 32], String)>,
    /// The pairing code the tray shows.
    pub(crate) shown_code: Option<String>,
}

impl Control {
    /// Commands for the headset with no headset to take them.
    pub(crate) fn no_headset(&mut self, answers: &api::Answers) {
        for (asked, reply) in self.for_headset.drain(..) {
            info!("{asked:?}: no headset is connected");
            if let Some(r) = reply {
                answers.push(
                    r,
                    api::CtlReply::failed(
                        api::ApiError::NotConnected,
                        i18n::t("pc-control-no-headset-is-connected"),
                    ),
                );
            }
        }
    }

    /// Shows the current state and settings in the tray (only what changed): of the
    /// headsets, the one the tray follows (`headset`) and how many others there are.
    pub(crate) fn show(
        &mut self,
        displays: Option<&Displays>,
        store: &Store,
        headset: &TrayLine,
        others: usize,
        pairing: bool,
        desktop_unusable: bool,
    ) {
        let status = TrayStatus {
            no_limits: headset.no_limits,
            mic_denied: headset.mic_denied,
            connected: headset.via,
            others,
            monitors: displays.map_or(0, Displays::monitor_count),
            mirror: displays.is_some_and(Displays::mirror_active),
            paused: displays.is_some_and(|d| !d.streaming()),
            encoding: displays.and_then(Displays::encoding_line),
            pairing,
            desktop_stuck: displays.is_some_and(Displays::desk_stuck),
            usb_large: displays.and_then(Displays::large_mbit),
            desktop_unusable,
            input_ask: self.input_ask.clone(),
        };
        let wanted = store.wanted();
        // The language chosen in the settings window, from now on in the tray and the
        // notices; the menu is built anew in it, which the tray does for any change it
        // is told of.
        if i18n::follow_window(wanted.window.language.as_deref()) {
            self.shown_settings = None;
        }
        if self.shown.as_ref() != Some(&status) {
            tray::set_status(self.tray.as_ref(), status.clone());
            self.shown = Some(status);
        }
        if self.shown_battery != Some(headset.battery) {
            tray::set_battery(self.tray.as_ref(), headset.battery);
            self.shown_battery = Some(headset.battery);
        }
        let counting = wanted.count == prostir_api::Counting::Yes;
        let settings = (wanted.bitrate, wanted.clear_text(), counting);
        if self.shown_settings != Some(settings) {
            tray::set_settings(self.tray.as_ref(), settings.0, settings.1, settings.2);
            self.shown_settings = Some(settings);
        }
    }
}

impl Control {
    /// Shows the pairing code the PC shows now in the tray, or none.
    pub(crate) fn show_code(&mut self, code: Option<String>) {
        if self.shown_code != code {
            tray::set_pairing(self.tray.as_ref(), code.clone());
            self.shown_code = code;
        }
    }
}

impl Brain {
    /// An item of the tray.
    pub(super) fn tray(&mut self, command: TrayCommand) {
        match command {
            TrayCommand::SetBitrate(mbps) => {
                info!("video quality: {mbps} Mbit/s per monitor");
                self.store.set_bitrate(mbps);
            }
            TrayCommand::SetSharp(sharp) => {
                info!("clearer text: {sharp}");
                self.store.change(|s| s.choose_clear_text(sharp));
            }
            // The tray's item answers the question too: checked is a yes.
            TrayCommand::SetCounting(on) => {
                let count = if on {
                    prostir_api::Counting::Yes
                } else {
                    prostir_api::Counting::No
                };
                self.set_counting(count);
            }
            TrayCommand::SetAutostart(on) => self.set_autostart(on),
            TrayCommand::Headset(asked) => {
                self.control.for_headset.push_back((asked, None));
                if self.sessions.is_empty() {
                    self.control.no_headset(&self.answers);
                }
            }
            TrayCommand::ShowSettings => {
                if let Err(e) = local::open_settings() {
                    warn!("{e}");
                }
            }
            TrayCommand::ForgetHeadsets => {
                // None trusted is left: no old secret stays valid.
                self.store.forget_all();
                let keys: Vec<[u8; 32]> = self.sessions.keys().copied().collect();
                self.end_sessions(
                    keys,
                    PcGoodbye::Forgotten,
                    api::Reason::Forgotten,
                    || Ok(()),
                );
                // The person must hear it when it is not on disk yet: until it is, the
                // headsets would be trusted again after a restart.
                if !self.store.headsets_saved() {
                    warn!("forgetting the headsets was not saved yet");
                    platform::dialogs::notify(
                        i18n::t("pc-control-headsets-forgotten-not-saved-title"),
                        i18n::t("pc-control-headsets-forgotten-not-saved"),
                    );
                }
            }
            TrayCommand::PairNewHeadset => {
                self.door.open_pairing(Instant::now(), door::pairing_time());
                info!("pairing a new headset: from the tray");
            }
            TrayCommand::StopPairing => self.door.stop_pairing(),
            TrayCommand::AllowInput(key) => {
                // Only the headset the menu named, and only while it is asked about.
                if self.input_asks.waits(&key) {
                    info!("the person at the PC allows the mouse and keyboard: from the tray");
                    self.set_input(&key, true);
                }
            }
            TrayCommand::Quit => {
                self.quit = true;
                self.quit_asked = true;
            }
        }
        if let Some(d) = self.displays.as_mut() {
            d.apply(&self.store.wanted());
        }
    }
}
