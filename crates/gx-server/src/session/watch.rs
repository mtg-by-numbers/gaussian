//! `gx-server::session::watch`: the lines a viewer that is no seat reads.
//!
//! A spectator sits at no seat (owner 12-04: a live public view, no delay):
//! it answers nothing and is asked nothing, so it is written no `decision`
//! and no `over` decision. Attached with [`Session::watch`] as
//! [`crate::view::PUBLIC`] (only what every seat still in the game may know,
//! CR 400.2) or [`crate::view::ALL`] (every live object; only a bot-only
//! table, #781), it is sent one `update` per transition
//! ([`Session::take_watch`]) and a full `view` on
//! [`Session::resync_watch`]. A session with no watcher builds nothing: the
//! fields start empty and `publish` writes a viewer only when one is
//! attached.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md)
//! ("The seat view"); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_view::ce::part::Program;

use super::{Defs, Session, State};
use crate::view;

impl<P: Program> Session<P> {
    /// Attaches `viewer` ([`view::PUBLIC`] or [`view::ALL`]) to this session:
    /// from now on it is written its own `update` per transition, and `over`
    /// when the game ends. Refused for anything that is not a viewer id
    /// (never a seat: a seat reads its own lines) and for a different viewer
    /// while one is attached; the same viewer attached again clears what it
    /// was sent, so a `resync_watch` follows.
    pub fn watch(&mut self, viewer: u8) -> Result<(), String> {
        if !view::is_viewer(viewer) {
            return Err(format!("{viewer} is not a viewer"));
        }
        if self.watch != 0 && self.watch != viewer {
            return Err(format!("viewer {} already watches this game", self.watch));
        }
        self.watch = viewer;
        self.watch_defs = Defs::default();
        // It is told from here on, and later what waits for it now.
        self.pass_by(viewer, None);
        Ok(())
    }

    /// The viewer attached ([`Session::watch`]), 0 when none is.
    pub fn watching(&self) -> u8 {
        self.watch
    }

    /// Takes the lines waiting for the attached viewer.
    pub fn take_watch(&mut self) -> Vec<String> {
        core::mem::take(&mut self.watch_out)
    }

    /// The attached viewer's full resync: a `view` line as a seat's `resync`
    /// writes it, then `over` when the game is over. Never a `decision`: a
    /// viewer answers nothing. Empty when no viewer is attached.
    pub fn resync_watch(&mut self) -> Vec<String> {
        if self.watch == 0 {
            return Vec::new();
        }
        let mut defs = core::mem::take(&mut self.watch_defs);
        let line = self.as_told(self.watch, |s| s.view_line(s.watch, &mut defs));
        self.watch_defs = defs;
        let mut lines = vec![line];
        if !matches!(self.state, State::Posed(_)) {
            lines.push(self.over_line(self.watch));
        }
        lines
    }
}
