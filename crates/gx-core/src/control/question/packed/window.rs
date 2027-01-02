//! `gx-core::control::question::packed::window`: an answer to a payment that is taken, and whether the
//! payment can still be finished (CR 601.2g, 602.2b, 605.3a).
//!
//! [`Window::read`] finds the payment that frame stands in, from the innermost mana ability under way to
//! the play around them all, and reads it once. [`Window::after`] is the one question: with the answer
//! taken, is there still a way to pay for everything that is under way? No kind of cost is named here: the
//! rows of the table say what an ability costs and gives.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The way out".

use super::log::{self, Rec, Units};
use super::steps::{ask_after, ask_next};
use super::*;
use crate::payment::board::shifted;
use crate::payment::search::{Answer, BEGUN, First, Next, Why};
use crate::payment::table::{Fee, Goes, PLAIN};
use activate::{flag as frame_flag, stage};
use gx_prog::spell::GENERIC;

pub mod pick;

/// Plain sources that were asked about, by the position after them.
const ASKED: usize = 8;

/// An answer that a payment can be given.
#[derive(Clone, Copy, Debug)]
pub enum Does {
    /// Ability `.1` of the permanent in slot `.0` is announced. What pays for its mana cost is in the pool or
    /// made after that (CR 602.2b).
    Mana(u16, u8),
    /// A permanent is tapped to help pay (CR 702.51a), whichever.
    Help,
    /// A card of the graveyard pays (CR 702.66a), whichever.
    Delve,
    /// The ability on top adds the unit `.0`, and may then add the units `.1`.
    Unit(u32, Option<Yield>),
}

/// The mana abilities under way as rows of a board, the outermost first.
#[derive(Clone, Copy, Debug, Default)]
pub struct Begun {
    rows: [u64; BEGUN],
    /// [`Next::beside`].
    beside: [u64; BEGUN],
    n: usize,
    /// The last is announced now.
    fresh: bool,
    /// Those that nobody uses again.
    last: u64,
}

impl Begun {
    /// What a way has to hold that begins with `first`.
    pub fn next(&self, first: Option<First>) -> Next<'_> {
        Next {
            first,
            begun: self.rows.get(..self.n).unwrap_or(&[]),
            beside: self.beside.get(..self.n).unwrap_or(&[]),
            fresh: self.fresh,
            last: self.last,
            gone: 0,
        }
    }

    fn push(&mut self, r: Rows) -> Result<(), Left> {
        *self.rows.get_mut(self.n).ok_or(Left::Room)? = r.all;
        *self.beside.get_mut(self.n).ok_or(Left::Room)? = r.beside;
        self.n += 1;
        self.last |= r.last;
        Ok(())
    }

    /// The rows from `at` on have moved up ([`Board::put_row`]).
    fn shift(&mut self, at: usize) {
        let all = self.rows.iter_mut().chain(&mut self.beside);
        for rows in all.chain([&mut self.last]) {
            *rows = shifted(*rows, at);
        }
    }
}

/// A mana ability announced and not paid for yet: its source, its place there, its locked mana cost.
#[derive(Clone, Copy, Debug, Default)]
pub struct Under {
    slot: u16,
    ability: u8,
    fee: Pips,
    /// Its X, if it has one and that is announced (CR 107.3a).
    x: Option<u8>,
}

/// Whether a wrong engine is on but one of the search itself: each other is a wrong count or a wrong judge, whose
/// scenario needs their answers alone.
#[inline]
pub fn stands_down() -> bool {
    let own = [
        "mana-ability-x-between-unjudged",
        "pay-window-lists-what-it-pays-for",
        "graveyard-parts-share-a-kind",
        "counters-among-needs-untapped",
        "search-taps-nothing-for-an-untap-cost",
        "fees-share-beside-restricted-mana",
        "cost-group-of-the-graveyard-is-of-now",
        "cast-from-elsewhere-unasked",
        "counter-cost-asked-apart",
        "counter-part-not-asked",
        "counters-sum-read-once",
        "pool-with-the-mana-pays-all",
        "card-given-up-pays-as-the-source",
        "cost-measures-sizes-of-now",
        "mana-spending-locked-with-the-total",
        "mana-pick-asks-the-records-alone",
        "pay-window-step-taken-after-the-lands",
        "pay-window-count-ends-unseen",
        "mana-abilities-begun-in-any-order",
        "delve-before-the-other-costs",
        "search-buries-what-is-exiled",
        "steps-that-an-open-row-sees-are-open",
        "open-row-sees-no-difference",
        "judge-any-life-in-doubt",
        "judge-others-own-size-in-doubt",
        "judge-life-of-others-unfelt",
    ];
    gx_state::mutant::any() && !gx_state::mutant::one_of(&own)
}

/// The rows of `b` that remove `x` counters, a bit each.
fn of_x(b: &Board, x: u8) -> u64 {
    let rows = b.seat.rows().iter().enumerate();
    let of = rows.filter(|(_, r)| r.uses == x && !r.has(flag::ENERGY) || r.has(flag::OPEN));
    of.fold(0, |m, (k, _)| m | 1 << k)
}

/// A payment that waits for an answer.
pub struct Window {
    /// The frame whose window it is.
    f: FrameRef,
    seat: u8,
    of: Of,
    b: Board,
    under: [Under; BEGUN],
    n: usize,
    begun: Begun,
    /// The positions after the plain sources asked about, and the answers.
    asked: [([u8; PLAIN], [u32; mana::CELLS], Answer); ASKED],
    askeds: usize,
}

impl Window {
    /// The payment that frame `f` stands in.
    pub fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
    ) -> Result<Self, Left> {
        Self::read_under(cx, f, Known::default())
    }

    /// [`Self::read`] with what is known of the ability of frame `f`.
    fn read_under<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        mut known: Known,
    ) -> Result<Self, Left> {
        if stands_down() {
            return Err(Left::Skip(Skip::Frame));
        }
        let (mut under, mut n, mut play) = ([Under::default(); BEGUN], 0, f);
        while let Some(below) = around(cx, play)? {
            if play.pc == stage::MANA {
                *under.get_mut(n).ok_or(Left::Room)? = announced(cx, play)?;
                n += 1;
            }
            play = below;
        }
        if let Some(all) = under.get_mut(..n) {
            all.reverse();
        }
        let seat = crate::control::pay::payer(cx, play);
        let said = |u: &Under| {
            u.x.map(|x| Said {
                slot: u.slot,
                ability: u.ability,
                x,
            })
        };
        known.said = known.said.or_else(|| under.iter().take(n).find_map(said));
        let mut w = Self {
            f,
            seat,
            of: Of::Window(play),
            b: Board::NONE,
            under,
            n,
            begun: Begun::default(),
            asked: [([0; PLAIN], [0; mana::CELLS], Answer::No); ASKED],
            askeds: 0,
        };
        let of = (w.of, Announced::default());
        fill_under(cx, seat, of, (None, known), &mut w.b)?;
        w.begun = begun(cx, under.get(..n).unwrap_or(&[]), &mut w.b)?;
        w.begun.last |= w.b.rest;
        Ok(w)
    }

    /// Whether everything under way can still be paid for once `does` is done; `None` where the search
    /// does not know.
    pub fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        does: Does,
    ) -> Option<bool> {
        let told = match does {
            Does::Mana(slot, i) => self.mana(cx, (slot, i)),
            Does::Help => self.help(cx),
            Does::Delve => self.delve(cx),
            Does::Unit(w, rest) => self.unit(cx, w, rest),
        };
        match told {
            Ok(Answer::Yes) => Some(true),
            Ok(Answer::No) => Some(false),
            Ok(Answer::Limit(_)) | Err(_) => None,
        }
    }

    /// Whether the payment around the mana ability of frame `f`, whose cost is not begun yet, can be finished
    /// if the pool pays for that ability now; `None` where the search does not know. A source without `{T}`
    /// counts as never given up then: it could be used again and again, and be given up in between only the
    /// next time (CR 113.7a, 601.2g, 605.3a).
    pub fn at_once<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
    ) -> Option<bool> {
        let mut w = Self::read(cx, f).ok()?;
        let me = announced(cx, f).ok()?;
        let rows = rows_under(cx, (&mut w.b, &mut w.begun), &me).ok()?.all;
        let mut mine = w.b.seat.rows().iter().enumerate();
        if mine.any(|(k, r)| rows >> k & 1 != 0 && !r.has(flag::TAP)) {
            w.b.keep |= bit(place(&w.b.seat, me.slot)?) & w.b.seat.field;
        }
        let first = First { rows, with: 0 };
        match ask_next(
            cx,
            (w.seat, w.of),
            &w.b,
            (&w.begun.next(Some(first)), w.way_out()),
        ) {
            Ok(Answer::Yes) => Some(true),
            Ok(Answer::No) if rows != 0 => Some(false),
            _ => None,
        }
    }

    /// The X of the mana ability of frame `f`, not announced yet, with which the payment around it surely cannot
    /// be finished: `no` is told each up to `hi` (CR 107.3a, 601.2g, 602.2b).
    pub fn no_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        hi: u8,
        mut no: impl FnMut(u8),
    ) -> Option<()> {
        around(cx, f).ok()??;
        let mut w = Self::read(cx, f).ok()?;
        let me = announced(cx, f).ok()?;
        let mut all = rows_under(cx, (&mut w.b, &mut w.begun), &me).ok()?.all;
        for x in 0..=hi {
            let mut rows = all & of_x(&w.b, x);
            // It has a row of its own only where it is said.
            if rows == 0 && !gx_state::mutant::on("mana-ability-x-between-unjudged") {
                let (slot, ability) = (me.slot, me.ability);
                let said = Some(Said { slot, ability, x });
                let known = Known {
                    said,
                    ..Known::default()
                };
                w = Self::read_under(cx, f, known).ok()?;
                let mine = rows_under(cx, (&mut w.b, &mut w.begun), &me).ok()?;
                rows = mine.all & of_x(&w.b, x);
                all = mine.all;
            }
            let next = w.begun.next(Some(First { rows, with: 0 }));
            let told = (rows != 0)
                .then(|| ask_next(cx, (w.seat, w.of), &w.b, (&next, w.way_out())))
                .transpose();
            if told.ok()? == Some(Answer::No) {
                no(x);
            }
        }
        Some(())
    }

    /// Whether some mana ability there costs mana and does not take its `{T}`: it can lead back to the same
    /// window for ever.
    pub fn fees(&self) -> bool {
        let mut rows = self.b.seat.rows().iter();
        rows.any(|r| r.fee != 0 && !r.has(flag::TAP))
    }

    /// What is under way.
    fn way_out(&self) -> &[Under] {
        self.under.get(..self.n).unwrap_or(&[])
    }

    fn mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (slot, i): (u16, u8),
    ) -> Result<Answer, Left> {
        // Engine point (CR 605.3c): wrong, what is being paid for can pay for itself.
        let again = !gx_state::mutant::on("pay-window-lists-what-it-pays-for");
        if again && activate::under_way(cx, self.f, slot)? >> i & 1 != 0 {
            return Ok(Answer::No);
        }
        let (mut b, mut begun, mut under) = (self.b, self.begun, self.under);
        let me = Under {
            slot,
            ability: i,
            fee: Pips::default(),
            x: None,
        };
        let mine = rows_under(cx, (&mut b, &mut begun), &me)?;
        let rows = mine.all;
        if rows == 0 {
            return self.plain(cx, slot, i);
        }
        let dear = |k: usize| b.seat.row.get(k).is_some_and(|r| r.fee != 0);
        let mut first = Some(First { rows, with: 0 });
        if (0..64).any(|k| rows >> k & 1 != 0 && dear(k)) {
            (first, begun.fresh) = (None, true);
            begun.push(mine)?;
            *under.get_mut(self.n).ok_or(Left::Room)? = me;
        }
        let under = under.get(..begun.n).unwrap_or(&[]);
        Ok(ask_next(
            cx,
            (self.seat, self.of),
            &b,
            (&begun.next(first), under),
        )?)
    }

    /// A source that has no rows: it is only tapped, for units that are in the plain mana.
    fn plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        slot: u16,
        i: u8,
    ) -> Result<Answer, Left> {
        let mut b = self.b;
        let of = place(&b.seat, slot);
        let mine = |r: &Row| Some(r.obj) == of && r.ability != u8::MAX;
        if b.seat.rows().iter().any(mine) || !tap(cx, (self.seat, slot, i), &mut b)? {
            return Err(Left::Room);
        }
        let now = (b.state.spent, b.state.pool);
        let mut known = self.asked.iter().take(self.askeds);
        if let Some(k) = known.find(|k| (k.0, k.1) == now) {
            return Ok(k.2);
        }
        let mut told = self.ask_records(&b, None);
        if told == Answer::Limit(Why::Open) {
            told = ask_after(
                cx,
                (self.seat, self.of),
                &self.b,
                Rec::one(slot, i),
                self.way_out(),
            )?;
        }
        if let Some(k) = self.asked.get_mut(self.askeds) {
            *k = (now.0, now.1, told);
            self.askeds += 1;
        }
        Ok(told)
    }

    /// The answer from `b` on by the records alone, for the ways that begin with `first`: the game is not
    /// where `b` says.
    fn ask_records(&self, b: &Board, first: Option<First>) -> Answer {
        let play = b.play();
        let ask = crate::payment::search::Ask {
            seat: &b.seat,
            state: &b.state,
            play: &play,
            taps_only: false,
        };
        crate::payment::search::search_next(&ask, &self.begun.next(first), None).answer
    }

    /// Whether some helper can be tapped now for some pip.
    fn help<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        _: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<Answer, Left> {
        let mut told = Answer::No;
        for (k, r) in self.b.seat.rows().iter().enumerate() {
            let Some(y) = self.b.seat.adds(r) else {
                continue;
            };
            if self.b.help >> k & 1 == 0 || !self.b.seat.can(r, &self.b.state) {
                continue;
            }
            let capped = u8::from(y.key == how::CAPPED);
            if self.b.most < capped {
                continue;
            }
            let pips = u16::from(y.mask & !how::BITS) | 1 << GENERIC;
            for g in (0..8).filter(|g| pips >> g & 1 != 0) {
                let mut b = self.b;
                let Some(n) = b.total.get_mut(g).filter(|n| **n != 0) else {
                    continue;
                };
                *n -= 1;
                b.most -= capped;
                b.state.tapped |= bit(r.obj);
                // One that helped to pay is not given up after that (CR 601.2h).
                b.keep |= bit(r.obj) & b.seat.field;
                match self.ask_records(&b, None) {
                    Answer::Yes => return Ok(Answer::Yes),
                    Answer::No => {}
                    limit => told = limit,
                }
            }
        }
        Ok(told)
    }

    /// Whether some card of the graveyard can pay now.
    fn delve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        _: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<Answer, Left> {
        let mut told = Answer::No;
        let cards = self.b.delve & self.b.state.yard;
        for x in (0..OBJS as u8).filter(|&x| cards & bit(x) != 0) {
            let mut b = self.b;
            let Some(n) = b.total.get_mut(GENERIC).filter(|n| **n != 0) else {
                break;
            };
            *n -= 1;
            b.state.yard &= !bit(x);
            match self.ask_records(&b, None) {
                Answer::Yes => return Ok(Answer::Yes),
                Answer::No => {}
                limit => told = limit,
            }
        }
        Ok(told)
    }

    /// The unit `w` is added, and `rest` may be after it.
    fn unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        _: &mut Ctx<'_, '_, J, L, G, C>,
        w: u32,
        rest: Option<Yield>,
    ) -> Result<Answer, Left> {
        let mut b = self.b;
        if !b.state.add(w) {
            return Err(Left::Room);
        }
        if let Some(y) = rest.filter(|y| y.n != 0) {
            let to = b.plain.get_mut(usize::from(b.plains)).ok_or(Left::Room)?;
            *to = crate::payment::table::Plain {
                key: y.key,
                mask: y.mask & !how::BITS,
                n: y.n,
            };
            b.plains += 1;
        }
        Ok(self.ask_records(&b, None))
    }
}

/// Whether the play in frame `f` can be paid for with what is there, once no mana ability is used any more
/// (CR 118.3, 601.2h): its mana from the pool and its other parts. `None` where the search does not know.
pub fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<bool> {
    #[cfg(debug_assertions)]
    if gx_state::mutant::any() {
        return None;
    }
    let mut b = Board::NONE;
    let seat = crate::control::pay::payer(cx, f);
    fill(cx, seat, Of::Window(f), None, &mut b).ok()?;
    (b.seat.rows, b.help, b.plains) = (0, 0, 0);
    let play = b.play();
    let ask = crate::payment::search::Ask {
        seat: &b.seat,
        state: &b.state,
        play: &play,
        taps_only: false,
    };
    match crate::payment::search::search(&ask, None).answer {
        Answer::Yes => Some(true),
        Answer::No => Some(false),
        Answer::Limit(_) => None,
    }
}

/// The payment that the mana ability in frame `f` is activated for; `None` where `f` is the play itself.
fn around<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<FrameRef>, Left> {
    let flags = cx.read(usize::from(f.at) + activate::FLAGS, 1) as u8;
    if f.kind != FrameKind::Activate || flags & frame_flag::NO_STACK == 0 {
        return Ok(None);
    }
    let Some(below) = cx.frame(f.below) else {
        return Ok(None);
    };
    match below.kind {
        FrameKind::Cast if below.pc == cast::stage::MANA => Ok(Some(below)),
        FrameKind::Activate if below.pc == stage::MANA => Ok(Some(below)),
        FrameKind::Game | FrameKind::Turn | FrameKind::Step | FrameKind::Priority => Ok(None),
        // Another sort of payment, which nobody reads here yet.
        _ => Err(Left::Skip(Skip::Frame)),
    }
}

/// The mana ability that frame `f` has announced.
fn announced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Under, Left> {
    let at = usize::from(f.at);
    let slot = gx_state::store::ObjRef::from_u32(cx.read(at + activate::OBJ, 4) as u32).slot;
    let routine = cx.read(at + activate::ABILITY, 2) as u16;
    cx.pull(ViewId::Chars)?;
    let mut want = activate::every_mana_mask(cx, slot)?;
    while want != 0 {
        let ability = want.trailing_zeros() as u8;
        want &= want - 1;
        let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, ability);
        if let Some(ab) = ab.filter(|ab| ab.effect.routine == routine) {
            let fee = cx.read_plan(at).saturating_pips();
            let x = activate::x_said(cx, f, &ab);
            return Ok(Under {
                slot,
                ability,
                fee,
                x,
            });
        }
    }
    // Its source has left, or does not have it any more.
    Err(Left::Skip(Skip::Frame))
}

/// What is under way as rows of `b`, each with the mana cost that was locked (CR 601.2f, 602.2b).
pub(super) fn begun<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    under: &[Under],
    b: &mut Board,
) -> Result<Begun, Left> {
    let mut out = Begun::default();
    for u in under {
        let mine = rows_under(cx, (&mut *b, &mut out), u)?;
        if mine.all == 0 {
            return Err(Left::Room);
        }
        for k in (0..usize::from(b.seat.rows)).filter(|k| mine.all >> k & 1 != 0) {
            let r = b.seat.row.get(k).copied().unwrap_or_default();
            let same = |f: &Fee| f.either == 0 && f.pips == u.fee;
            if !r.has(flag::OPEN) && !b.seat.costs(&r).is_some_and(same) {
                return Err(Left::Room);
            }
        }
        out.push(mine)?;
    }
    Ok(out)
}

/// The rows of one ability, a bit each.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Rows {
    all: u64,
    /// Those that nobody uses again after this one use, since a limit is reached with it (CR 602.5b). That
    /// limit is on the turn and does not go with the source, so they say nothing of it any more.
    last: u64,
    /// The row that has it beside abilities for other types ([`Next::beside`]).
    beside: u64,
}

/// The rows of `b` that ability `u` has; none where its source has left. `begun` is what was read of others.
pub(super) fn rows_under<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (b, begun): (&mut Board, &mut Begun),
    u: &Under,
) -> Result<Rows, Left> {
    let mut out = rows_of(cx, (&mut *b, &mut *begun), (u.slot, u.ability))?;
    if let Some(x) = u.x {
        out.all &= of_x(b, x);
    }
    let mut mine = b.seat.rows().iter().enumerate();
    if !mine.any(|(k, r)| out.all >> k & 1 != 0 && r.cell != 0) {
        return Ok(out);
    }
    let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, u.slot, u.ability);
    let on_turn = ab.is_some_and(|ab| {
        ab.costs
            .iter()
            .any(|l| l.part().does == gx_prog::part::Does::Mark)
    });
    for k in (0..usize::from(b.seat.rows)).filter(|k| on_turn && out.all >> k & 1 != 0) {
        let Some(r) = b.seat.row.get_mut(k) else {
            continue;
        };
        let left = usize::from(r.cell).checked_sub(1);
        if left.and_then(|c| b.state.left.get(c)) == Some(&r.uses) && !r.has(flag::ENERGY) {
            (r.cell, r.uses) = (0, 0);
            out.last |= 1 << k;
        }
    }
    Ok(out)
}

/// The rows of ability `i` of the permanent in `slot`. Where it shares one with abilities
/// that differ in the type alone, the row in `b` becomes its own where the source is used once, and one of
/// its own is put beside it where the source can be used again.
fn rows_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (b, begun): (&mut Board, &mut Begun),
    (slot, i): (u16, u8),
) -> Result<Rows, Left> {
    let Some(obj) = place(&b.seat, slot) else {
        return Ok(Rows::default());
    };
    let mut out = Rows::default();
    for k in 0..b.seat.row.len() {
        // One put beside another moves those after it up.
        let Some(r) = b.seat.rows().get(k).copied() else {
            break;
        };
        if r.obj != obj || r.ability == u8::MAX {
            continue;
        }
        let y = b.seat.adds(&r).copied().unwrap_or_default();
        let types = y.mask & !how::BITS;
        if r.ability <= i
            && let Some(t) = shared_type(cx, (b.seat.seat, slot, r.uses), (r.ability, i), types)?
        {
            let (at, again) = split_row((b, begun), (k, r, y, i, t))?;
            if again {
                out.beside |= 1 << k;
            }
            out.all |= 1 << at;
        } else if r.ability == i {
            out.all |= 1 << k;
        } else if b.seat.fees != 0 && activate::same_printed(cx, slot, r.ability, i) {
            out.beside |= 1 << k;
        }
    }
    Ok(out)
}

/// The type `i` owns in a shared row, or `None` when `r` is not shared or `i` is past its types.
fn shared_type<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, x): (u8, u16, u8),
    (ra, i): (u8, u8),
    types: u8,
) -> Result<Option<u8>, StepError> {
    let mut each = (0..8u8).filter(|t| types >> t & 1 != 0);
    let (Some(first), Some(second)) = (each.next(), each.next()) else {
        return Ok(None);
    };
    let nth = match i - ra {
        0 => first,
        1 => second,
        d => match each.nth(usize::from(d - 2)) {
            Some(t) => t,
            None => return Ok(None),
        },
    };
    let one = |cx: &mut Ctx<'_, '_, J, L, G, C>, idx, t| -> Result<bool, StepError> {
        // What a row takes from its cell is its X, if it has one (CR 107.3a).
        let was = core::mem::replace(&mut cx.cost_x, x.into());
        let y = activate::question::adds(cx, (seat, slot), idx, true);
        cx.cost_x = was;
        Ok(y?.is_some_and(|y| lone(&y) == Some(t)))
    };
    Ok((one(cx, ra, first)? && one(cx, ra + 1, second)?).then_some(nth))
}

fn split_row(
    (b, begun): (&mut Board, &mut Begun),
    (k, r, y, i, t): (usize, Row, Adds, u8, u8),
) -> Result<(usize, bool), Left> {
    let left = usize::from(r.cell).checked_sub(1);
    let left = left.and_then(|c| b.state.left.get(c)).copied();
    let last = left.is_some_and(|n| r.uses != 0 && u16::from(n) < 2 * u16::from(r.uses));
    let again = !r.has(flag::TAP) && r.own() == Goes::Stays && !last;
    let own = Adds {
        mask: 1 << t | y.mask & how::BITS,
        ..y
    };
    let add = b.seat.yields_at(&own).ok_or(Left::Room)?;
    let own = Row {
        ability: i,
        add,
        ..r
    };
    // A source that can be used again could make another type then: it keeps the shared row too.
    let mut at = k;
    if again {
        let there = b.seat.rows().iter().position(|q| *q == own);
        at = there.unwrap_or(k + 1);
        if there.is_none() {
            b.put_row(at, own).ok_or(Left::Room)?;
            begun.shift(at);
        }
    }
    *b.seat.row.get_mut(at).ok_or(Left::Room)? = own;
    Ok((at, again))
}

/// The one type that `y` adds, if it is one.
fn lone(y: &Yield) -> Option<u8> {
    let types = match y.words {
        _ if y.n != 0 => y.mask & !how::BITS,
        [a, b] => [a, b]
            .iter()
            .filter(|w| **w != 0)
            .fold(0, |m, &w| m | crate::mana::type_mask(mana::key_of(w))),
    };
    types
        .is_power_of_two()
        .then_some(types.trailing_zeros() as u8)
}

/// Taps the source of plain mana in `slot` for its ability `i` in `b`; `false` where its units are not
/// told. A unit whose type is still to be chosen stays as it is.
fn tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    b: &mut Board,
) -> Result<bool, Left> {
    if activate::heard_for_mana(cx)? {
        return Ok(false);
    }
    let all = log::plain(cx, seat, slot)?;
    let Some(y) = activate::question::adds(cx, (seat, slot), i, true)? else {
        return Ok(false);
    };
    let mut mine: [Units; 3] = [(0, 0, 0); 3];
    log::put(&mut mine, (y.words, y.key, y.mask, y.n));
    for (a, m) in all.iter().zip(&mine).filter(|p| p.0.2 != 0) {
        if (a.0, a.2) != (m.0, m.2) {
            return Ok(false);
        }
        let kinds = b.plain.iter().take(b.plains.into());
        let Some(k) = kinds
            .enumerate()
            .find(|(_, p)| (p.key, p.mask) == (a.0, a.1))
            .map(|(k, _)| k)
        else {
            return Ok(false);
        };
        if m.1.count_ones() > 1 {
            continue;
        }
        let word = mana::word(a.0 | (m.1.trailing_zeros() as u16) << 8, a.2);
        let n = b.plain.get(k).map_or(0, |p| p.n);
        let Some(spent) = b.state.spent.get_mut(k) else {
            return Ok(false);
        };
        *spent += a.2;
        if *spent > n || !b.state.add(word) {
            return Ok(false);
        }
    }
    Ok(all.iter().any(|a| a.2 != 0))
}
