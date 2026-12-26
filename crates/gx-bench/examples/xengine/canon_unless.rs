//! The canonical `UNLESS` election of an "unless you pay" ask (CR 118.12,
//! 702.21a), for `CanonSession`.
//!
//! The engine marks such an ask: its `PAY` `Choose` frame carries
//! `gx_core::control::choose::UNLESS` (`choose::is_unless`), set by
//! `gx-compile`'s `PAY_UNLESS` ask bit and by the ward routine. The contract
//! (`canon.rs` "Arrange, division and unless") poses it as `kind::UNLESS` with
//! `PAY` for yes and `DECLINE` for no, purpose 0; the payment a `PAY` leads to
//! is the ordinary mana window, unchanged. An ordinary "you may pay" ask is
//! still a `CHOOSE` of `YES` / `NO` (`canon_decisions.rs`).
//!
//! "Unless they sacrifice a permanent or discard a card" offers two ways. The
//! engine asks for each in turn, and a no to the first leads to the second.
//! The contract asks whether to pay, then which way (`MODE`, printed order),
//! then the object. A way that cannot be paid is never asked for by the
//! engine, so with one left there is no way to choose.

use std::mem::offset_of;

use gx_core::chosen::{
    AMPLIFY_LINK, CHOSEN_COLOUR_LINK, CHOSEN_SIZE_LINK, CHOSEN_TYPE_LINK, CHOSEN_WORD_LINK,
    DEVOUR_LINK, ENTER_PRICE_DECLINE, ENTER_PRICE_LINK, ENTRY_COPY_LINK, MARK_PENDING, REVEAL_LINK,
    RIOT_LINK, TRIBUTE_ASKING, TRIBUTE_LINK, UNLEASH_LINK,
};
use gx_core::control::{
    Decision, DecisionKind, FrameKind, FrameRef, Outcome, StepError, Topic, choose, frame_at,
    replace,
};
use gx_core::legal::operand::{Action, decode};
use gx_core::marks::link::READ_AHEAD;
use gx_core::replace::MAX_ROWS;
use gx_oracle::canon::{act, kind, pack, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

/// The payment an unless ask at frame `at` belongs to: the frame and register
/// its answer goes to, and that frame's position. Two ways of one payment
/// share the first two and differ in the third.
fn payment(frames: &[u8], used: u16, at: u16) -> Option<([u8; 3], u16)> {
    if !choose::is_unless(frames, used, at) {
        return None;
    }
    let f = usize::from(at);
    let dest = frames.get(f + offset_of!(FrameChoose, dest)..)?.get(..2)?;
    let reg = *frames.get(f + offset_of!(FrameChoose, reg))?;
    let below = u16::from_le_bytes([dest[0], dest[1]]);
    Some(([dest[0], dest[1], reg], frame_at(frames, used, below)?.pc))
}

/// Pending entry-mark link on `Replace` frame `rf` (`control::replace::entry::pending_mark`).
fn pending_enter_link(rf: FrameRef, rows: &[Event], cursor: usize) -> Option<u16> {
    let mark = |ev: &Event| -> Option<u16> {
        let l = (ev.kind == EventKind::LinkSet as u8).then_some(ev.b as u16)?;
        let v = (ev.b >> 16) as u16;
        let p = v == MARK_PENDING || (l == TRIBUTE_LINK && v & 0xFF00 == TRIBUTE_ASKING);
        let ok = [
            CHOSEN_TYPE_LINK,
            CHOSEN_COLOUR_LINK,
            CHOSEN_WORD_LINK,
            CHOSEN_SIZE_LINK,
            READ_AHEAD,
            RIOT_LINK,
            REVEAL_LINK,
            ENTER_PRICE_LINK,
            UNLEASH_LINK,
            DEVOUR_LINK,
            AMPLIFY_LINK,
            TRIBUTE_LINK,
            ENTRY_COPY_LINK,
        ]
        .contains(&l);
        (p && ok).then_some(l)
    };
    if rf.pc == replace::CHOOSE {
        let mv = rows
            .get(cursor)
            .filter(|e| e.kind == EventKind::ZoneMove as u8)?;
        let slot = ObjRef::from_u32(mv.a).slot;
        let out = [DEVOUR_LINK, AMPLIFY_LINK, TRIBUTE_LINK, ENTRY_COPY_LINK];
        return rows.get(cursor + 1..)?.iter().find_map(|ev| {
            (ObjRef::from_u32(ev.a).slot == slot)
                .then(|| mark(ev))
                .flatten()
                .filter(|l| !out.contains(l))
        });
    }
    let ahead = rf.pc == replace::AHEAD;
    let early = [
        READ_AHEAD,
        ENTRY_COPY_LINK,
        ENTER_PRICE_LINK,
        UNLEASH_LINK,
        DEVOUR_LINK,
        AMPLIFY_LINK,
        TRIBUTE_LINK,
        RIOT_LINK,
    ];
    rows.iter()
        .find_map(|ev| mark(ev).filter(|l| !ahead || early.contains(l)))
}

impl<P: Program> CanonSession<'_, P> {
    /// Whether `d` is an entering optional life payment (`ENTER_PRICE_LINK`,
    /// CR 614.1c, 614.12a, 119.4).
    fn is_enter_price_ask(&mut self, d: &Decision) -> bool {
        let rf = {
            let r = EmitStore::regions(self.g);
            let f =
                frame_at(r.frames, r.control.used, d.frame).filter(|f| f.kind == FrameKind::Choose);
            let at = f.map(|f| usize::from(f.at));
            let word = at
                .and_then(|a| r.frames.get(a + offset_of!(FrameChoose, ckind)))
                .is_some_and(|&c| c & 0x0f == choose::kind::WORD);
            at.filter(|_| word)
                .and_then(|a| r.frames.get(a + offset_of!(FrameChoose, dest)..)?.get(..2))
                .and_then(|b| frame_at(r.frames, r.control.used, u16::from_le_bytes([b[0], b[1]])))
                .filter(|rf| rf.kind == FrameKind::Replace)
        };
        let Some(rf) = rf else { return false };
        let mut rows = vec![Event::ZERO; MAX_ROWS];
        replace::batch_rows(self.g, rf, &mut rows).is_some_and(|(cur, k)| {
            pending_enter_link(rf, &rows[..k], cur) == Some(ENTER_PRICE_LINK)
        })
    }

    /// Whether `d` is the election of an "unless you pay" payment (CR 118.12):
    /// a `PAY` ask carrying `choose::UNLESS`, a fixed-object "unless" sacrifice
    /// (`choose::fixed_pay == Some(true)`), or an entering optional life payment
    /// (`ENTER_PRICE_LINK`, CR 614.1c, 614.12a, 119.4).
    pub(super) fn is_unless_ask(&mut self, d: &Decision) -> bool {
        if d.kind != DecisionKind::Choose {
            return false;
        }
        let r = EmitStore::regions(self.g);
        match d.topic {
            Topic::YesNo => choose::is_unless(r.frames, r.control.used, d.frame),
            Topic::Permanent => {
                choose::fixed_pay(r.frames, r.control.used, r.slots.len(), d.frame) == Some(true)
            }
            Topic::Plain => self.is_enter_price_ask(d),
            _ => false,
        }
    }

    /// Whether `d` is an optional `{X}` payment ask (`choose::is_pay_x`,
    /// CR 107.3f, 608.2d), posed as `YES` / `NO` and then `NUMBER` for `X`.
    pub(super) fn is_pay_x_ask(&mut self, d: &Decision) -> bool {
        if d.kind != DecisionKind::Choose || d.topic != Topic::Plain {
            return false;
        }
        let r = EmitStore::regions(self.g);
        choose::is_pay_x(r.frames, r.control.used, d.frame)
    }

    /// Poses "you may pay {X}. If you do" (CR 107.3f, 608.2d) as `CHOOSE`
    /// `YES` / `NO`, then on `YES` as `CHOOSE` `NUMBER` `x=0..=max`. Native
    /// option `0` declines and `x + 1` pays with `X = x`.
    pub(super) fn handle_pay_x(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let mut decline = None;
        let mut has_pay = false;
        for (i, &c) in buf[..n].iter().enumerate() {
            match decode(c) {
                Action::Choose { n: 0 } => decline = Some((i as u16, c)),
                Action::Choose { n: v } if u16::try_from(v - 1).is_ok() => has_pay = true,
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected pay X code");
                    return Ok(Outcome::Decision(d));
                }
            }
        }
        let (Some((no_idx, no_code)), true) = (decline, has_pay) else {
            self.stop_with(ExceptionClass::Unencodable, "incomplete pay X options");
            return Ok(Outcome::Decision(d));
        };
        self.cands.clear();
        for (a, idx, code) in [(act::YES, 0, 0), (act::NO, no_idx, no_code)] {
            self.cands.push(Cand {
                code: pack(a, 0, 0, 0, 0),
                native_idx: idx,
                native_code: code,
            });
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::CHOOSE, 0) else {
            return Ok(Outcome::Decision(d));
        };
        if unpack(ch.code).act == act::NO {
            return self.apply_native(&d, no_idx);
        }
        self.cands.clear();
        for (i, &c) in buf[..n].iter().enumerate() {
            if let Action::Choose { n: v } = decode(c)
                && v >= 1
            {
                self.cands.push(Cand {
                    code: pack(act::NUMBER, 0, 0, (v - 1) as u16, 0),
                    native_idx: i as u16,
                    native_code: c,
                });
            }
        }
        let Some(xch) = self.pose_canon(d.answerer, kind::CHOOSE, 0) else {
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, xch.native_idx)
    }

    /// Encodes a fixed-object payment (`Action::Choose` -> `accept`, `Action::Done`
    /// -> `decline`) into `self.cands`.
    pub(super) fn encode_fixed_pay(
        &mut self,
        codes: &[u32],
        accept: u8,
        decline: u8,
    ) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Done => pack(decline, 0, 0, 0, 0),
                Action::Choose { .. } => pack(accept, 0, 0, 0, 0),
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected fixed pay code");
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

    /// Poses the election as `UNLESS` (`PAY` / `DECLINE`, purpose 0) and applies
    /// the pick as the engine's yes or no.
    pub(super) fn handle_unless(&mut self, d: Decision) -> Result<Outcome, StepError> {
        if d.topic == Topic::Permanent {
            let mut buf = [0u32; 1024];
            let n = self.list_codes(&d, &mut buf);
            if self
                .encode_fixed_pay(&buf[..n], act::PAY, act::DECLINE)
                .is_none()
            {
                return Ok(Outcome::Decision(d));
            }
            let Some(ch) = self.pose_canon(d.answerer, kind::UNLESS, 0) else {
                return Ok(Outcome::Decision(d));
            };
            return self.apply_native(&d, ch.native_idx);
        }
        let (pay_n, dec_n) = if d.topic == Topic::Plain {
            (0, u32::from(ENTER_PRICE_DECLINE))
        } else {
            (1, 0)
        };
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        self.cands.clear();
        for (i, &c) in buf[..n].iter().enumerate() {
            let code = match decode(c) {
                Action::Mana { .. } => continue,
                Action::Choose { n } if n == dec_n => pack(act::DECLINE, 0, 0, 0, 0),
                Action::Choose { n } if n == pay_n => pack(act::PAY, 0, 0, 0, 0),
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected unless code");
                    return Ok(Outcome::Decision(d));
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        let native = |pay: u32, cands: &[Cand]| {
            cands
                .iter()
                .find(|c| decode(c.native_code) == Action::Choose { n: pay })
                .map(|c| c.native_idx)
        };
        let (yes, no) = (native(pay_n, &self.cands), native(dec_n, &self.cands));
        let other = d.topic == Topic::YesNo && no.is_some_and(|no| self.no_asks_other_way(&d, no));
        let Some(ch) = self.pose_canon(d.answerer, kind::UNLESS, 0) else {
            return Ok(Outcome::Decision(d));
        };
        let (Some(yes), Some(no), true) = (yes, no, other) else {
            return self.apply_native(&d, ch.native_idx);
        };
        let pays = ch.native_idx == yes;
        if pays {
            self.cands.clear();
            for (way, native_idx) in [(0, yes), (1, no)] {
                self.cands.push(Cand {
                    code: pack(act::MODE, 0, 0, way, 0),
                    native_idx,
                    native_code: ch.native_code,
                });
            }
            let Some(way) = self.pose_canon(d.answerer, kind::CHOOSE, 0) else {
                return Ok(Outcome::Decision(d));
            };
            if way.native_idx == yes {
                return self.apply_native(&d, yes);
            }
        }
        // The second ask is already answered: yes for its way, no for neither.
        match self.apply_native(&d, no)? {
            Outcome::Decision(d2) if self.is_unless_ask(&d2) => {
                let n = self.list_codes(&d2, &mut buf);
                let want = Action::Choose { n: u32::from(pays) };
                let Some(i) = buf[..n].iter().position(|&c| decode(c) == want) else {
                    self.stop_with(ExceptionClass::Unencodable, "second unless way");
                    return Ok(Outcome::Decision(d2));
                };
                self.apply_native(&d2, i as u16)
            }
            o => {
                self.stop_with(ExceptionClass::Error, "second unless way not asked");
                Ok(o)
            }
        }
    }

    /// Whether answering `d` with its option `no` makes the engine ask for the
    /// other way to make the same payment, on a copy of the game.
    fn no_asks_other_way(&mut self, d: &Decision, no: u16) -> bool {
        let r = EmitStore::regions(self.g);
        let Some((to, pc)) = payment(r.frames, r.control.used, d.frame) else {
            return false;
        };
        self.probe_apply(d, no, |p, _, _, out| {
            let Ok(Outcome::Decision(d2)) = out else {
                return false;
            };
            let r = EmitStore::regions(&mut *p.g);
            d2.answerer == d.answerer
                && payment(r.frames, r.control.used, d2.frame)
                    .is_some_and(|(to2, pc2)| to2 == to && pc2 > pc)
        })
    }
}
