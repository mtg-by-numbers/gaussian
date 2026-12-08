//! The replacement choices of a `Replace` frame for `CanonSession` (split out
//! of `canon_decisions.rs`, which is at its line budget).
//!
//! * The commander's owner-decides return (CR 903.9a) is the `YES` / `NO`
//!   choose gorge's `command_zone` / `leave` ask encodes to.
//! * Every other choice among applicable replacement effects is the contract's
//!   `REPLACE` decision (`canon.rs` "Replacement order", CR 616.1): one
//!   `act::REPLACE` per candidate effect, its source in `a`, the affected
//!   object or player of the event in `b`. A decline (an optional effect,
//!   CR 614.1), an amount split (CR 615.7) or two candidates of one source have
//!   no form, so they stop the game `X unencodable`.

use gx_core::control::{Decision, FrameKind, replace};
use gx_core::legal::operand::{Action, decode};
use gx_core::replace::{Affected, DECLINE, affected};
use gx_oracle::canon::{REF_NONE, act, owner_flag, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;
use gx_view::repl_index;

use super::super::{Cand, CanonSession};

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn encode_replacement(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        let Some(f) = self
            .frame_ref(d.frame)
            .filter(|f| f.kind == FrameKind::Replace)
        else {
            self.stop_with(ExceptionClass::Unencodable, "replacement choice");
            return None;
        };
        let cand = replace::choices(self.g, f);
        let commander = repl_index::count(&cand) == 1
            && repl_index::first(&cand).is_some_and(|i| {
                repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x)
                    .is_ok_and(|idx| repl_index::commander::owner_decides(&idx.entry(i)))
            });
        if commander {
            let entry = repl_index::first(&cand).map_or(0, |i| i as u16);
            return self.encode_commander_return(entry, codes);
        }
        self.encode_replacement_order(f, codes)
    }

    /// CR 903.9a: `YES` applies the return, `NO` declines it.
    fn encode_commander_return(&mut self, entry: u16, codes: &[u32]) -> Option<()> {
        let apply_n = u32::from(entry);
        let decline_n = u32::from(DECLINE | entry);
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n } if n == apply_n => pack(act::YES, 0, 0, 0, 0),
                Action::Choose { n } if n == decline_n => pack(act::NO, 0, 0, 0, 0),
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "replacement choice");
                    return None;
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    /// CR 616.1: one `REPLACE` per candidate effect the listing offers.
    fn encode_replacement_order(
        &mut self,
        f: gx_core::control::FrameRef,
        codes: &[u32],
    ) -> Option<()> {
        let Some(b) = self.affected_ref(f) else {
            self.stop_with(ExceptionClass::Unencodable, "replacement order: affected");
            return None;
        };
        let mut sources = [ObjRef::NONE; 64];
        let n = codes.len();
        if n > sources.len() {
            self.stop_with(ExceptionClass::Unencodable, "replacement order: too many");
            return None;
        }
        if let Ok(idx) = repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x) {
            for (s, &c) in sources.iter_mut().zip(codes) {
                if let Action::Choose { n } = decode(c)
                    && n < u32::from(DECLINE)
                {
                    *s = ObjRef::from_u32(idx.entry(n as usize).source);
                }
            }
        }
        self.cands.clear();
        for (i, (&c, &src)) in codes.iter().zip(&sources).enumerate() {
            if src == ObjRef::NONE {
                self.stop_with(ExceptionClass::Unencodable, "replacement order: no source");
                return None;
            }
            let Some((a, owner)) = self.refs.ref_and_owner_of_objref(self.g, src) else {
                self.stop_with(ExceptionClass::Unencodable, "replacement order: source ref");
                return None;
            };
            let code = pack(act::REPLACE, a, b, 0, owner_flag(owner));
            if self.cands.iter().any(|k| k.code == code) {
                self.stop_with(ExceptionClass::Unencodable, "replacement order: one source");
                return None;
            }
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    /// The affected object or player of the frame's event (CR 616.1), as a
    /// canonical ref; `REF_NONE` when it affects nothing.
    fn affected_ref(&mut self, f: gx_core::control::FrameRef) -> Option<u16> {
        let ev = replace::cursor_event(self.g, f)?;
        match affected(&ev) {
            Affected::Seat(s) | Affected::Created(s) => Some(seat_ref(s)),
            Affected::Obj(v) => self.refs.ref_of_objref(self.g, ObjRef::from_u32(v)),
            Affected::Nothing => Some(REF_NONE),
        }
    }
}
