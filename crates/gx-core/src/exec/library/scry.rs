//! `SCRY n` and `SURVEIL n` (CR 701.22, 701.25): look at the top `n` cards of
//! your library, put any number of them on the bottom (scry) or into the
//! graveyard (surveil), and the rest back, in any order.
//!
//! One op, one run per decision. The `Resolve` frame restarts it at its own
//! pc after every answer, and the op's state is the word it keeps across a
//! suspension (`Exec::aux`, [`State`]):
//!
//! 1. First run (`aux` 0): `n` is the amount, at most the library's size;
//!    one `LookAt` row per card of the top `n` for the chooser (CR 701.22a:
//!    the chooser looks), then the `LIBRARY` choice of any number of them
//!    (min 0, max `n`): for scry the cards to put on the bottom, for surveil
//!    the cards to put into the graveyard. Zero does nothing (CR 701.22b).
//! 2. The answer is in set register `s0` (the picks, as slots). The cards
//!    left (and, for scry, the cards picked) go to one end each, and
//!    only where two or more cards go to the same end the chooser orders
//!    them: one `LIBRARY` choice (min = max = 1) per position, the last
//!    card of an end being no choice.
//!
//!    The library itself keeps what is answered so far: its top `n` cards
//!    stand as the **list** (the cards that stay, then the ones that go, each
//!    group with the ones already placed first), so no word has to hold an
//!    order. No other player learns it (CR 401.2): the cards are hidden from
//!    them before the first of them moves, and the card on top, which a
//!    player may have to play with revealed (CR 401.5), stays there until the
//!    last run; [`State::first`] is its place in the list.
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
//! Cost: one `LookAt` row per card, one `Choose` frame per decision, one
//! `LibraryOrder` row per ordering and two at most at the end; at most `n`
//! decisions, none when `n` is 0.

use core::ops::Range;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::emit::library_order::order_head;
use gx_state::event::emit::set_tail;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, Routine};
use crate::control::choose::kind;

/// The most cards one scry or surveil looks at: a choice counts its picks in a byte, and
/// [`State::keep`] needs a value that is no number.
const MOST: usize = 254;

/// [`State::keep`] while the first answer is not in.
const ASKED: u8 = u8::MAX;

/// A scry or surveil in progress (the word [`Exec::aux`] keeps), a byte each from the lowest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct State {
    /// Cards looked at.
    n: u8,
    /// How many of them stay on top, [`ASKED`] before the first answer.
    keep: u8,
    /// Orderings answered.
    j: u8,
    /// The place in the list of the card that is on top of the library, which stands there until the
    /// last run; the first card of the list stands in that place.
    first: u8,
}

impl State {
    /// The state a word keeps.
    pub const fn decode(w: u32) -> Self {
        let [n, keep, j, first] = w.to_le_bytes();
        Self { n, keep, j, first }
    }

    /// The word that keeps this state, never 0: `n` is at least 1.
    const fn encode(self) -> u32 {
        u32::from_le_bytes([self.n, self.keep, self.j, self.first])
    }

    /// Whether the first answer is in, so that orderings follow.
    pub const fn ordering(self) -> bool {
        self.keep != ASKED
    }

    /// The places in the list the next ordering picks from: the cards of the end it fills that are
    /// not placed yet, the first of them the place it fills. `None` once every end is ordered.
    ///
    /// An end of `m` cards needs `m - 1` orderings, and the cards of a surveil that leave are no end.
    fn pending(self, surveil: bool) -> Option<Range<usize>> {
        let (n, keep, j) = (self.n.into(), usize::from(self.keep), usize::from(self.j));
        let top = keep.saturating_sub(1);
        if j < top {
            return Some(j..keep);
        }
        let at = keep + j - top;
        (!surveil && at + 1 < n).then_some(at..n)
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
        // CR 608.2c: a surveil that looks at nothing keeps nothing on top.
        if surveil && self.aux == 0 {
            self.kept(c, 0);
        }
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
        if self.aux == 0 {
            return self.begin::<J, L, G>(g, d, log, (seat, count), (op, pc), seen(0));
        }
        let (stands, list, mut st) = self.placed(g, seat, surveil);
        if st.pending(surveil).is_some() {
            self.arrange::<J, L, G>(g, d, log, (seat, &mut st), (&stands, &list), pc)?;
            return self.ask(st, seat, pc, 1, 1);
        }
        // Done: a later `SCRY` in the routine starts afresh.
        self.aux = 0;
        if surveil {
            // Engine point (CR 701.25a, wrong): the cards put into the graveyard are counted.
            let gone = gx_state::mutant::on("surveil-kept-counts-the-gone");
            self.kept(c, if gone { st.n - st.keep } else { st.keep });
            self.collect::<J, L, G>(g, d, log, c, pc)?;
        }
        self.finish(g, (seat, st), surveil, (&stands, &list), pc)?;
        self.looked(seat, surveil, seen(st.n), pc)
    }

    /// Has the set register the high byte of operand `to` names, one past its number, collect the cards
    /// the last run's batch moves: those this surveil put away and no others (CR 701.25a, 608.2c). As
    /// `COLLECT_NEXT` does it, from the batch that is staged next.
    fn collect<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        to: Arg,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let Arg::Imm(r) = to else { return Ok(()) };
        // Engine point (CR 608.2c, wrong): the cards put away are not kept track of.
        let Some(s) = (r >> 8)
            .checked_sub(1)
            .filter(|_| !gx_state::mutant::on("surveil-forgets-the-gone"))
        else {
            return Ok(());
        };
        self.collect_from_next::<J, L, G>(g, d, log, (s, s, s as u8), pc, Opcode::Surveil)
    }

    /// Writes how many cards a surveil kept on top into the register its operand `to` names, if any
    /// (CR 701.25a).
    fn kept(&mut self, to: Arg, n: u8) {
        if let Arg::Imm(r) = to {
            self.set(Arg::Reg(r as u8), n.into());
        }
    }

    /// The first run: `seat` looks at the top `count` cards and is asked which of them go; `none` is how
    /// many an empty library's look says it was.
    fn begin<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (seat, count): (u8, u32),
        (op, pc): (Opcode, u16),
        none: u8,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        // CR 701.22b, 701.25c: a scry or surveil of 0 is no event at all.
        if count == 0 {
            return Ok(());
        }
        let count = if op == Opcode::Surveil && self.work.derive.prog.has_player_rules() {
            count.saturating_add(self.more(g, d, seat, pc)?)
        } else {
            count
        };
        // CR 614.1a: something else may be done in place of a scry.
        let what = u32::from(gx_prog::repl::qual::SCRIES) | count.min(0xffff) << 8;
        if op == Opcode::Scry && self.replaced(g, d, (0, seat, what), pc)? {
            return Ok(());
        }
        let top = Cards::top(g, seat, usize::try_from(count).unwrap_or(usize::MAX));
        if top.len > MOST {
            return Err(ExecError::Unsupported(op));
        }
        // CR 701.22d, 701.25d: an empty library is looked at and moved
        // nothing, but the player still scried or surveiled. Engine
        // point `look-empty-library-not-heard`: it is not heard.
        if top.len == 0 {
            if gx_state::mutant::on("look-empty-library-not-heard") {
                return Ok(());
            }
            return self.looked(seat, op == Opcode::Surveil, none, pc);
        }
        for &si in top.as_slice() {
            let o = object(g, si).ok_or(ExecError::Operand { pc, op })?;
            let ev = Event::new(K::LookAt, 0)
                .with_a(o.to_u32())
                .with_b(1 << seat);
            self.stage(ev, pc)?;
        }
        self.flush::<J, L, G>(g, d, log, pc)?;
        let st = State {
            n: top.len as u8,
            keep: ASKED,
            j: 0,
            first: 0,
        };
        self.ask(st, seat, pc, 0, st.n)
    }

    /// How many more cards `seat` looks at as it surveils: its rules add up (CR 701.25b). They are part of
    /// what it surveils, so a surveil of 0 has none (CR 701.25c). The player may look at them, and always does:
    /// put back as they lay they are cards not looked at, but for what the player knows.
    #[cold]
    #[inline(never)]
    fn more<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        seat: u8,
        pc: u16,
    ) -> Result<u32, ExecError>
    where
        G::Derived: Buffer,
    {
        use crate::control::player_rules::each_of;
        let mut n = 0u32;
        // Engine point (CR 701.25b): wrong, no rule adds a card.
        if gx_state::mutant::on("surveil-bonus-unread") {
            return Ok(n);
        }
        let chars = gx_view::derive::ViewId::Chars;
        (self.work.derive.pull(&*g, d, chars)).map_err(super::super::derive_err(pc))?;
        let of = (seat, gx_prog::player_rule::kind::SURVEIL_MORE);
        each_of(self.work.derive.prog, g, &d.view(), of, |r| {
            // Engine point (CR 701.25b): wrong, one such rule counts, however many there are.
            let one = gx_state::mutant::on("surveil-bonus-counts-once");
            n = if one { r.n.into() } else { n + u32::from(r.n) };
        });
        Ok(n)
    }

    /// The top cards of `seat`'s library, their list as the answer in `s0` leaves it, and the state then.
    fn placed<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        seat: u8,
        surveil: bool,
    ) -> (Cards, Cards, State) {
        // The list as the library holds it, and as the answer in `s0` leaves it.
        let mut st = State::decode(self.aux);
        let stands = Cards::top(g, seat, st.n.into());
        let mut list = stands.list(st);
        if let Some(end) = st.ordering().then(|| st.pending(surveil)).flatten() {
            // A seat that left picks none (CR 800.4a): the first card stays in the place.
            let picked = list
                .as_slice()
                .get(end.clone())
                .and_then(|c| c.iter().position(|&si| self.answered(g, si)))
                .unwrap_or(0);
            if let Some(c) = list.cards.get_mut(end.start..=end.start + picked) {
                c.rotate_right(1);
            }
            st.j += 1;
        } else {
            let mut split = Cards::NONE;
            for away in [false, true] {
                for &si in list.as_slice() {
                    if self.answered(g, si) == away {
                        split.push(si);
                    }
                }
                if !away {
                    st.keep = split.len as u8;
                }
            }
            list = split;
        }
        (stands, list, st)
    }

    /// Writes `list` into the library, where the cards of `stands` are its top: the card on top stays
    /// there, and its place in the list goes into `st`. The cards are hidden first ([`Self::hide`]).
    fn arrange<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (seat, st): (u8, &mut State),
        (stands, list): (&Cards, &Cards),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let top = stands.as_slice().first();
        let first = list.as_slice().iter().position(|si| Some(si) == top);
        st.first = first.unwrap_or(0) as u8;
        // Engine point (CR 401.2, 401.5, wrong): the card to be on top is there before the last answer.
        if gx_state::mutant::on("scry-top-changes-midway") {
            st.first = 0;
        }
        let to = list.list(*st);
        // Engine point (CR 401.2, wrong): who knew one of the cards sees where it stands for now.
        if !gx_state::mutant::on("scry-order-seen-midway") {
            self.hide(g, seat, stands.as_slice(), pc)?;
        }
        let same = |(a, b): (&u16, &u16)| a == b;
        let moved = (to.as_slice().iter().zip(stands.as_slice())).rposition(|x| !same(x));
        if let Some(last) = moved {
            self.order_row(seat, false, to.as_slice().get(..=last).unwrap_or(&[]), pc)?;
        }
        self.flush::<J, L, G>(g, d, log, pc)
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
        (seat, st): (u8, State),
        surveil: bool,
        (stands, list): (&Cards, &Cards),
        pc: u16,
    ) -> Result<(), ExecError> {
        let (keep, away) = list
            .as_slice()
            .split_at_checked(st.keep.into())
            .unwrap_or_default();
        // The cards that stay move to the top only when their order is
        // not the order they already hold (the rows below close up the
        // gaps the cards that leave make).
        let mut left = stands.as_slice().iter();
        let ordered = keep.iter().all(|si| left.any(|x| x == si));
        // Engine point `surveil-ignores-top-order` (CR 701.25a): the kept
        // cards stay in the order they were looked at.
        if !ordered && !gx_state::mutant::on("surveil-ignores-top-order") {
            self.order_row(seat, false, keep, pc)?;
        }
        if surveil {
            for &si in away {
                self.graveyard(g, si, pc)?;
            }
        } else if !away.is_empty() {
            self.order_row(seat, true, away, pc)?;
        }
        let back = if surveil { keep } else { list.as_slice() };
        if back.len() > 1 {
            self.hide(g, seat, back, pc)?;
        }
        Ok(())
    }

    /// Hides each of `cards`, put back out of sight, from the players who knew it,
    /// but for `seat`, who put it there, and who controls them (CR 401.2, 724.4).
    fn hide<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        seat: u8,
        cards: &[u16],
        pc: u16,
    ) -> Result<(), ExecError> {
        // Engine point (CR 401.2, wrong): who knew the cards still does.
        if gx_state::mutant::on("scry-order-seen-by-all") {
            return Ok(());
        }
        for &si in cards {
            let r = g.regions();
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            let others = s.known & !zone::widen_seat(seat, r.seat_facts);
            if others != 0
                && let Some(o) = object(g, si)
            {
                let ev = Event::new(K::Conceal, 0).with_a(o.to_u32());
                self.stage(ev.with_b(u32::from(others)), pc)?;
            }
        }
        Ok(())
    }

    /// Stages one `LibraryOrder` row of `cards`.
    fn order_row(
        &mut self,
        seat: u8,
        bottom: bool,
        cards: &[u16],
        pc: u16,
    ) -> Result<(), ExecError> {
        let at = self.payload;
        let words = self
            .work
            .payload
            .get_mut(at..at + 1 + cards.len())
            .ok_or(ExecError::Staging(pc))?;
        let Some((head, slots)) = words.split_first_mut() else {
            return Err(ExecError::Staging(pc));
        };
        *head = order_head(cards.len() as u8, bottom);
        slots.copy_from_slice(cards);
        let ev = Event::new(K::LibraryOrder, 0)
            .with_seat(seat)
            .with_c(at as u32);
        self.stage(ev, pc)?;
        self.payload += 1 + cards.len();
        Ok(())
    }

    /// Stages the move of the card in slot `si` to its owner's graveyard.
    fn graveyard<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        si: u16,
        pc: u16,
    ) -> Result<(), ExecError> {
        let bad = ExecError::Operand {
            pc,
            op: Opcode::Surveil,
        };
        let s = g.regions().slots.get(usize::from(si)).copied().ok_or(bad)?;
        let o = object(g, si).ok_or(bad)?;
        let to = zone::graveyard(usize::from(s.owner()));
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
        self.stage(ev, pc)
    }

    /// Whether the answer in set register `s0` names the card in slot `si`.
    fn answered<G: EmitStore + ?Sized>(&self, g: &mut G, si: u16) -> bool {
        self.sets.is_some_and(|at| {
            let reg = usize::from(at) + set_tail::SETS;
            let byte = g.regions().frames.get(reg + usize::from(si) / 8);
            byte.is_some_and(|b| b & (1 << (si % 8)) != 0)
        })
    }
}

/// The card in slot `si`, as the object it is now.
fn object<G: EmitStore + ?Sized>(g: &mut G, si: u16) -> Option<ObjRef> {
    let s = g.regions().slots.get(usize::from(si))?;
    Some(ObjRef {
        slot: si,
        incarnation: s.incarnation,
    })
}

/// The cards the choice that the state word `aux` of a scry or a surveil by `seat` poses offers.
pub(crate) fn offered<G: EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    aux: u32,
    surveil: bool,
) -> Cards {
    let st = State::decode(aux);
    let list = Cards::top(g, seat, st.n.into()).list(st);
    let mut out = Cards::NONE;
    let end = if st.ordering() {
        st.pending(surveil).unwrap_or(0..0)
    } else {
        0..list.len
    };
    for &si in list.as_slice().get(end).unwrap_or(&[]) {
        out.push(si);
    }
    out
}

/// Cards of a library by their slots, in an order.
#[derive(Clone, Copy)]
pub(crate) struct Cards {
    cards: [u16; MOST + 1],
    len: usize,
}

impl Cards {
    const NONE: Self = Self {
        cards: [0; MOST + 1],
        len: 0,
    };

    /// The top `n` cards of `seat`'s library, all of them when it holds fewer.
    pub fn top<G: EmitStore + ?Sized>(g: &mut G, seat: u8, n: usize) -> Self {
        let r = g.regions();
        let lib = (zone::library(usize::from(seat)), r.n);
        let mut t = Self::NONE;
        for s in zone::cards(r.order, r.zones, r.index, r.slots, lib).take(n) {
            t.push(s);
        }
        t
    }

    fn push(&mut self, s: u16) {
        if let Some(x) = self.cards.get_mut(self.len) {
            *x = s;
            self.len += 1;
        }
    }

    /// The cards of the library's top as the list of `st`, and a list as they stand in the library:
    /// the card on top and the first of the list change places.
    fn list(mut self, st: State) -> Self {
        if usize::from(st.first) < self.len {
            self.cards.swap(0, st.first.into());
        }
        self
    }

    /// The cards, in their order.
    pub fn as_slice(&self) -> &[u16] {
        self.cards.get(..self.len).unwrap_or(&[])
    }
}
