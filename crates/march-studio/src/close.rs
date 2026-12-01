//! Closing the window with unsaved changes (spec §8b): ask, then save all,
//! discard or stay. Pure state; the app maps it to viewport commands.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CloseState {
    #[default]
    Idle,
    /// The "unsaved changes" prompt is shown.
    Asking,
    /// Saving failed; the prompt shows why and stays open.
    Failed(String),
    /// Closing for real: the next close request is allowed.
    Closing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseChoice {
    SaveAll,
    Discard,
    Cancel,
}

#[derive(Debug, Default)]
pub struct CloseGuard {
    state: CloseState,
}

impl CloseGuard {
    pub fn state(&self) -> &CloseState {
        &self.state
    }

    /// The prompt is shown (asking or showing a save error).
    pub fn prompting(&self) -> bool {
        matches!(self.state, CloseState::Asking | CloseState::Failed(_))
    }

    /// The window should close now.
    pub fn closing(&self) -> bool {
        self.state == CloseState::Closing
    }

    /// The user (or the OS) asked to close. Returns whether to allow it;
    /// with unsaved changes it is refused and the prompt opens.
    pub fn on_close_requested(&mut self, dirty: bool) -> bool {
        if self.closing() || !dirty {
            self.state = CloseState::Closing;
            return true;
        }
        if !self.prompting() {
            self.state = CloseState::Asking;
        }
        false
    }

    /// The user's answer; `save_all` runs for [`CloseChoice::SaveAll`].
    pub fn choose(&mut self, choice: CloseChoice, save_all: impl FnOnce() -> Result<(), String>) {
        self.state = match choice {
            CloseChoice::Cancel => CloseState::Idle,
            CloseChoice::Discard => CloseState::Closing,
            CloseChoice::SaveAll => match save_all() {
                Ok(()) => CloseState::Closing,
                Err(e) => CloseState::Failed(e),
            },
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_clean_allows() {
        let mut g = CloseGuard::default();
        assert!(g.on_close_requested(false));
        assert!(g.closing());
    }

    #[test]
    fn close_dirty_asks_then_save_all_closes() {
        let mut g = CloseGuard::default();
        assert!(!g.on_close_requested(true));
        assert_eq!(g.state(), &CloseState::Asking);
        assert!(!g.on_close_requested(true), "asking again keeps the prompt");
        let mut saved = false;
        g.choose(CloseChoice::SaveAll, || {
            saved = true;
            Ok(())
        });
        assert!(saved);
        assert!(g.closing());
        assert!(
            g.on_close_requested(true),
            "the close that follows is allowed"
        );
    }

    #[test]
    fn close_discard_closes() {
        let mut g = CloseGuard::default();
        g.on_close_requested(true);
        g.choose(CloseChoice::Discard, || unreachable!());
        assert!(g.closing());
    }

    #[test]
    fn close_cancel_stays() {
        let mut g = CloseGuard::default();
        g.on_close_requested(true);
        g.choose(CloseChoice::Cancel, || unreachable!());
        assert_eq!(g.state(), &CloseState::Idle);
        assert!(!g.on_close_requested(true), "asks again next time");
    }

    #[test]
    fn close_save_failure_keeps_window_open() {
        let mut g = CloseGuard::default();
        g.on_close_requested(true);
        g.choose(CloseChoice::SaveAll, || Err("a.march: read-only".into()));
        assert_eq!(g.state(), &CloseState::Failed("a.march: read-only".into()));
        assert!(g.prompting());
        assert!(!g.on_close_requested(true));
        assert!(
            matches!(g.state(), CloseState::Failed(_)),
            "error stays visible"
        );
    }
}
