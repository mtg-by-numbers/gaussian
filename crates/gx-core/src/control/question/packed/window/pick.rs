//! `gx-core::control::question::packed::window::pick`: which objects the cost of a mana ability may take
//! while another cost is being paid (CR 601.2g, 602.2b, 605.3a, 118.3).
//!
//! The ability is under way: its mana cost, its `{T}` and the parts of its cost before this one are paid.
//! What is left of it is a row of its own, which is used first and once. The question for each object is
//! whether everything can be paid for in some way that begins with that row and takes the object.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "The way out".

use gx_prog::part::Does as Part;

use super::*;
use crate::payment::table::ROWS;

/// Objects by slot, a bit each.
type Slots = [u32; SLOT_WORDS];

/// Of `cands`, the objects that part `part` of the cost of the mana ability `ab` in frame `f` can take
/// next with `done` taken: those after which the payment around it surely cannot be finished, and those of
/// which the search does not know. `None` where it is not asked: `f` stands in no payment, or what is left
/// of the ability is no row.
pub(in crate::control) fn dead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, part, done): (&Ability<'_>, usize, u16),
    cands: &Slots,
) -> Option<(Slots, Slots)> {
    around(cx, f).ok()??;
    let mut w = Window::read(cx, f).ok()?;
    let rows = w.rest(cx, f, (ab, part, done))?;
    let (mut no, mut open) = ([0; SLOT_WORDS], [0; SLOT_WORDS]);
    for slot in (0..32 * SLOT_WORDS as u16).filter(|&s| hand::has(cands, s)) {
        match w.begins(rows, slot) {
            Some(true) => {}
            Some(false) => hand::mark(&mut no, slot),
            None => hand::mark(&mut open, slot),
        }
    }
    Some((no, open))
}

impl Window {
    /// Puts what is still to be paid for the ability `ab` of frame `f` into the table, and says which rows
    /// that is.
    fn rest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        (ab, part, done): (&Ability<'_>, usize, u16),
    ) -> Option<u64> {
        let me = announced(cx, f).ok()?;
        // The rows it has for any other use stay as they are.
        let mut own = self.b;
        let rows = rows_of(cx, &mut own, (me.slot, me.ability), false).ok()?;
        let mut out = 0;
        for k in (0..ROWS).rev().filter(|k| rows >> k & 1 != 0) {
            let r = own.seat.row.get(k)?;
            let mut left = unpaid(r, ab.costs.get(..part)?, done)?;
            left.add = match own.seat.adds(r) {
                Some(y) => self.b.seat.yields_at(y)?,
                None => 0,
            };
            self.insert(k + 1, left)?;
            out = make_room(out, k + 1) | 1 << (k + 1);
        }
        self.begun.last |= out;
        (out != 0).then_some(out)
    }

    /// Makes `r` the row at place `at`, and moves those from there on up.
    fn insert(&mut self, at: usize, r: Row) -> Option<()> {
        let to = self
            .b
            .seat
            .row
            .get_mut(at..=usize::from(self.b.seat.rows))?;
        to.rotate_right(1);
        *to.first_mut()? = r;
        self.b.seat.rows += 1;
        self.b.help = make_room(self.b.help, at);
        self.begun.last = make_room(self.begun.last, at);
        for rows in &mut self.begun.rows {
            *rows = make_room(*rows, at);
        }
        Some(())
    }

    /// Whether everything can be paid for in a way that begins with one of `rows` and takes the object in
    /// `slot` for it; `None` where the search does not know, or no such row takes it.
    fn begins(&self, rows: u64, slot: u16) -> Option<bool> {
        let (b, x) = (&self.b, bit(place(&self.b.seat, slot)?));
        let mut mine = b.seat.rows().iter().enumerate();
        if !mine.any(|(k, r)| rows >> k & 1 != 0 && b.seat.can_pick(r, &b.state) & x != 0) {
            return None;
        }
        let first = First { rows, with: x };
        match self.ask_records(b, Some(first)) {
            Answer::Yes => Some(true),
            Answer::No => Some(false),
            Answer::Limit(_) => None,
        }
    }
}

/// `rows` with room for one at `at`, which is not in it.
const fn make_room(rows: u64, at: usize) -> u64 {
    let below = (1 << at) - 1;
    rows & below | (rows & !below) << 1
}

/// What is left of `r` once its mana cost, its `{T}` and the parts `paid` are paid, and `done` picks of the
/// next one are made; `None` where a row does not tell.
fn unpaid(r: &Row, paid: &[gx_prog::spell::Leg], done: u16) -> Option<Row> {
    let mut left = Row {
        fee: 0,
        n: r.n.checked_sub(u8::try_from(done).ok()?)?,
        flags: r.flags & !flag::TAP,
        ..*r
    };
    for l in paid {
        match l.part().does {
            Part::Life if !r.has(flag::HURTS) => left.life = 0,
            Part::Mark | Part::Energy | Part::Take => {
                (left.cell, left.uses) = (0, 0);
                left.flags &= !flag::ENERGY;
            }
            Part::Life | Part::Test | Part::Nothing => {}
            _ => return None,
        }
    }
    Some(left)
}
