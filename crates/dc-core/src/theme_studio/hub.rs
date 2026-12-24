//! Forwards the messages between the two windows and keeps the little that Rust must know:
//! are there unsaved changes, does a page answer to a close question, was a quit held back, does the
//! studio have the keyboard focus.

use super::messages::{StudioHostMsg, StudioMsg, StudioRelayEvent, check_host, check_studio};
use crate::error::DcResult;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A page that does not say within this time that it asks the user hangs: the next attempt to
/// close goes through.
pub const ANSWER_TIME: Duration = Duration::from_secs(5);

/// A window's channel. `false`: sending failed - note that a real channel does not
/// report a page that is gone.
pub trait Sink: Send + Sync {
    fn send(&self, event: &StudioRelayEvent) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Main,
    Studio,
}

#[derive(Default)]
struct State {
    main: Option<Arc<dyn Sink>>,
    studio: Option<Arc<dyn Sink>>,
    dirty: bool,
    /// When the studio was asked, as long as it has not said that it heard it.
    unheard_since: Option<Instant>,
    /// The open question holds back a quit.
    quit: bool,
    focused: bool,
}

#[derive(Default)]
pub struct Hub {
    state: Mutex<State>,
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Connects a window (again). `true`: the other side is there - it hears `PeerReady`.
    pub fn subscribe(&self, side: Side, sink: Arc<dyn Sink>) -> bool {
        let (peer, focused) = {
            let mut s = self.lock();
            let peer = match side {
                Side::Main => {
                    s.main = Some(sink.clone());
                    s.studio.clone()
                }
                Side::Studio => {
                    s.studio = Some(sink.clone());
                    // a new (or reloaded) page holds no draft yet and answers no old question
                    s.dirty = false;
                    s.unheard_since = None;
                    s.quit = false;
                    s.main.clone()
                }
            };
            (peer, s.focused)
        };
        if side == Side::Main && focused {
            sink.send(&StudioRelayEvent::StudioFocus { focused: true });
        }
        match peer {
            Some(p) => {
                p.send(&StudioRelayEvent::PeerReady {});
                true
            }
            None => false,
        }
    }

    /// Checks and forwards; without a peer the message is dropped (the windows start
    /// over with `init` -> `draft` when both are there). Sent outside of the lock: the
    /// facade waits for each call, so the order is the caller's.
    pub fn from_studio(&self, msg: StudioMsg) -> DcResult<()> {
        check_studio(&msg)?;
        let main = {
            let mut s = self.lock();
            match &msg {
                StudioMsg::Draft { dirty, .. } | StudioMsg::Patch { dirty, .. } => {
                    s.dirty = *dirty;
                    if !dirty {
                        // undone or saved: an open question is settled
                        s.unheard_since = None;
                        s.quit = false;
                    }
                }
                // the studio closes now; a quit that waits goes on after that
                StudioMsg::End {} => s.dirty = false,
                StudioMsg::Asked {} => {
                    s.unheard_since = None;
                    return Ok(());
                }
                StudioMsg::KeepOpen {} => {
                    s.unheard_since = None;
                    s.quit = false;
                    return Ok(());
                }
                _ => {}
            }
            s.main.clone()
        };
        if let Some(main) = main {
            main.send(&StudioRelayEvent::Studio { msg });
        }
        Ok(())
    }

    pub fn from_host(&self, msg: StudioHostMsg) -> DcResult<()> {
        check_host(&msg)?;
        let studio = self.lock().studio.clone();
        if let Some(studio) = studio {
            studio.send(&StudioRelayEvent::Host { msg });
        }
        Ok(())
    }

    /// The studio window is gone. A quit that waited for it stays noted until
    /// [`take_quit`](Self::take_quit) or the next studio.
    pub fn studio_closed(&self) {
        let main = {
            let mut s = self.lock();
            s.studio = None;
            s.dirty = false;
            s.unheard_since = None;
            s.focused = false;
            s.main.clone()
        };
        if let Some(main) = main {
            main.send(&StudioRelayEvent::PeerClosed {});
        }
    }

    /// Closing must wait for the user's answer in the studio - also while the question is open
    /// already. Only a page that did not react for [`ANSWER_TIME`] is passed over.
    pub fn must_ask(&self, now: Instant) -> bool {
        let s = self.lock();
        let silent = s
            .unheard_since
            .is_some_and(|since| now.saturating_duration_since(since) >= ANSWER_TIME);
        s.studio.is_some() && s.dirty && !silent
    }

    /// Unsaved colors, whether a question is open or not.
    pub fn has_changes(&self) -> bool {
        let s = self.lock();
        s.studio.is_some() && s.dirty
    }

    /// Asks the studio; `false` = it cannot be asked, do not hold anything back.
    pub fn request_close(&self, quit: bool, now: Instant) -> bool {
        let studio = {
            let mut s = self.lock();
            let Some(studio) = s.studio.clone() else {
                return false;
            };
            // before sending: the answer may come at once
            s.unheard_since.get_or_insert(now);
            s.quit = quit;
            studio
        };
        if studio.send(&StudioRelayEvent::CloseRequested { quit }) {
            return true;
        }
        let mut s = self.lock();
        s.unheard_since = None;
        s.quit = false;
        false
    }

    /// Was a quit held back by the question? (Once.)
    pub fn take_quit(&self) -> bool {
        std::mem::take(&mut self.lock().quit)
    }

    pub fn studio_focus(&self, focused: bool) {
        let main = {
            let mut s = self.lock();
            if s.focused == focused {
                return;
            }
            s.focused = focused;
            s.main.clone()
        };
        if let Some(main) = main {
            main.send(&StudioRelayEvent::StudioFocus { focused });
        }
    }

    pub fn studio_focused(&self) -> bool {
        self.lock().focused
    }
}
