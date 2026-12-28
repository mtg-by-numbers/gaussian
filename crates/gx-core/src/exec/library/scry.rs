//! `SCRY n` and `SURVEIL n` (CR 701.22, 701.25): look at the top `n` cards of
//! your library, put any number of them on the bottom (scry) or into the
//! graveyard (surveil), and the rest back, in any order.
//!
//! One op, one run per decision. The `Resolve` frame restarts it at its own
//! pc after every answer, and the op's state is the word it keeps across a
//! suspension (`Exec::aux`, [`State`]):
//!
//! 1. First run (`aux` 0): `n` is the amount, at most the library's size
//!    and [`MAX_N`]; one `LookAt` row per card of the top `n` for the
//!    chooser (CR 701.22a: the chooser looks), then the `LIBRARY` choice of
//!    any number of them (min 0, max `n`): for scry the cards to put on the
//!    bottom, for surveil the cards to put into the graveyard. Zero does
//!    nothing (CR 701.22b).
//! 2. The answer is in set register `s0` (the picks, as slots). The cards
//!    left (and, for scry, the cards picked) go to one end each, and
//!    only where two or more cards go to the same end the chooser orders
//!    them: one `LIBRARY` choice (min = max = 1) per position, the last
//!    card of an end being no choice. Each pick lands in `s0` and is kept
//!    here as a position in the top `n` (3 bits).
//! 3. Last run: one batch: a `LibraryOrder` row per end that moves (CR
//!    701.22a, a reorder that is no shuffle and no zone change), and, for
//!    surveil, a `ZoneMove` to the graveyard of each picked card (CR
//!    701.25a: it is put there, so "put into a graveyard" is heard), then
//!    the `Act` of `SCRIED` or `SURVEILED` (CR 701.22d, 701.25d). An empty
//!    library stages that `Act` alone on the first run; 0 stages nothing.
//!
//!    The player says how many cards went to each end, not which (CR 401.2, 701.22a): of two or more
//!    cards put back, a card some other player knew is no longer known to them (one `Conceal` row).
//!    One card alone, put back, stays known: they see where it went.
//!
//! Cost: one `LookAt` row per card, one `Choose` frame per decision and
//! two rows at most at the end; at most `n` decisions, none when `n` is 0.

use gx_prog::op::{Instr, Opcode};
use gx_state::event::emit::library_order::order_head;
use gx_state::event::emit::set_tail;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, Routine};
use crate::control::choose::kind;

/// The most cards one scry or surveil looks at: the state word holds the
/// picks of five orderings (3 bits a position) beside the rest of it.
pub const MAX_N: usize = 6;

/// A scry or surveil in progress (the word [`Exec::aux`] keeps).
///
/// | bits | field |
/// |---|---|
/// | 0 to 2 | `n`, the cards looked at |
/// | 3 to 8 | `a`, the picked cards of the first answer, as positions in the top `n` |
/// | 9 | `ordering`: the first answer is in |
/// | 10 to 12 | `j`, the orderings answered |
/// | 13 to 27 | the orderings answered, a position each (3 bits) |
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct State {
    /// Cards looked at.
    pub n: u8,
    /// The first answer: positions (bit `p` is the `p`th card from the top).
    pub a: u8,
    /// The first answer is in; orderings follow.
    pub ordering: bool,
    /// Orderings answered.
    pub j: u8,
    /// The answered orderings, 3 bits each, the first in the low bits.
    pub picks: u16,
}

impl State {
    /// The state a word keeps.
    pub const fn decode(w: u32) -> Self {
        Self {
            n: (w & 7) as u8,
            a: (w >> 3 & 0x3f) as u8,
            ordering: w >> 9 & 1 != 0,
            j: (w >> 10 & 7) as u8,
            picks: (w >> 13 & 0x7fff) as u16,
        }
    }

    /// The word that keeps this state.
    pub const fn encode(self) -> u32 {
        self.n as u32
            | (self.a as u32) << 3
            | (self.ordering as u32) << 9
            | (self.j as u32) << 10
            | (self.picks as u32) << 13
    }

    /// Every position looked at.
    pub const fn full(self) -> u8 {
        ((1u16 << self.n) - 1) as u8
    }

    /// The two ends, as position masks: the cards that stay on top and the
    /// cards the first answer picked (to the bottom for scry; for surveil
    /// they leave, so they are no end).
    const fn ends(self, surveil: bool) -> [u8; 2] {
        [self.full() & !self.a, if surveil { 0 } else { self.a }]
    }

    /// Orderings an end of `m` cards needs: all but the last.
    const fn need(m: u32) -> u8 {
        m.saturating_sub(1) as u8
    }

    /// The position the `i`th ordering answered named.
    const fn pick_at(self, i: u8) -> u8 {
        (self.picks >> (3 * i) & 7) as u8
    }

    /// The positions the first `j` orderings named.
    fn used(self) -> u8 {
        (0..self.j).fold(0u8, |m, i| m | 1 << self.pick_at(i))
    }

    /// The candidates of the next ordering, as positions: the cards of the
    /// end that ordering fills not yet placed. `None` once every end is
    /// ordered.
    pub fn pending(self, surveil: bool) -> Option<u8> {
        let [top, bottom] = self.ends(surveil);
        let first = Self::need(top.count_ones());
        let end = if self.j < first {
            top
        } else if self.j < first + Self::need(bottom.count_ones()) {
            bottom
        } else {
            return None;
        };
        Some(end & !self.used())
    }

    /// The state after an ordering named position `p`, or the lowest
    /// candidate when it names none (a seat that left, CR 800.4a).
    pub fn answered(self, cand: u8, p: Option<u8>) -> Self {
        let p = p
            .filter(|&p| cand >> p & 1 != 0)
            .or_else(|| (cand != 0).then(|| cand.trailing_zeros() as u8))
            .unwrap_or(0);
        Self {
            picks: self.picks | u16::from(p) << (3 * self.j),
            j: self.j + 1,
            ..self
        }
    }

    /// An end's cards in their final order: the orderings answered inside
    /// the end, then the rest from the top. `out` takes the positions.
    fn order(self, end: u8, out: &mut [u8; MAX_N]) -> usize {
        let (mut k, mut left) = (0, end);
        for i in 0..self.j {
            let p = self.pick_at(i);
            if left >> p & 1 != 0 {
                if let Some(o) = out.get_mut(k) {
                    *o = p;
                    k += 1;
                }
                left &= !(1 << p);
            }
        }
        for p in 0..self.n {
            if left >> p & 1 != 0
                && let Some(o) = out.get_mut(k)
            {
                *o = p;
                k += 1;
            }
        }
        k
    }
}

/// How many cards a scry or surveil of `count` looks at: `count`; one of 0
/// does nothing (CR 701.22b, 701.25c).
fn looked(count: u32, surveil: bool) -> u32 {
    // Engine points (CR 701.22b, 701.25c): wrong, a scry or surveil of 0
    // looks at one card.
    let zero_looks = if surveil {
        gx_state::mutant::on("surveil-zero-looks")
    } else {
        gx_state::mutant::on("scry-zero-looks")
    };
    if count == 0 && zero_looks { 1 } else { count }
}

impl Exec<'_> {
    /// Runs `SCRY` or `SURVEIL`.
    pub(super) fn scry_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let surveil = op == Opcode::Surveil;
        let bad = ExecError::Operand { pc, op };
        let [a, b, c] = ins.args;
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(owner) = self.val(routine, a, pc, op)? else {
            return Ok(());
        };
        let seat = Self::seat(g, owner, pc, op)?;
        // CR 800.4a, 101.3: a player who has left has no library to look at, and the rest of a
        // look they had begun ends with them.
        if super::super::each::left(g, seat) {
            self.aux = 0;
            return Ok(());
        }
        // Your own library, chosen by you (the lowering emits nothing else).
        if !surveil && self.val(routine, c, pc, op)? != Some(owner) {
            return Err(ExecError::Unsupported(op));
        }
        let Some(count) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        let count = super::super::amount(count); // CR 107.1b: a negative count is 0
        let count = looked(count, surveil);
        // Engine point (CR 701.22a): it says it looked at the number named, not at the cards there were.
        let seen = |n: u8| match gx_state::mutant::on("scry-amount-is-the-number-named") {
            true => count.min(0xff) as u8,
            false => n,
        };
        let tail = usize::from(self.sets.ok_or(bad)?);
        if g.regions()
            .frames
            .get(tail + set_tail::K)
            .is_none_or(|&k| k == 0)
        {
            return Err(bad);
        }
        let top = Self::top(g, seat, usize::from(count.min(0xff) as u8));
        let st = if self.aux == 0 {
            if count as usize > MAX_N {
                return Err(ExecError::Unsupported(op));
            }
            // CR 701.22b, 701.25c: a scry or surveil of 0 is no event at all.
            if count == 0 {
                return Ok(());
            }
            // CR 701.22d, 701.25d: an empty library is looked at and moved
            // nothing, but the player still scried or surveiled. Engine
            // point `look-empty-library-not-heard`: it is not heard.
            if top.is_empty() {
                if gx_state::mutant::on("look-empty-library-not-heard") {
                    return Ok(());
                }
                return self.looked(seat, surveil, seen(0), pc);
            }
            for &si in top.as_slice() {
                let inc = g
                    .regions()
                    .slots
                    .get(usize::from(si))
                    .map(|s| s.incarnation)
                    .ok_or(bad)?;
                let o = ObjRef {
                    slot: si,
                    incarnation: inc,
                };
                let ev = Event::new(K::LookAt, 0)
                    .with_a(o.to_u32())
                    .with_b(1 << seat);
                self.stage(ev, pc)?;
            }
            self.flush::<J, L, G>(g, d, log, pc)?;
            let st = State {
                n: top.len() as u8,
                ..State::default()
            };
            return self.ask(st, seat, pc, 0, st.n);
        } else {
            State::decode(self.aux)
        };
        // An answer is in `s0`: the first, or one ordering.
        let st = if st.ordering {
            let cand = st.pending(surveil).unwrap_or(0);
            let p = self
                .answer(g, &top)
                .into_iter()
                .find(|&p| cand >> p & 1 != 0);
            st.answered(cand, p)
        } else {
            let a = self
                .answer(g, &top)
                .into_iter()
                .fold(0u8, |m, p| m | 1 << p);
            State {
                a,
                ordering: true,
                ..st
            }
        };
        if st.pending(surveil).is_some() {
            return self.ask(st, seat, pc, 1, 1);
        }
        // Done: a later `SCRY` in the routine starts afresh.
        self.aux = 0;
        self.finish(g, seat, st, surveil, &top, pc)?;
        self.looked(seat, surveil, seen(st.n), pc)
    }

    /// Stages the `Act` that says `seat` scried or surveiled, after the
    /// rows that moved the cards (CR 701.22d, 701.25d), and at how many cards `n` they looked.
    fn looked(&mut self, seat: u8, surveil: bool, n: u8, pc: u16) -> Result<(), ExecError> {
        use gx_state::event::emit::act_kind::{SCRIED, SURVEILED};
        let ev = Event::new(K::Act, 0)
            .with_seat(seat)
            .with_b(u32::from(n))
            .with_cause(if surveil { SURVEILED } else { SCRIED });
        self.stage(ev, pc)
    }

    /// Keeps `st` and stops the run with the `LIBRARY` choice of `min` to
    /// `max`, at this same op.
    fn ask(&mut self, st: State, seat: u8, pc: u16, min: u8, max: u8) -> Result<(), ExecError> {
        self.aux = st.encode();
        // The op restarts as itself, not as a finished one.
        self.iter = 0;
        Err(ExecError::Choose {
            pc,
            kind: kind::LIBRARY,
            seat,
            min,
            max,
            reg: 0,
        })
    }

    /// The last run: the rows that put every card where it goes.
    fn finish<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        seat: u8,
        st: State,
        surveil: bool,
        top: &Top,
        pc: u16,
    ) -> Result<(), ExecError> {
        let [keep, away] = st.ends(surveil);
        let mut buf = [0u8; MAX_N];
        // The cards that stay move to the top only when their order is
        // not the order they already hold (the rows below close up the
        // gaps the cards that leave make).
        let k = st.order(keep, &mut buf);
        let ordered = buf
            .get(..k)
            .is_some_and(|o| o.windows(2).all(|w| w.first() < w.get(1)));
        // Engine point `surveil-ignores-top-order` (CR 701.25a): the kept
        // cards stay in the order they were looked at.
        if !ordered && !gx_state::mutant::on("surveil-ignores-top-order") {
            self.order_row(seat, false, buf.get(..k).unwrap_or(&[]), top, pc)?;
        }
        if surveil {
            for p in 0..st.n {
                if st.a >> p & 1 != 0 {
                    self.graveyard(g, top, p, pc)?;
                }
            }
        } else if away != 0 {
            let k = st.order(away, &mut buf);
            self.order_row(seat, true, buf.get(..k).unwrap_or(&[]), top, pc)?;
        }
        let back = if surveil { keep } else { st.full() };
        // Engine point `scry-order-seen-by-all` (CR 401.2): who knew the cards still does.
        if back.count_ones() > 1 && !gx_state::mutant::on("scry-order-seen-by-all") {
            self.hide_order(g, seat, back, top, pc)?;
        }
        Ok(())
    }

    /// Hides each card at the positions `back`, put back out of sight, from the players who knew it,
    /// but for `seat`, who put it there, and who controls them (CR 401.2, 724.4).
    fn hide_order<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        seat: u8,
        back: u8,
        top: &Top,
        pc: u16,
    ) -> Result<(), ExecError> {
        for (p, &si) in top.as_slice().iter().enumerate() {
            let r = g.regions();
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            let others = s.known & !zone::widen_seat(seat, r.seat_facts);
            if back >> p & 1 != 0 && others != 0 {
                let o = ObjRef {
                    slot: si,
                    incarnation: s.incarnation,
                };
                let ev = Event::new(K::Conceal, 0).with_a(o.to_u32());
                self.stage(ev.with_b(u32::from(others)), pc)?;
            }
        }
        Ok(())
    }

    /// Stages one `LibraryOrder` row of the cards at `positions`.
    fn order_row(
        &mut self,
        seat: u8,
        bottom: bool,
        positions: &[u8],
        top: &Top,
        pc: u16,
    ) -> Result<(), ExecError> {
        let at = self.payload;
        let words = self
            .work
            .payload
            .get_mut(at..at + 1 + positions.len())
            .ok_or(ExecError::Staging(pc))?;
        let Some((head, slots)) = words.split_first_mut() else {
            return Err(ExecError::Staging(pc));
        };
        *head = order_head(positions.len() as u8, bottom);
        for (w, &p) in slots.iter_mut().zip(positions) {
            *w = top.slot(p).ok_or(ExecError::Operand {
                pc,
                op: Opcode::Scry,
            })?;
        }
        let ev = Event::new(K::LibraryOrder, 0)
            .with_seat(seat)
            .with_c(at as u32);
        self.stage(ev, pc)?;
        self.payload += 1 + positions.len();
        Ok(())
    }

    /// Stages the move of the card at position `p` to its owner's graveyard.
    fn graveyard<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        top: &Top,
        p: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let bad = ExecError::Operand {
            pc,
            op: Opcode::Surveil,
        };
        let si = top.slot(p).ok_or(bad)?;
        let s = g.regions().slots.get(usize::from(si)).copied().ok_or(bad)?;
        let o = ObjRef {
            slot: si,
            incarnation: s.incarnation,
        };
        let to = zone::graveyard(usize::from(s.owner()));
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
        self.stage(ev, pc)
    }

    /// The positions in the top cards that the answer in set register `s0`
    /// holds, in position order.
    fn answer<G: EmitStore + ?Sized>(&mut self, g: &mut G, top: &Top) -> Picks {
        let mut out = Picks::default();
        let Some(at) = self.sets else {
            return out;
        };
        let reg = usize::from(at) + set_tail::SETS;
        let frames = &g.regions().frames;
        for (p, &si) in top.as_slice().iter().enumerate() {
            let hit = frames
                .get(reg + usize::from(si) / 8)
                .is_some_and(|b| b & (1 << (si % 8)) != 0);
            if hit {
                out.push(p as u8);
            }
        }
        out
    }

    /// The top `n` cards of `seat`'s library (fewer when it holds fewer).
    fn top<G: EmitStore + ?Sized>(g: &mut G, seat: u8, n: usize) -> Top {
        let r = g.regions();
        let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
        let mut t = Top::default();
        for &s in lib.iter().take(n.min(MAX_N)) {
            t.push(s);
        }
        t
    }
}

/// The top cards' slots, by position.
#[derive(Clone, Copy, Default)]
pub(crate) struct Top {
    slots: [u16; MAX_N],
    len: u8,
}

impl Top {
    fn push(&mut self, s: u16) {
        if let Some(x) = self.slots.get_mut(usize::from(self.len)) {
            *x = s;
            self.len += 1;
        }
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn len(&self) -> usize {
        usize::from(self.len)
    }

    fn as_slice(&self) -> &[u16] {
        self.slots.get(..usize::from(self.len)).unwrap_or(&[])
    }

    fn slot(&self, p: u8) -> Option<u16> {
        self.as_slice().get(usize::from(p)).copied()
    }
}

/// Positions an answer named, at most [`MAX_N`].
#[derive(Clone, Copy, Default)]
struct Picks {
    at: [u8; MAX_N],
    len: u8,
}

impl Picks {
    fn push(&mut self, p: u8) {
        if let Some(x) = self.at.get_mut(usize::from(self.len)) {
            *x = p;
            self.len += 1;
        }
    }
}

impl IntoIterator for Picks {
    type Item = u8;
    type IntoIter = core::iter::Take<core::array::IntoIter<u8, MAX_N>>;
    fn into_iter(self) -> Self::IntoIter {
        self.at.into_iter().take(usize::from(self.len))
    }
}
