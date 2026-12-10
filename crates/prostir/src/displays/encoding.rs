//! How the screens encode: the codec for the headsets there are, whether the pictures
//! carry the mouse pointer, how many frames each stream gets, displays too big for a
//! headset, and encoders that failed or did not open.

use super::*;
use crate::events::SessionId;

/// Nothing streamed for this long (every screen failed, and none came back while
/// each was tried again): the sessions end (see [`Displays::healthy`]). Long enough
/// for the desktop to come back from a restart of its own or of the graphics card.
pub(super) const NOTHING_STREAMS: Duration = Duration::from_secs(30);

impl Displays {
    /// Monitor `id` is tried again (after a failure): `Starting` until the worker
    /// says what came of it.
    pub(super) fn try_again(&mut self, id: ScreenId) {
        if let Some(s) = self.screens.get_mut(&id) {
            s.attempt += 1;
            s.retry_at = None;
            s.state = ScreenState::Starting;
        }
    }

    /// Tries again each monitor that failed once its pause is over (see
    /// `screen::retry_pause`); the others go on meanwhile. Whether one was.
    pub(super) fn retry_due(&mut self, now: Instant) -> bool {
        let due: Vec<ScreenId> = self
            .monitors()
            .filter(|s| matches!(s.state, ScreenState::Failed { .. }))
            .filter(|s| s.retry_at.is_some_and(|t| t <= now))
            .filter(|s| !self.too_big.contains_key(&s.id))
            .map(|s| s.id)
            .collect();
        for id in &due {
            if let Some(s) = self.screens.get(id) {
                info!(
                    "{}: trying it again (failure {} in a row)",
                    s.name(),
                    s.failures
                );
            }
            self.try_again(*id);
        }
        !due.is_empty()
    }

    /// Displays too big for the last headset or codec are tried again where they fit
    /// the headset and codec now; the others stay failed, without a start that would
    /// only fail again.
    pub(super) fn retry_too_big(&mut self) {
        let codec = self.cfg.codec;
        let fit: Vec<ScreenId> = self
            .too_big
            .iter()
            .filter(|(_, (size, _))| self.fits.fits(codec, *size))
            .map(|(id, _)| *id)
            .collect();
        for id in fit {
            self.too_big.remove(&id);
            if self.is_physical(id) {
                // Shown again once the PC's displays are looked at.
                if let Some(s) = self.screens.get_mut(&id) {
                    s.state = ScreenState::Starting;
                }
                self.desk.ask(Job::LookPhysical);
            } else {
                self.try_again(id);
            }
        }
    }

    /// Tries again the monitors that could not start; those that still cannot stay
    /// `Failed` in the list the headset gets.
    pub(super) fn retry_failed(&mut self) {
        let failed: Vec<ScreenId> = self
            .monitors()
            .filter(|s| matches!(s.state, ScreenState::Failed { .. }))
            .filter(|s| !self.too_big.contains_key(&s.id))
            .map(|s| s.id)
            .collect();
        for id in failed {
            // Tried at once, and counted from the first pause again.
            if let Some(s) = self.screens.get_mut(&id) {
                s.failures = 0;
            }
            self.try_again(id);
        }
    }

    /// How each screen that streams encodes, and what to say of it when it is not the
    /// best this PC has for it (see `encoder::note`): for the tray and the local API.
    pub fn encoding_report(&self) -> Vec<OutputEncoding> {
        self.screens
            .values()
            .filter_map(|s| {
                let e = s.encoding.as_ref()?;
                Some(OutputEncoding {
                    id: s.id,
                    name: s.name(),
                    encoder: e.encoder,
                    codec: e.codec,
                    hardware: e.hardware,
                    copies: e.copies,
                    note: e.note.clone(),
                    slowed: self.router.slowed(s.id),
                    stats: self
                        .reports
                        .measured(s.id, self.router.stream_started(s.id)),
                })
            })
            .collect()
    }

    /// The tray's line about encoding, when a display is not on the best encoder for it
    /// or encodes on the CPU: the first such, and how many more.
    pub fn encoding_line(&self) -> Option<String> {
        let noted: Vec<OutputEncoding> = self
            .encoding_report()
            .into_iter()
            .filter(|o| o.note.is_some())
            .collect();
        let first = noted.first()?;
        let mut line = format!("{}: {}", first.name, first.note.as_deref().unwrap_or(""));
        if noted.len() > 1 {
            let more = crate::i18n::f(
                "pc-displays-encoding-more",
                &[("n", (noted.len() - 1).into())],
            );
            let _ = write!(line, " {more}");
        }
        Some(state::clip(&line, 120))
    }

    /// The headset of `session`, which decodes what `caps` says, came (attached to the
    /// router just before): the streams larger than every headset with a session
    /// decodes now stand failed, before the headset hears of them.
    pub fn fits_attach(&mut self, session: SessionId, caps: &state::HeadsetCaps) {
        self.fits.attach(session, caps.clone());
        self.too_big_now();
    }

    /// The session of `session` ended: a stream only its headset decoded is now larger
    /// than every headset left decodes, and stands failed.
    pub fn fits_detach(&mut self, session: SessionId) {
        self.fits.detach(session);
        self.too_big_now();
    }

    /// Stops every stream larger than every headset with a session decodes now (see
    /// [`Displays::too_big`]).
    fn too_big_now(&mut self) {
        let streams = self.router.stream_formats();
        for id in self.fits.too_big_of(&streams) {
            self.too_big(id);
        }
    }

    /// Stops stream `id` if it is larger than every headset with a session decodes
    /// (looked at as its encoder says its size, `Event::StreamSized`, and as headsets
    /// come and go, see `crate::too_big`): a monitor or a display of the PC stands
    /// `Failed` with `BAD_SIZE` and why, and is tried again with the next headset or
    /// codec; a window panel closes, its window back where it was, and the headsets
    /// hear why. One that some headset decodes goes on for it, failed only for the
    /// others (see `displays_part`).
    pub fn too_big(&mut self, id: ScreenId) {
        // Its size as the stream goes now: it may have started over since, in another
        // size or codec, or have no size yet.
        let Some(((w, h), codec)) = self.router.stream_format(id) else {
            return;
        };
        if !self.fits.too_big_for_all(codec, (w, h)) {
            return;
        }
        let Some(s) = self.screens.get(&id) else {
            return;
        };
        let why = too_big_why((w, h), codec);
        warn!("{}: {why}", s.name());
        if s.is_window() {
            // Said with no display: its name says which.
            let named = format!("{}: {why}", s.name());
            self.close_window_panel(id);
            self.router.send_all(&HostMsg::Problem {
                error: state::ErrorCode::BAD_SIZE,
                detail: state::clip(&named, state::MAX_DETAIL),
                display: None,
            });
            return;
        }
        if s.is_physical() {
            self.stop_physical(id);
        }
        if let Some(s) = self.screens.get_mut(&id) {
            s.encoding = None;
            s.state = ScreenState::Failed {
                error: state::ErrorCode::BAD_SIZE,
                why,
            };
        }
        self.too_big.insert(id, ((w, h), codec));
    }

    /// Whether display `id` waits for a headset or codec it fits.
    pub(super) fn is_too_big(&self, id: ScreenId) -> bool {
        self.too_big.contains_key(&id)
    }

    /// The first display streaming now that `headset` would not decode in `codec`:
    /// its size.
    /// Streams that encode in `codec` already (a codec switch fitted down for another
    /// headset, or kept because the one asked for did not start) stay as they are, so
    /// they are left out.
    pub fn too_big_for(&self, codec: Codec, headset: &state::HeadsetCaps) -> Option<(u32, u32)> {
        self.screens
            .values()
            .filter(|s| s.encoding.as_ref().is_some_and(|e| e.codec != codec))
            .filter_map(|s| {
                self.router
                    .stream_size(s.id)
                    .or_else(|| s.kind.spec().map(|m| (m.width, m.height)))
            })
            .find(|&(w, h)| !headset.fits(codec, w, h))
    }

    /// The codec the streams are in now.
    pub fn codec(&self) -> Codec {
        self.cfg.codec
    }

    /// What the encoders make now: the codec, and whether on the CPU.
    pub fn encoding_now(&self) -> (Codec, bool) {
        (self.cfg.codec, self.cfg.backend == Backend::X264)
    }

    /// The streams go in a codec every headset with a session (`headsets`) decodes:
    /// one in a codec some headset does not decode (a choice saved with another
    /// headset) starts over in H.264, which every headset decodes. The choice stays
    /// saved, and the streams go back to it once every headset decodes it again.
    ///
    /// The rows go bottom first when every one of them asks for that
    /// (`caps::headset::ROWS_UP`: its compositor shows them the other way round).
    pub fn fit_codec(&mut self, headsets: &[state::HeadsetCaps]) {
        if headsets.is_empty() {
            return;
        }
        let rows_up = Self::rows_up_for(headsets);
        if rows_up != self.cfg.rows_up {
            info!(
                "the rows of the pictures go {} first",
                if rows_up { "bottom" } else { "top" }
            );
            self.cfg.rows_up = rows_up;
        }
        // The one chosen where it was put aside for a headset, else what encodes now.
        let base = if self.fitted_down {
            (self.settings.codec, self.settings.software)
        } else {
            self.encoding_now()
        };
        if let Err(e) = self.encode_for(base.0, base.1, headsets) {
            warn!("{e:#}");
        }
    }

    /// Whether the rows go bottom first for the headsets with a session (`headsets`,
    /// not none): only when every one of them asks for that (`caps::headset::ROWS_UP`;
    /// one picture goes to all of them).
    pub fn rows_up_for(headsets: &[state::HeadsetCaps]) -> bool {
        !headsets.is_empty()
            && headsets
                .iter()
                .all(|h| h.has(state::caps::headset::ROWS_UP))
    }

    /// The headsets with a session are `headsets` now (one is about to be attached to
    /// the router, or one left), or the desktop said whether it tells the pointer: the
    /// pointer goes apart from the pictures while the desktop tells it and every one of
    /// them draws it ([`crate::cursor::apart_for`]), else into the pictures, and the
    /// router hears so. Without a headset nothing changes: one that loses its
    /// connection for a moment and comes back starts no encoder over.
    pub fn cursor_follow<'a>(
        &mut self,
        headsets: impl IntoIterator<Item = &'a state::HeadsetCaps>,
    ) {
        let mut headsets = headsets.into_iter().peekable();
        if headsets.peek().is_none() {
            return;
        }
        let apart = self.tells_cursor() && crate::cursor::apart_for(headsets);
        if apart == self.cursor_apart {
            return;
        }
        self.cursor_apart = apart;
        info!(
            "the mouse pointer {}",
            if apart {
                "goes apart from the pictures"
            } else {
                "goes into the pictures"
            }
        );
        self.router.set_cursor_apart(apart);
    }

    /// How many frames each stream gets is decided anew at the time now
    /// ([`Priority::levels`]), and the router sets every encoder's gate to it. Called
    /// on every change below, and by [`Displays::levels_in_time`].
    pub fn levels_follow(&mut self) {
        let now = Instant::now();
        let levels = self.priority.levels(now);
        self.router.set_levels(levels);
        self.levels_next = self.priority.due(now);
    }

    /// On a pass of the control loop: a stream the gaze left gets fewer frames
    /// [`crate::priority::HOLD`] later (see [`Displays::levels_due`]). Only then are
    /// the levels decided anew; nothing else changes them between the calls above.
    pub fn levels_in_time(&mut self) {
        if self.levels_next.is_some_and(|at| at <= Instant::now()) {
            self.levels_follow();
        }
    }

    /// When a stream next gets fewer frames by itself: the control loop wakes then.
    pub fn levels_due(&self) -> Option<Instant> {
        self.priority.due(Instant::now())
    }

    /// The headset of `session`, which can do what `caps` says, came, on the head
    /// (`worn`) or not: until it says where it looks, every stream gets every frame.
    pub fn levels_attach(&mut self, session: SessionId, caps: &state::HeadsetCaps, worn: bool) {
        let tells = caps.has(state::caps::headset::GAZE);
        self.priority.attach(session, worn, tells);
        self.levels_follow();
    }

    /// The session of `session` ended: its headset counts for nothing.
    pub fn levels_detach(&mut self, session: SessionId) {
        self.priority.detach(session);
        self.levels_follow();
    }

    /// The headset of `session` is on the head, or not (it counts for nothing, and
    /// where it looked is forgotten), and "Focus" is on in it, or not.
    pub fn levels_headset(&mut self, session: SessionId, worn: bool, focus: bool) {
        self.priority.set_worn(session, worn);
        self.priority.set_focus(session, focus);
        self.levels_follow();
    }

    /// The headset of `session` looks at display `at` (none: at none of this PC's):
    /// a stream looked at gets every frame at once, one the gaze left keeps them for
    /// [`crate::priority::HOLD`].
    pub fn levels_gaze(&mut self, session: SessionId, at: Option<ScreenId>) {
        self.priority.gaze(session, at, Instant::now());
        self.levels_follow();
    }

    /// The PC's active monitor is display `at` (none: none of them): that one gets
    /// every frame.
    pub fn levels_active(&mut self, at: Option<ScreenId>) {
        self.priority.set_active(at);
        self.levels_follow();
    }

    /// The codec the streams go in when `codec` is chosen and the headsets with a
    /// session are `headsets`: it, where every one of them decodes it, else H.264.
    pub fn codec_for(codec: Codec, headsets: &[state::HeadsetCaps]) -> Codec {
        if codec == Codec::H264 || headsets.iter().all(|h| h.decodes(codec)) {
            codec
        } else {
            Codec::H264
        }
    }

    /// Encodes `codec` (on the CPU with `software`) as far as `headsets` decode it
    /// (see [`Displays::codec_for`]), with one switch at most; the choice stays
    /// `codec`, and the streams go back to it once every headset decodes it.
    pub fn encode_for(
        &mut self,
        codec: Codec,
        software: bool,
        headsets: &[state::HeadsetCaps],
    ) -> Result<()> {
        let fits = Self::codec_for(codec, headsets);
        let now = self.encoding_now().0;
        if fits != codec && now != fits {
            info!("a headset does not decode {codec:?}: streaming H.264");
        } else if self.fitted_down && fits == codec && now != fits {
            info!("every headset decodes {codec:?}: streaming it again");
        }
        self.fitted_down = fits != codec;
        self.encode_with(fits, software)
    }

    /// Another codec or the CPU encoder, asked for in the headset menu: every stream
    /// starts over with what the PC can make of it (the monitors and their windows
    /// stay), once the desktop's worker gets to it. Nothing changes when that is what
    /// encodes now.
    pub fn encode_with(&mut self, codec: Codec, software: bool) -> Result<()> {
        if (codec, software) == self.encoding_now() {
            return Ok(());
        }
        let (backend, codec) = crate::encoder::pick(codec, software).context(UserError::Encoder)?;
        // The same encoder in the same codec (VA-API without H.265 asked for H.265
        // while it makes H.264): nothing starts over.
        if (backend, codec) == (self.cfg.backend, self.cfg.codec) {
            return Ok(());
        }
        info!("encoding with {backend:?} {codec:?} (from the headset menu)");
        self.cfg.backend = backend;
        self.cfg.codec = codec;
        // Displays too big for the codec before may fit this one.
        self.retry_too_big();
        Ok(())
    }

    /// Why no monitor could start, when none streams or is on its way: the first
    /// failure.
    pub fn why_none_started(&self) -> Option<String> {
        if self
            .monitors()
            .any(|s| !matches!(s.state, ScreenState::Failed { .. }))
        {
            return None;
        }
        self.monitors().find_map(|s| match &s.state {
            ScreenState::Failed { why, .. } => Some(format!("{}: {why}", s.name())),
            _ => None,
        })
    }

    /// Whether some screen streams now: a monitor, a window panel, or a display of
    /// the PC shown.
    pub(super) fn some_stream(&self) -> bool {
        self.screens
            .values()
            .any(|s| s.running() && (!s.is_physical() || s.streaming))
    }

    /// Some screen streams or is on its way for the first time: one that broke or
    /// did not start is tried again by itself (see [`Displays::retry_due`]), and only
    /// when nothing streamed for [`NOTHING_STREAMS`] do the sessions end, the screens
    /// made anew for the next one.
    pub fn healthy(&self) -> bool {
        self.some_stream()
            // Monitors too big for this headset are not broken: they wait for another.
            || self.monitors().any(|s| {
                self.too_big.contains_key(&s.id)
                    || (matches!(s.state, ScreenState::Starting) && s.failures == 0)
            })
            || self.streamed_at.elapsed() < NOTHING_STREAMS
    }
}

/// Why a display does not stream to a headset: its picture of `w`x`h` is larger than
/// the headset decodes in `codec`. Without the display's name: it goes with the
/// display, which the reader sees named already.
pub(super) fn too_big_why((w, h): (u32, u32), codec: Codec) -> String {
    crate::i18n::f(
        "pc-displays-encoding-is-larger-than-the-headset-decodes",
        &[
            ("w", w.into()),
            ("h", h.into()),
            ("codec", crate::encoder::codec_label(codec).into()),
        ],
    )
}
