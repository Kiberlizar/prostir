//! Window panels and the jobs that answer later: a window detached into the headset,
//! brought back, a screenshot, the mouse.

use super::*;
use crate::input::route::{Place, Places};

impl Displays {
    /// Why there is no window to take: none active, or none on this desktop at all
    /// (GNOME without a Shell extension), said as it says it.
    fn no_windows(&self) -> anyhow::Error {
        match self.facts.as_ref().and_then(|f| f.no_windows_why) {
            Some(why) => anyhow::anyhow!("{why}").context(UserError::Unsupported),
            None => UserError::NoWindow.into(),
        }
    }

    /// The desktop has no windows at all, and says why (the headset greys them out).
    pub fn lacks_windows(&self) -> bool {
        self.facts
            .as_ref()
            .is_some_and(|f| !f.has_windows && f.no_windows_why.is_some())
    }

    /// The desktop's list of windows, for a thread of its own.
    pub fn window_list(&self) -> Option<Arc<dyn WindowList>> {
        self.facts.as_ref()?.window_list.as_ref()?.upgrade()
    }

    /// Asks where the mouse is (the answer comes as the job's).
    pub fn find_mouse(&mut self) -> JobId {
        let job = self.desk.job_id();
        let until = Instant::now() + worker::answer_within();
        self.desk.ask(Job::FindMouse { job, until });
        job
    }

    /// Where each display the headsets are shown is on the desktop, for the sessions'
    /// input routes (see `input::route`): the same `Arc` as last time while nothing
    /// changed, so a session compares it by its address. The control loop asks after
    /// every event, so what is there is compared in place and a new map is made only
    /// when it changed: a count of changes would have to be kept by every place that
    /// changes a screen or the desktop, and one forgotten would leave a display gone
    /// still taking input.
    pub fn input_places(&mut self) -> Arc<Places> {
        let same = self
            .places_now()
            .eq(self.input_places.iter().map(|(id, p)| (*id, p.clone())));
        if !same {
            self.input_places = Arc::new(self.places_now().collect());
        }
        Arc::clone(&self.input_places)
    }

    /// Where each display the headsets are shown is on the desktop now. A place's
    /// output is the key the desktop's places are kept under: shared, not copied.
    fn places_now(&self) -> impl Iterator<Item = (ScreenId, Place)> + '_ {
        self.screens.iter().filter_map(|(id, screen)| {
            // Only a display the headsets are shown.
            if !matches!(screen.state, ScreenState::Running) {
                return None;
            }
            let rect = self.desk_rect(*id)?;
            let name = match &screen.kind {
                ScreenKind::Physical { key, .. } => Some(key.connector.as_str()),
                _ => screen.output_key().map(OutputKey::as_str),
            };
            let (output, _) = self.on_desk.get_key_value(name?)?;
            let desk = self.on_desk.values().fold(rect, |all, r| {
                let (x, y) = (all.x.min(r.x), all.y.min(r.y));
                let right = (all.x + all.w as i32).max(r.x + r.w as i32);
                let bottom = (all.y + all.h as i32).max(r.y + r.h as i32);
                state::DeskRect {
                    x,
                    y,
                    w: (right - x) as u32,
                    h: (bottom - y) as u32,
                }
            });
            let place = Place {
                output: output.clone(),
                rect,
                desk,
                open: Sides::open(rect, self.on_desk.values().copied()),
            };
            Some((*id, place))
        })
    }

    /// Where a session's reader hands the headset's input (see `input::route`).
    pub fn input_sender(&self) -> crate::input::InputSender {
        self.input.sender()
    }

    /// Hands `ev` to the input thread, never waiting (see `crate::input`).
    pub fn input(&self, ev: crate::input::Ev) {
        self.input.send(ev);
    }

    /// Puts the PC's active window on a panel of its own, numbered `id` (a number never
    /// given before): an output its size, which the headset shows as a floating panel.
    /// The answer comes as the job's.
    pub fn detach_window(&mut self, id: ScreenId) -> Result<JobId> {
        if self.window_count() >= WINDOWS_MAX {
            bail!(UserError::Limit {
                max: WINDOWS_MAX,
                of: Counted::Windows
            });
        }
        if !self.facts.as_ref().is_some_and(|f| f.has_windows) {
            return Err(self.no_windows());
        }
        // Made by the worker as part of the wanted state, after any output it removes.
        let number = self.free_number();
        let job = self.desk.job_id();
        self.detaching.insert(id, (number, job));
        Ok(job)
    }

    /// The worker made window panel `id`.
    pub(super) fn panel_made(
        &mut self,
        id: ScreenId,
        spec: MonitorSpec,
        key: OutputKey,
        encoding: worker::Encoding,
    ) {
        let Some((number, _)) = self.detaching.remove(&id) else {
            return;
        };
        let mut screen = Screen::starting(id, number, ScreenKind::Window { spec });
        screen.output = Some(key);
        screen.encoding = Some(encoding);
        screen.state = ScreenState::Running;
        self.screens.insert(id, screen);
    }

    /// Removes a window panel; its window goes back where it was detached from (or,
    /// when that monitor is gone, to the others), as the worker closes it.
    pub fn close_window_panel(&mut self, id: ScreenId) {
        if self.screens.get(&id).is_some_and(Screen::is_window) {
            self.screens.remove(&id);
        }
    }

    /// Moves the PC's active window to monitor `id` (the one the user looks at); the
    /// answer comes as the job's.
    pub fn window_here(&mut self, id: ScreenId) -> Result<JobId> {
        if !self
            .screens
            .get(&id)
            .is_some_and(|s| s.is_virtual() || (s.is_physical() && s.streaming))
        {
            bail!(UserError::UnknownDisplay);
        }
        if !self.facts.as_ref().is_some_and(|f| f.has_windows) {
            return Err(self.no_windows());
        }
        let job = self.desk.job_id();
        let until = Instant::now() + worker::answer_within();
        self.desk.ask(Job::WindowHere { job, id, until });
        Ok(job)
    }

    /// Saves a picture of monitor `id` (all of them where only that is possible); the
    /// answer comes as the job's.
    pub fn screenshot(&mut self, id: ScreenId) -> Result<JobId> {
        if !self
            .screens
            .get(&id)
            .is_some_and(|s| s.is_virtual() || s.is_window())
        {
            bail!(UserError::UnknownDisplay);
        }
        let job = self.desk.job_id();
        let until = Instant::now() + worker::answer_within();
        self.desk.ask(Job::Screenshot { job, id, until });
        Ok(job)
    }
}
