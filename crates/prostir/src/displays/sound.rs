//! Sound and the microphone as the control loop keeps them: what the sound thread is
//! asked for, and what it made.

use super::*;

/// The PC's end of the headset microphone as the sessions' reader threads reach it:
/// a piece goes in as it comes, without the control loop. Only the control loop
/// changes what is in it, and the readers never hold a share of it, so the
/// microphone is always let go where `Displays` lets it go.
#[derive(Default)]
pub struct MicTap(Mutex<Option<Arc<dyn MicWriter>>>);

/// What a piece of the headset's microphone is written into: the PC's end of it. The
/// platform's `MicIn` is the one that counts; a test puts in its own, to see what
/// reaches it.
pub trait MicWriter: Send + Sync {
    fn push(&self, pcm: &[u8]);
}

impl MicWriter for MicIn {
    fn push(&self, pcm: &[u8]) {
        Self::push(self, pcm);
    }
}

impl MicTap {
    /// Plays a piece of the headset's microphone into the PC's end, while there is one.
    pub fn push(&self, pcm: &[u8]) {
        if let Some(mic) = &*self.0.lock().unwrap() {
            mic.push(pcm);
        }
    }

    fn set(&self, mic: Option<Arc<dyn MicWriter>>) {
        let old = std::mem::replace(&mut *self.0.lock().unwrap(), mic);
        drop(old);
    }

    /// A tap with `writer` as the PC's end, for a test.
    #[cfg(test)]
    pub(crate) fn with(writer: Arc<dyn MicWriter>) -> Self {
        Self(Mutex::new(Some(writer)))
    }
}

impl Displays {
    /// The headset's microphone switch (its `UpState`): the PC's end of the microphone
    /// is there while it is on.
    pub fn set_mic(&mut self, on: bool) {
        if on != self.mic_wanted {
            self.mic_wanted = on;
            // Switched on by hand: tried right away.
            self.by_hand += 1;
            self.sync_audio();
        }
    }

    /// A program on the PC records from the headset's microphone, as the sound system
    /// last said.
    pub fn recording(&self) -> bool {
        self.recording && self.mic.is_some()
    }

    /// The sound system said a program began (`on`) or stopped recording from the
    /// headset's microphone: a recording gets its own way in for the headset's sound.
    pub fn set_recording(&mut self, on: bool) {
        if self.mic.is_none() {
            return;
        }
        if on != self.recording {
            info!(
                "{}",
                if on {
                    "a program on the PC records from the headset microphone"
                } else {
                    "no program on the PC records from the headset microphone"
                }
            );
        }
        self.recording = on;
        // The sound thread tells the microphone (that runs `pactl`).
        self.sync_audio();
    }

    /// What the sound thread made or let go of.
    pub fn sound_done(&mut self, done: SoundDone) {
        match done {
            SoundDone::Audio(route, device) => {
                self.audio = (self.streaming && self.settings.audio).then_some((route, device));
            }
            SoundDone::AudioOff => self.audio = None,
            // Taken only while it is still wanted; else this share goes at once, and
            // the thread lets the microphone go once it hears it is not wanted.
            SoundDone::Mic(mic) => {
                if self.streaming && self.mic_wanted {
                    self.mic_tap.set(Some(mic.clone()));
                    self.mic = Some(mic);
                    self.mic_failed = None;
                } else {
                    worker::sound::let_go_of_mic(mic);
                }
            }
            SoundDone::MicFailed(why) => {
                self.mic_tap.set(None);
                self.mic = None;
                self.mic_failed = Some(why);
            }
            // Also when it broke: the sound thread closed it, and this share goes on a
            // thread of its own all the same.
            SoundDone::MicOff => {
                self.mic_tap.set(None);
                if let Some(share) = self.mic.take() {
                    worker::sound::let_go_of_mic(share);
                }
            }
            // As asked: the thread goes only with these displays.
            SoundDone::Gone { panicked: false } => {}
            SoundDone::Gone { panicked: true } => {
                let events = self.sound_to.clone();
                let (router, generation) = (Arc::clone(&self.router), self.generation());
                self.sound_broke(move || {
                    events.map(|events| Sound::start(router, events, generation))
                });
            }
        }
        self.sync_audio();
    }

    /// The sound thread panicked (see `worker::sound::EndSound`): the sound and the
    /// microphone it made went with it, and the thread `start` gives takes its place,
    /// once (none: the displays send no events, in some tests). The second time the
    /// sound and the microphone stay off.
    pub(super) fn sound_broke(&mut self, start: impl FnOnce() -> Option<Sound>) {
        self.audio = None;
        self.mic_tap.set(None);
        if let Some(share) = self.mic.take() {
            worker::sound::let_go_of_mic(share);
        }
        if std::mem::replace(&mut self.sound_restarted, true) {
            log::error!(
                "the sound thread stopped again: no PC sound or microphone in the headset \
                 until Prostir starts again"
            );
        } else {
            warn!("the sound thread stopped: started again");
            if let Some(sound) = start() {
                self.sound = sound;
            }
        }
    }

    /// Where the PC's sound goes, and the headset microphone on the PC.
    pub fn sound_status(&self) -> SoundStatus {
        let mic = match (&self.mic, &self.mic_failed) {
            _ if !(self.streaming && self.mic_wanted) => None,
            (Some(_), _) => Some(MicAvailability::Ready),
            (None, Some(why)) => Some(why.clone()),
            (None, None) => Some(MicAvailability::Failed(
                t("pc-displays-sound-the-microphone-is-not-ready-yet").into(),
            )),
        };
        SoundStatus {
            route: self.audio.as_ref().map(|(route, _)| *route),
            output: self.audio.as_ref().map(|(_, device)| device.clone()),
            mic,
        }
    }

    /// Starts or stops PC sound and microphone to match the wishes and the state, and
    /// the watcher of the sound system with them (it starts first, so it sees them
    /// come).
    pub(super) fn sync_audio(&mut self) {
        let audio = self.streaming && self.settings.audio;
        let mic = self.streaming && self.mic_wanted;
        if (audio || mic)
            && self.sound_events.is_none()
            && let Some(events) = &self.sound_to
        {
            self.sound_events = audio::watch(events.clone(), self.generation());
        }
        if !audio {
            self.audio = None;
        }
        // This share of the microphone goes before the thread is told, so letting it go
        // (`pactl`, `pw-loopback`) happens there; on a thread of its own all the same,
        // should the sound thread have let its share go first.
        if !mic && let Some(share) = self.mic.take() {
            self.mic_tap.set(None);
            worker::sound::let_go_of_mic(share);
        }
        if self.mic.is_none() {
            self.recording = false;
        }
        self.sound.want(SoundWanted {
            audio,
            mic,
            recording: self.recording,
            recheck: self.recheck,
            by_hand: self.by_hand,
        });
        // Kept while sound or the microphone is wanted, even while neither could be
        // made (they are tried again): a watcher that came and went with every try
        // would start `pactl` again and again.
        if !(audio || mic) {
            self.sound_events = None;
        }
        let status = self.sound_status();
        if self.sound_logged.as_ref() != Some(&status) {
            info!("sound: {status}");
            self.sound_logged = Some(status);
        }
    }

    /// The thread following the sound system of the displays `generation` ended (see
    /// `platform::sound_events`): one of these that ended on its own (a panic) is
    /// started again once, at once if sound or the microphone is wanted. Not a second
    /// time: that watcher is kept, ended, until sound and the microphone are off (the
    /// headset taken off, say), and the next time they are on a new one starts. The
    /// end of an earlier displays' watcher is no news of this one's.
    pub fn sound_watch_ended(&mut self, generation: u64, asked: bool) {
        if asked || generation != self.generation() {
            return;
        }
        if std::mem::replace(&mut self.sound_watch_restarted, true) {
            log::error!(
                "the sound system is no longer followed: the headset's volume and \
                 recordings from its microphone are not seen until the headset is taken \
                 off and put on again"
            );
            return;
        }
        warn!("the sound system's watcher stopped: started again");
        self.sound_events = None;
        self.sync_audio();
    }

    /// Where the sessions' readers put the headset's microphone.
    pub fn mic_tap(&self) -> Arc<MicTap> {
        self.mic_tap.clone()
    }
}
