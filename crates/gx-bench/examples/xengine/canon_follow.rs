//! The payment a leader made (`M`), written by `--pay-trace` (D13, XPAY2a;
//! design `xpar-payment-design-1204.md` §4.1 and §4.4).
//!
//! gaussian leads when the trace header says `pay=lead`: every mana window it
//! pays through writes one `M` record when the window closes, so a follower
//! can repeat the same steps and land in the same state (CR 106.4, 601.2g,
//! 601.2h). The record is what the window *did*, never what the plan
//! predicted: [`gx_core::mana::pool`] is read before and after each
//! `Action::Mana`, so a planned step and a greedy fallback step are recorded
//! the same way, and a source that makes more than it was picked for shows
//! its real yield.
//!
//! Nothing here runs without the flag: no store read, no allocation, and no
//! trace byte. `M` is side data like `O`, `P` and `U`, outside the `D`/`S`/`E`
//! rolling digest (`gx_oracle::trace::is_digest_line`), so the same game run
//! with and without `--pay-trace` answers identically.
//!
//! A part of the payment the record cannot name — a mana step whose source
//! has no canonical ref, or a `{S}` pip of the locked cost, which the `M`
//! `cost` field has no room for — is written as a `~unknown` step and counted
//! ([`CanonGameOut::pay_unknown`](super::CanonGameOut)), never dropped.

use core::fmt::Write as _;

use gx_bench::transition::n4::St;
use gx_core::control::cast::{convoke, delve};
use gx_core::control::{Decision, FrameKind, Outcome, StepError, Topic, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::trace::{PayRec, write_pay};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::zone;
use gx_view::ce::part::Program;

// The step kinds, the step cap and the type count are the follower's too
// (`canon_follow_script.rs`): one set of definitions for the writer and the
// reader of an `M` record.
use super::CanonSession;
use super::follow_script::{
    MAX_PAY_STEPS, PAY_TYPES as TYPES, STEP_EXILE, STEP_LIFE, STEP_MANA, STEP_SAC, STEP_TAP,
    STEP_UNKNOWN,
};

/// The largest count one hex digit of a `steps` or `pool` field holds.
const DIGIT: u8 = 0xf;

/// One step of a payment, in activation order.
#[derive(Clone, Copy)]
struct Step {
    kind: u8,
    /// The object's canonical ref, or the life amount for [`STEP_LIFE`].
    arg: u16,
    /// Units made, one count per type in `WUBRGC` order (mana steps only).
    mana: [u8; TYPES],
}

impl Step {
    const EMPTY: Self = Self {
        kind: STEP_MANA,
        arg: 0,
        mana: [0; TYPES],
    };
}

/// The payment log of the mana window that is open, if any. Fixed capacity:
/// no heap allocation per step, three `String`s per written record.
pub(crate) struct PayLog {
    /// `--pay-trace`: when false every hook is a branch on this byte.
    on: bool,
    /// Whether a window is being paid.
    open: bool,
    /// The window's frame offset.
    frame: u16,
    /// The canonical decision count when the window opened: the `M` record's
    /// `k`, the `k` the next `D` record carries.
    k: u32,
    seat: u8,
    /// The locked cost at 601.2f, as the window frame's plan pips.
    cost: [u8; 8],
    /// XPAY5: the `(ref, mana type)` set the window offered at its first pose,
    /// as the `offer` trailer spells it (`canon_offer.rs`). Report-only data the
    /// follower compares its own set with.
    offer: String,
    /// Scratch for the offered set and its text, kept so a window costs no
    /// allocation once warm (`warm`).
    offer_set: Vec<super::offer::Offer>,
    offer_buf: String,
    /// The `M` record's text fields and line, kept between windows: `close`
    /// takes them, `recycle` gives the line back.
    rec_buf: [String; 4],
    len: u8,
    steps: [Step; MAX_PAY_STEPS],
    /// Whether some part of this payment could not be named.
    unnamed: bool,
    /// The ordinal of the next `M` record, and the `k` it counts in.
    n: u16,
    n_k: u32,
    /// The frame and Grain Rule 10 code of the cast or activation the adapter
    /// just initiated; a window of any other frame is a tax (`purpose` 0).
    act_frame: u16,
    act_purpose: u64,
    /// Payments written, and payments with a part the record could not name.
    written: u32,
    unknown: u32,
}

impl PayLog {
    pub(super) fn new(on: bool) -> Self {
        let mut log = Self {
            on,
            open: false,
            frame: u16::MAX,
            k: 0,
            seat: 0,
            cost: [0; 8],
            offer: String::new(),
            offer_set: Vec::new(),
            offer_buf: String::new(),
            rec_buf: [const { String::new() }; 4],
            len: 0,
            steps: [Step::EMPTY; MAX_PAY_STEPS],
            unnamed: false,
            n: 0,
            n_k: 0,
            act_frame: u16::MAX,
            act_purpose: 0,
            written: 0,
            unknown: 0,
        };
        log.warm();
        log
    }

    /// Grows the offer scratch to what a window needs, once, at construction,
    /// so a window never allocates (the payment and follow modes both use it).
    pub(super) fn warm(&mut self) {
        self.offer.reserve(128);
        self.offer_buf.reserve(128);
        self.offer_set.reserve(64);
        for b in &mut self.rec_buf {
            b.reserve(192);
        }
    }

    /// The offer scratch, taken out for a caller that needs `self` too.
    pub(super) fn take_offer_set(&mut self) -> Vec<super::offer::Offer> {
        core::mem::take(&mut self.offer_set)
    }

    pub(super) fn put_offer_set(&mut self, set: Vec<super::offer::Offer>) {
        self.offer_set = set;
    }

    pub(super) const fn on(&self) -> bool {
        self.on
    }

    /// Payments written and payments with an unnamed part, for the run report.
    pub(super) const fn counts(&self) -> (u32, u32) {
        (self.written, self.unknown)
    }

    /// Turns the log on after the session was built: a test drives both sides
    /// of `--pay-trace` with one fixture.
    #[cfg(test)]
    pub(super) fn enable(&mut self) {
        self.on = true;
    }

    /// Notes the Grain Rule 10 code of the cast or activation the adapter just
    /// initiated from the frame at `at`, for the window it opens next.
    fn note_action(&mut self, at: u16, purpose: u64) {
        self.act_frame = at;
        self.act_purpose = purpose;
    }

    /// The `purpose` of the window posed by frame `at`: the initiated cast or
    /// activation's code, or 0 for a window outside one (a tax).
    fn purpose_at(&self, at: u16) -> u64 {
        if self.act_frame == at {
            self.act_purpose
        } else {
            0
        }
    }

    fn clear_steps(&mut self) {
        self.open = false;
        self.frame = u16::MAX;
        self.len = 0;
        self.cost = [0; 8];
        self.offer.clear();
        self.unnamed = false;
    }

    /// Opens the window posed by frame `frame`. A window already open for that
    /// frame keeps its steps: the engine poses the same window again after
    /// every ability it resolves.
    fn begin(&mut self, frame: u16, k: u32, seat: u8, cost: Option<[u8; 8]>, offer: &str) {
        if self.open && self.frame == frame {
            return;
        }
        self.clear_steps();
        self.open = true;
        self.frame = frame;
        self.k = k;
        self.seat = seat;
        self.cost = cost.unwrap_or([0; 8]);
        self.offer.clear();
        self.offer.push_str(offer);
        if self.cost[unit::TYPES] != 0 {
            // A `{S}` pip: the `M` cost field has no room for it (design §4.1).
            self.unnamed = true;
        }
    }

    fn push(&mut self, kind: u8, arg: u16, mana: [u8; TYPES]) {
        match self.steps.get_mut(usize::from(self.len)) {
            Some(s) => {
                *s = Step { kind, arg, mana };
                self.len += 1;
            }
            // Past the cap: counted as an unnamed part, never dropped silently.
            None => self.unnamed = true,
        }
    }

    fn push_unknown(&mut self) {
        self.push(STEP_UNKNOWN, 0, [0; TYPES]);
        self.unnamed = true;
    }

    /// Records one `Action::Mana` step: the units its activation made, per
    /// type, under the source's canonical ref. A step whose yield the record
    /// cannot name is written `~unknown` and counted.
    fn note_mana(&mut self, obj: Option<u16>, made: Option<[u8; TYPES]>) {
        match (obj, made) {
            (Some(obj), Some(made)) => self.push(STEP_MANA, obj, made),
            _ => self.push_unknown(),
        }
    }

    /// Records a window answer that is not a mana ability: a convoke or
    /// improvise tap names the permanent it tapped (`~tap:RRRR`), anything the
    /// record cannot name is `~unknown`. Never dropped.
    fn note_other(&mut self, tap: Option<u16>) {
        match tap {
            Some(obj) => self.push(STEP_TAP, obj, [0; TYPES]),
            None => self.push_unknown(),
        }
    }

    /// Records a convoke/improvise tap (`tap = true`) or delve exile (`false`).
    pub(super) fn note_altpay(&mut self, tap: bool, obj: Option<u16>) {
        match obj {
            Some(o) => self.push(if tap { STEP_TAP } else { STEP_EXILE }, o, [0; TYPES]),
            None => self.push_unknown(),
        }
    }
}

/// The unit counts of a pool, `(unrestricted, restricted)` per type in
/// `WUBRGC` order. A cell's restriction class is 0 for mana that pays
/// anything (CR 106.6); a count past one hex digit saturates.
pub(super) fn pool_counts(cells: &[u32; unit::CELLS]) -> ([u8; TYPES], [u8; TYPES]) {
    let mut free = [0u8; TYPES];
    let mut held = [0u8; TYPES];
    for &c in cells {
        let key = unit::key_of(c);
        let t = usize::from(unit::ty(key));
        if t >= TYPES {
            continue;
        }
        let n = unit::count(c).min(u16::from(DIGIT)) as u8;
        let dst = if unit::class(key) == 0 {
            &mut free
        } else {
            &mut held
        };
        dst[t] = dst[t].saturating_add(n).min(DIGIT);
    }
    (free, held)
}

/// A pool in the `pool` column's encoding: the unrestricted group `WUBRGC`,
/// then `,r` and the restricted group when one is non-empty.
pub(super) fn push_pool(out: &mut String, cells: &[u32; unit::CELLS]) {
    let (free, held) = pool_counts(cells);
    push_counts(out, &free);
    if held.iter().any(|&n| n != 0) {
        out.push_str(",r");
        push_counts(out, &held);
    }
}

fn push_counts(out: &mut String, counts: &[u8; TYPES]) {
    for &n in counts {
        let _ = write!(out, "{:x}", n.min(DIGIT));
    }
}

/// What one pool gained per type, restricted and unrestricted units together:
/// a step records the mana its activation made, and a restriction is a
/// property of the unit in the pool, not a different mana type (CR 106.6), so
/// a Powerstone's `{C}` is one `{C}` here. The `pool` field keeps the split.
pub(super) fn pool_delta(before: &[u32; unit::CELLS], after: &[u32; unit::CELLS]) -> [u8; TYPES] {
    let (bf, bh) = pool_counts(before);
    let (af, ah) = pool_counts(after);
    let mut out = [0u8; TYPES];
    for (i, d) in out.iter_mut().enumerate() {
        let was = bf[i].saturating_add(bh[i]);
        let now = af[i].saturating_add(ah[i]);
        *d = now.saturating_sub(was);
    }
    out
}

/// Whether the answer just applied took the frame out of its mana stage, so
/// that the same step's pool reading also has the payment in it.
pub(super) fn left_window(out: &Outcome, frame: u16) -> bool {
    match out {
        Outcome::Decision(next) => next.topic != Topic::Mana || next.frame != frame,
        Outcome::Over | Outcome::Halt(_) => true,
    }
}

/// Ops whose `ADD_MANA` may not run: a jump, or a loop that may run zero times
/// (CR 605.3a). Mirrors the engine's potential scan
/// (`gx_core::control::activate::potential`'s `is_flow_op`), which a parity
/// driver cannot reach.
fn is_flow(op: gx_prog::op::d02_ir_program_filters::Op) -> bool {
    use gx_prog::op::Opcode;
    op.is(Opcode::Jump)
        || op.is(Opcode::JumpIf)
        || op.is(Opcode::JumpIfNot)
        || op.is(Opcode::ForEachObj)
        || op.is(Opcode::ForEachSeat)
        || op.is(Opcode::ForEachIn)
        || op.is(Opcode::Next)
}

/// One `ADD_MANA` op's mana word, read the way the ability's own ops read it.
fn mana_word(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> Option<u32> {
    use gx_prog::op::{Arg, Instr, Opcode};
    if !op.is(Opcode::AddMana) {
        return None;
    }
    let ins = Instr::decode(op).ok()?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(usize::from(*k)).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// The mana one activation of `slot`'s ability `ability` adds, per type: the
/// constant `ADD_MANA` words of the ability the window really activated, with
/// a word of the colour the source chose resolved to that colour (CR 106.4,
/// 607.2). `None` when the yield is not settled before the ability runs (a
/// register amount, or a branch or loop over its `ADD_MANA`).
pub(super) fn ability_yield<P: Program>(
    book: &P,
    g: &mut St,
    slot: u16,
    ability: u8,
) -> Option<[u8; TYPES]> {
    let (card, face) = EmitStore::regions(g)
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))?;
    let ab = book.ability(card, face, ability)?;
    if ab.effect.ops.iter().any(|&op| is_flow(op)) {
        return None;
    }
    let chosen = gx_core::chosen::chosen_colour(g, usize::from(slot));
    let mut out = [0u8; TYPES];
    for &op in ab.effect.ops {
        if !op.is(gx_prog::op::Opcode::AddMana) {
            continue;
        }
        let w = mana_word(op, ab.effect.consts)?;
        let key = unit::key_of(w);
        let ty = match unit::ty(key) {
            unit::CHOSEN => chosen.filter(|&c| usize::from(c) < TYPES)?,
            t => t,
        };
        if usize::from(ty) >= TYPES {
            continue;
        }
        let n = ((w >> 16) & 0xff).min(u32::from(DIGIT)) as u8;
        out[usize::from(ty)] = out[usize::from(ty)].saturating_add(n).min(DIGIT);
    }
    Some(out)
}

/// Whether the yield the ability's words give is consistent with the pool it
/// left: a payment only takes units away, so no type gained more than it made.
pub(super) fn fits(made: &[u8; TYPES], seen: &[u8; TYPES]) -> bool {
    made.iter().zip(seen).all(|(&m, &s)| m >= s)
}

impl PayLog {
    /// The `steps` field: the mana steps and the non-mana parts in activation
    /// order, `-` when the window paid nothing from a source.
    fn steps_field(&self, out: &mut String) {
        out.clear();
        for (i, s) in self.steps[..usize::from(self.len)].iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            match s.kind {
                STEP_MANA => {
                    let _ = write!(out, "{:04x}/", s.arg);
                    push_counts(out, &s.mana);
                }
                STEP_TAP => {
                    let _ = write!(out, "~tap:{:04x}", s.arg);
                }
                STEP_EXILE => {
                    let _ = write!(out, "~exile:{:04x}", s.arg);
                }
                STEP_SAC => {
                    let _ = write!(out, "~sac:{:04x}", s.arg);
                }
                STEP_LIFE => {
                    let _ = write!(out, "~life:{}", s.arg);
                }
                _ => out.push_str("~unknown"),
            }
        }
        if out.is_empty() {
            out.push('-');
        }
    }

    /// The `cost` field: the locked cost after the hybrid and Phyrexian
    /// announcement, `GG/WUBRGC`.
    fn cost_field(&self, out: &mut String) {
        out.clear();
        let _ = write!(out, "{:02x}/", self.cost[7]);
        let mut counts = [0u8; TYPES];
        counts.copy_from_slice(&self.cost[..TYPES]);
        push_counts(out, &counts);
    }

    /// Gives back the line [`Self::close`] answered, so the next one reuses it.
    pub(super) fn recycle(&mut self, line: String) {
        self.rec_buf[3] = line;
    }

    /// Closes the open window and answers its `M` line (no trailing newline),
    /// or `None` when no window is open.
    fn close(&mut self, game: u32, pool: &[u32; unit::CELLS]) -> Option<String> {
        if !self.open {
            return None;
        }
        let mut buf = core::mem::take(&mut self.rec_buf);
        let [steps, cost, pool_field, line] = &mut buf;
        self.steps_field(steps);
        self.cost_field(cost);
        pool_field.clear();
        push_pool(pool_field, pool);
        if self.n_k != self.k {
            self.n_k = self.k;
            self.n = 0;
        }
        let rec = PayRec {
            game,
            k: self.k,
            seat: self.seat,
            purpose: self.purpose_at(self.frame),
            n: self.n,
            steps,
            cost,
            pool: pool_field,
            // XPAY5: always written by this driver, so a follower can always
            // compare; a record from an older leader simply has no trailer.
            offer: Some(&self.offer),
        };
        line.clear();
        let _ = write_pay(&rec, line);
        self.n = self.n.saturating_add(1);
        self.written += 1;
        if self.unnamed {
            self.unknown += 1;
        }
        self.clear_steps();
        let line = core::mem::take(line);
        self.rec_buf = buf;
        Some(line)
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// Emits the `Y` record (`--trace-verbose`): each seat's mana pool, in the
    /// `M` record's encoding, so a divergence can name floating mana.
    pub(super) fn emit_pools(&mut self) {
        if !self.out.verbose {
            return;
        }
        let mut line = String::new();
        for seat in 0..self.seats {
            if seat > 0 {
                line.push('\t');
            }
            let pool = gx_core::mana::pool(self.g, seat as u8);
            push_pool(&mut line, &pool);
        }
        self.out.pools(self.k, &line);
    }

    /// Emits the `L` record (`--trace-verbose`): each seat's hand refs (sorted)
    /// and library refs (top first), `hand;library`, so a divergence can name a
    /// hidden-zone difference. Side data: never in the rolling digest.
    pub(super) fn emit_zones(&mut self) {
        if !self.out.verbose {
            return;
        }
        let mut line = String::new();
        for seat in 0..self.seats {
            if seat > 0 {
                line.push('\t');
            }
            let (hand, lib) = {
                let r = EmitStore::regions(self.g);
                let seg = |z| zone::segment(r.order, r.zones, r.index, z).to_vec();
                (seg(zone::hand(seat)), seg(zone::library(seat)))
            };
            let mut refs = |slots: Vec<u16>| -> Vec<u16> {
                slots
                    .into_iter()
                    .filter_map(|s| self.refs.ref_of(self.g, s))
                    .collect()
            };
            let mut hand = refs(hand);
            hand.sort_unstable();
            let lib = refs(lib);
            for (i, list) in [hand, lib].iter().enumerate() {
                if i > 0 {
                    line.push(';');
                }
                for (j, r) in list.iter().enumerate() {
                    let _ = write!(line, "{}{r:x}", if j > 0 { "," } else { "" });
                }
            }
        }
        self.out.zones(self.k, &line);
    }

    /// Opens the payment log for the mana window posed by `d` (design 2: every
    /// window path takes this branch, the greedy fallback included). `codes`
    /// are the window's offered answers: XPAY5 reads the offered-source set
    /// off them at this first pose.
    pub(super) fn pay_open(&mut self, d: &Decision, codes: &[u32]) {
        if !self.pay.on() || (self.pay.open && self.pay.frame == d.frame) {
            return;
        }
        if self.pay.open && self.pay.frame != d.frame {
            // A window the driver never left: close it before the next one.
            self.pay_close();
        }
        let cost = self.locked_pips(d);
        let (mut set, mut text) = (
            core::mem::take(&mut self.pay.offer_set),
            core::mem::take(&mut self.pay.offer_buf),
        );
        self.offer_text_into(d, codes, &mut set, &mut text);
        self.pay.begin(d.frame, self.k, d.seat, cost, &text);
        (self.pay.offer_set, self.pay.offer_buf) = (set, text);
    }

    /// Closes the open window when the answer just applied took the frame out
    /// of its mana stage (the window paid, and the next decision is not part
    /// of it). The record's `pool` is read here, after the spend.
    pub(super) fn pay_left(&mut self, d: &Decision, out: &Outcome) {
        if !self.pay.on() || !self.pay.open {
            return;
        }
        if left_window(out, d.frame) {
            self.pay_close();
        }
    }

    /// Closes the open window once `out` leaves `frame` and its alt-pay pick list.
    pub(super) fn pay_left_frame(&mut self, frame: u16, out: &Outcome) {
        let in_pick = matches!(
            out,
            Outcome::Decision(n) if self.altpay_pick_kind(n).is_some_and(|k| k.1 == frame)
        );
        if self.pay.on() && self.pay.open && !in_pick && left_window(out, frame) {
            self.pay_close();
        }
    }

    /// Applies one answer to the mana window, recording what it paid with: the
    /// pool before and after an `Action::Mana`, or the part's name.
    pub(super) fn pay_step(
        &mut self,
        d: &Decision,
        idx: u16,
        codes: &[u32],
    ) -> Result<Outcome, StepError> {
        self.note_taking(d, codes.get(usize::from(idx)).copied().unwrap_or(0));
        if !self.pay.on() {
            return self.apply_native(d, idx);
        }
        let code = codes.get(usize::from(idx)).copied().unwrap_or(0);
        let Action::Mana { slot, ability } = decode(code) else {
            if convoke::is_code(code) || delve::is_code(code) {
                return self.apply_native(d, idx);
            }
            // Legacy per-object convoke/improvise tap (`convoke-per-object`).
            let tap = match decode(code) {
                Action::Choose { n } => {
                    let (slot, _) = convoke::decode(n);
                    (slot != 0).then_some(slot)
                }
                _ => None,
            };
            let tap = tap.and_then(|slot| self.refs.ref_of(self.g, slot));
            self.pay.note_other(tap);
            return self.apply_native(d, idx);
        };
        let seat = d.seat;
        let before = gx_core::mana::pool(self.g, seat);
        let out = self.apply_native(d, idx)?;
        let after = gx_core::mana::pool(self.g, seat);
        let seen = pool_delta(&before, &after);
        // The window usually comes back after an ability, and then the pool
        // difference is exactly what the step made. When the same answer also
        // paid the cost, the difference has the payment in it: take the
        // ability's own words instead, and keep them only while the pool
        // agrees. What cannot be named is `~unknown`, never a guess.
        let made = if left_window(&out, d.frame) {
            ability_yield(self.book, self.g, slot, ability).filter(|m| fits(m, &seen))
        } else {
            Some(seen)
        };
        let obj = self.refs.ref_of(self.g, slot);
        self.pay.note_mana(obj, made);
        self.pay_left(d, &out);
        Ok(out)
    }

    /// Closes the open window and writes its `M` record. Run after the answer
    /// that spent the mana: the pool the store holds then is the one the
    /// payment left. Does nothing without the flag or an open window, so a
    /// window that ended without `DONE` (a frame the engine rolled back) is
    /// closed here too, and a rolled-back one is dropped by [`Self::pay_discard`].
    pub(super) fn pay_close(&mut self) {
        if !self.pay.on() || !self.pay.open {
            return;
        }
        let pool = gx_core::mana::pool(self.g, self.pay.seat);
        if let Some(line) = self.pay.close(self.out.game_idx, &pool) {
            self.out.pay_line(&line);
            self.pay.recycle(line);
        }
    }

    /// Discards an open window without a record: a window that rolls back pays
    /// nothing and writes no `M` (design 6).
    pub(super) fn pay_discard(&mut self) {
        if self.pay.on() {
            self.pay.clear_steps();
        }
    }

    /// Notes the Grain Rule 10 code of a cast or activation the adapter just
    /// initiated, so its window's `M` record carries the same `purpose`.
    pub(super) fn pay_note_action(&mut self, purpose: u64) {
        if !self.pay.on() {
            return;
        }
        let r = EmitStore::regions(self.g);
        let Some(f) = frame_at(r.frames, r.control.used, r.control.top) else {
            return;
        };
        if matches!(f.kind, FrameKind::Cast | FrameKind::Activate) {
            self.pay.note_action(f.at, purpose);
        }
    }

    /// Notes the Grain Rule 10 code of the cast or activation the adapter just
    /// initiated, so the follower looks the leader's window up under the same
    /// `purpose` (design §4.3 step 1).
    pub(super) fn follow_note_action(&mut self, purpose: u64) {
        if !self.follow.on() {
            return;
        }
        let r = EmitStore::regions(self.g);
        let Some(f) = frame_at(r.frames, r.control.used, r.control.top) else {
            return;
        };
        if matches!(f.kind, FrameKind::Cast | FrameKind::Activate) {
            self.follow.note_action(f.at, purpose);
        }
    }

    /// Forgets the follower's open window when the driver moves on to a
    /// decision that is not part of it (the payment is over, or rolled back).
    pub(super) fn follow_left(&mut self) {
        if self.follow.on() {
            self.follow.clear();
        }
    }
}
