//! The replacement choices of a `Replace` frame for `CanonSession` (split out
//! of `canon_decisions.rs`, which is at its line budget).
//!
//! * The commander's owner-decides return (CR 903.9a) is the `YES` / `NO`
//!   choose gorge's `command_zone` / `leave` ask encodes to.
//! * Every other choice among applicable replacement effects is the contract's
//!   `REPLACE` decision (`canon.rs` "Replacement order", CR 616.1): one
//!   `act::REPLACE` per candidate effect, its source in `a`, the affected
//!   object or player of the event in `b`. When every candidate effect is
//!   optional (CR 614.1, 702.52a, 121.6), one `act::DONE` option follows them
//!   to decline every optional effect; a lone optional effect is `REPLACE` /
//!   `DONE`. A shield's source is the object that made it (its row's `source`),
//!   not its recipient; two regeneration shields of one source are one option
//!   (CR 701.19a), and so are two of its prevention shields with the same left
//!   (CR 615.7). Protection that prevents the damage is one more option, its
//!   source the damaged permanent (CR 702.16e). Any other non-optional
//!   decline (a contested one-use shield, CR 615.7) or two other candidates of one source still stop the game
//!   `X unencodable`; a shield's amount split (CR 615.7) is `canon_shield.rs`.

use gx_core::control::{Decision, DecisionKind, FrameKind, Outcome, StepError, Topic, replace};
use gx_core::legal::operand::{Action, decode};
use gx_core::replace::{Affected, DECLINE, MAX_ROWS, affected, repeated, tapped_already};
use gx_oracle::canon::{REF_NONE, act, owner_flag, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::{ReplEntry, Shield};
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;
use gx_view::repl_index::{self, NIL, flags as repl_flags, routine};

use super::super::{Cand, CanonSession};

/// Per code of a replacement choice: its entry, whether it declines, and the
/// entering object that is its source.
type OrderCodes<'a> = (
    &'a mut [Option<ReplEntry>],
    &'a mut [bool],
    &'a mut [ObjRef],
);

/// Whether `code` declines an effect.
pub(super) fn declines(code: u32) -> bool {
    matches!(decode(code), Action::Choose { n } if n >> 16 == 0 && n & u32::from(DECLINE) != 0)
}

/// Whether `a` and `b` are shields that differ in nothing: which one is used
/// changes nothing (CR 615.7).
pub(super) fn twins(rows: &[Shield], a: &ReplEntry, b: &ReplEntry) -> bool {
    let row = |e: &ReplEntry| rows.get(usize::from(e.shield)).filter(|_| e.shield != NIL);
    let same = row(a).zip(row(b)).is_some_and(|(x, y)| x == y);
    let as_b = ReplEntry {
        shield: b.shield,
        ..*a
    };
    same && as_b == *b
}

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
            && !replace::has_own_cand(self.g, f)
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

    /// CR 616.1: one `REPLACE` per candidate effect the listing offers, plus
    /// `DONE` when every listed candidate is optional (CR 614.1, 702.52a,
    /// 121.6).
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
        let mut regen = [false; 64];
        let mut decline = [false; 64];
        let n = codes.len();
        if n > sources.len() {
            self.stop_with(ExceptionClass::Unencodable, "replacement order: too many");
            return None;
        }
        let mut entries = [None; 64];
        let protection = self.protection_first(f);
        let mut scratch = (&mut entries[..], &mut decline[..], &mut sources[..]);
        self.decode_order_codes(f, codes, protection, &mut scratch);
        for (((s, r), &dec), e) in sources
            .iter_mut()
            .zip(&mut regen)
            .zip(&decline)
            .zip(&entries)
        {
            if let Some(e) = e
                && !dec
            {
                *s = self.named_source(e);
                *r = e.shield != NIL && routine::form(e.routine) == routine::REGENERATE;
            }
        }
        self.cands.clear();
        // "Enters tapped" once more changes nothing (CR 614.1d): no option,
        // but where nothing else is left the first is applied, unasked.
        let ev = replace::cursor_event(self.g, f);
        let idle =
            |e: &ReplEntry| ev.is_some_and(|ev| tapped_already(&ev, e, entries.iter().flatten()));
        let only_idle = entries[..n].iter().all(|e| e.as_ref().is_some_and(&idle));
        let mut kept = [0usize; 64];
        let mut all_optional = true;
        let mut first_decline: Option<(u16, u32)> = None;
        for (i, ((&c, &src), (&dec, &entry))) in codes
            .iter()
            .zip(&sources)
            .zip(decline.iter().zip(&entries))
            .enumerate()
        {
            if dec {
                first_decline.get_or_insert((i as u16, c));
                continue;
            }
            if entry.as_ref().is_some_and(&idle) && !(only_idle && i == 0) {
                continue;
            }
            if src == ObjRef::NONE {
                self.stop_with(ExceptionClass::Unencodable, "replacement order: no source");
                return None;
            }
            if entry.is_none_or(|e| e.flags() & repl_flags::OPTIONAL == 0) {
                all_optional = false;
            }
            let Some((a, owner)) = self.refs.ref_and_owner_of_objref(self.g, src) else {
                self.stop_with(ExceptionClass::Unencodable, "replacement order: source ref");
                return None;
            };
            let code = pack(act::REPLACE, a, b, 0, owner_flag(owner));
            if let Some(at) = self.cands.iter().position(|k| k.code == code) {
                // Whichever of one source's regeneration shields is used up,
                // the same is left (CR 701.19a), and so of its prevention
                // shields with the same left (CR 615.7), and of one ability
                // several times over (CR 616.1): the first stands for all.
                let same = entry.zip(entries[kept[at]]).is_some_and(|(e, o)| {
                    twins(EmitStore::regions(self.g).shields, &e, &o)
                        || repeated(self.g, &self.d.view(), &e, &o)
                });
                if same || (regen[i] && regen[kept[at]]) {
                    continue;
                }
                self.stop_with(ExceptionClass::Unencodable, "replacement order: one source");
                return None;
            }
            kept[self.cands.len()] = i;
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        if protection && let Some((native_idx, native_code)) = first_decline {
            return self.push_protection(f, b, native_idx, native_code);
        }
        if all_optional && let Some((native_idx, native_code)) = first_decline {
            self.cands.push(Cand {
                code: pack(act::DONE, 0, 0, 0, 0),
                native_idx,
                native_code,
            });
        }
        Some(())
    }

    /// Whether the damaged permanent's protection is one of the effects to
    /// order (CR 616.1, 702.16e): each decline is then protection first.
    fn protection_first(&mut self, f: gx_core::control::FrameRef) -> bool {
        if repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).is_err() {
            return false;
        }
        replace::protection_ordered(&mut *self.g, self.book, &self.d.view(), f)
    }

    /// Protection as an option of the order (CR 702.16e): its source is the
    /// damaged permanent, and choosing it declines every other effect
    /// ([`Self::apply_protection`]).
    fn push_protection(
        &mut self,
        f: gx_core::control::FrameRef,
        b: u16,
        native_idx: u16,
        native_code: u32,
    ) -> Option<()> {
        let obj = replace::cursor_event(self.g, f).map(|ev| affected(&ev));
        let named = match obj {
            Some(Affected::Obj(v)) => self
                .refs
                .ref_and_owner_of_objref(self.g, ObjRef::from_u32(v)),
            _ => None,
        };
        let Some((a, owner)) = named else {
            self.stop_with(ExceptionClass::Unencodable, "replacement order: protection");
            return None;
        };
        let code = pack(act::REPLACE, a, b, 0, owner_flag(owner));
        if self.cands.iter().any(|k| k.code == code) {
            self.stop_with(ExceptionClass::Unencodable, "replacement order: one source");
            return None;
        }
        self.cands.push(Cand {
            code,
            native_idx,
            native_code,
        });
        Some(())
    }

    /// Applies protection first (CR 616.1, 702.16e): it prevents all of the
    /// damage, so every other effect of this damage is declined, and none of
    /// the next damage of the batch.
    pub(super) fn apply_protection(
        &mut self,
        d: &Decision,
        ch: Cand,
    ) -> Result<Outcome, StepError> {
        let at = self.replace_cursor(d);
        let mut out = self.apply_native(d, ch.native_idx)?;
        let mut buf = [0u32; 1024];
        while let Outcome::Decision(nd) = out {
            let same = nd.kind == DecisionKind::Choose
                && nd.topic == Topic::Replacement
                && nd.frame == d.frame
                && self.replace_cursor(&nd) == at;
            let n = if same {
                self.list_codes(&nd, &mut buf)
            } else {
                0
            };
            let Some(i) = buf[..n].iter().position(|&c| declines(c)) else {
                return Ok(Outcome::Decision(nd));
            };
            out = self.apply_native(&nd, i as u16)?;
        }
        Ok(out)
    }

    /// The batch and the row a replacement decision is about.
    fn replace_cursor(&mut self, d: &Decision) -> Option<(u16, usize)> {
        let f = self.frame_ref(d.frame)?;
        let mut rows = [Event::ZERO; MAX_ROWS];
        let (cursor, _) = replace::batch_rows(self.g, f, &mut rows)?;
        Some((rows[cursor].batch, cursor))
    }

    /// Decodes each `Replace` legal code into its `repl_index` entry, optional
    /// decline flag, or entering-object source (`OWN_ENTRY`, CR 614.1c, 616.1e).
    /// With `protection`, every decline is one (protection first).
    fn decode_order_codes(
        &mut self,
        f: gx_core::control::FrameRef,
        codes: &[u32],
        protection: bool,
        (entries, decline, sources): &mut OrderCodes<'_>,
    ) {
        let cursor_ev = replace::cursor_event(self.g, f);
        let Ok(idx) = repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x) else {
            return;
        };
        for (((e, dec), s), &c) in entries
            .iter_mut()
            .zip(decline.iter_mut())
            .zip(sources.iter_mut())
            .zip(codes)
        {
            let Action::Choose { n } = decode(c) else {
                continue;
            };
            let Ok(raw) = u16::try_from(n) else {
                continue;
            };
            if raw == gx_core::replace::OWN_ENTRY {
                if let Some(ev) = cursor_ev
                    && ev.cause != gx_state::zone::Cause::Create as u8
                {
                    *s = ObjRef::from_u32(ev.a);
                }
                continue;
            }
            let entry = idx.entry(usize::from(raw & !DECLINE));
            if raw & DECLINE != 0 {
                if protection || entry.flags() & repl_flags::OPTIONAL != 0 {
                    (*dec, *e) = (true, Some(entry));
                }
            } else {
                *e = Some(entry);
            }
        }
    }

    /// Applies `DONE` on a `REPLACE` decision (CR 614.1): declines every
    /// optional candidate listed in `codes` on the same event so none applies
    /// without posing intermediate canonical decisions.
    pub(super) fn apply_replacement_decline(
        &mut self,
        d: &Decision,
        codes: &[u32],
        ch: Cand,
    ) -> Result<Outcome, StepError> {
        let mut rest = [0u32; 64];
        let mut nr = 0usize;
        for &c in codes {
            if c == ch.native_code {
                continue;
            }
            if let Action::Choose { n } = decode(c)
                && n <= u32::from(u16::MAX)
                && (n as u16) & DECLINE != 0
                && nr < rest.len()
            {
                rest[nr] = c;
                nr += 1;
            }
        }
        let mut out = self.apply_native(d, ch.native_idx)?;
        let mut buf = [0u32; 1024];
        for &want in &rest[..nr] {
            let Outcome::Decision(nd) = out else {
                return Ok(out);
            };
            if nd.kind != DecisionKind::Choose
                || nd.topic != Topic::Replacement
                || nd.frame != d.frame
            {
                return Ok(Outcome::Decision(nd));
            }
            let n = self.list_codes(&nd, &mut buf);
            let Some(idx) = buf[..n].iter().position(|&c| c == want) else {
                return Ok(Outcome::Decision(nd));
            };
            out = self.apply_native(&nd, idx as u16)?;
        }
        Ok(out)
    }

    /// The object whose effect entry `e` is (CR 616.1): a shield row's maker
    /// (07 "Shields"; the entry names the row's recipient), else the entry's.
    fn effect_source(&mut self, e: &ReplEntry) -> u32 {
        let rows = &EmitStore::regions(self.g).shields;
        let made = rows.get(usize::from(e.shield)).map(|r| r.source);
        made.filter(|&s| e.shield != NIL && s != 0)
            .unwrap_or(e.source)
    }

    /// The source that names entry `e` in an option: of an ability that is
    /// there several times over ([`repeated`]) the one with the lowest ref,
    /// whether or not its own effect still applies, so that the name does not
    /// tell which of them was used; of any other effect its own.
    fn named_source(&mut self, e: &ReplEntry) -> ObjRef {
        let own = ObjRef::from_u32(self.effect_source(e));
        let Ok(idx) = repl_index::read(&*self.d) else {
            return own;
        };
        let ch = self.d.view();
        let mut best = (self.refs.ref_of_objref(self.g, own), own);
        for i in 0..idx.capacity() {
            let o = idx.entry(i);
            if repeated(self.g, &ch, e, &o) {
                let source = ObjRef::from_u32(o.source);
                let r = self.refs.ref_of_objref(self.g, source);
                if r.is_some() && (best.0.is_none() || r < best.0) {
                    best = (r, source);
                }
            }
        }
        best.1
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
