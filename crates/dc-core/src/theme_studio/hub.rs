//! Forwards the messages between the two windows and keeps the little that Rust must know:
//! are there unsaved changes, is a close question open, was a quit held back, does the
//! studio have the keyboard focus.

use super::messages::{StudioHostMsg, StudioMsg, StudioRelayEvent, check_host, check_studio};
use crate::error::DcResult;
use std::sync::{Arc, Mutex, MutexGuard};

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
    /// The studio was asked and has not answered yet.
    asking: bool,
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
                    s.asking = false;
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
                        s.asking = false;
                        s.quit = false;
                    }
                }
                // the studio closes now; a quit that waits goes on after that
                StudioMsg::End {} => s.dirty = false,
                StudioMsg::KeepOpen {} => {
                    s.asking = false;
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
            s.asking = false;
            s.focused = false;
            s.main.clone()
        };
        if let Some(main) = main {
            main.send(&StudioRelayEvent::PeerClosed {});
        }
    }

    /// Closing must wait for the user's answer in the studio. While a question is open
    /// this is `false`: the second attempt always goes through.
    pub fn must_ask(&self) -> bool {
        let s = self.lock();
        s.studio.is_some() && s.dirty && !s.asking
    }

    /// Unsaved colors, whether a question is open or not.
    pub fn has_changes(&self) -> bool {
        let s = self.lock();
        s.studio.is_some() && s.dirty
    }

    /// Asks the studio; `false` = it cannot be asked, do not hold anything back.
    pub fn request_close(&self, quit: bool) -> bool {
        let studio = {
            let mut s = self.lock();
            let Some(studio) = s.studio.clone() else {
                return false;
            };
            // before sending: the answer may come at once
            s.asking = true;
            s.quit = quit;
            studio
        };
        if studio.send(&StudioRelayEvent::CloseRequested { quit }) {
            return true;
        }
        let mut s = self.lock();
        s.asking = false;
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
