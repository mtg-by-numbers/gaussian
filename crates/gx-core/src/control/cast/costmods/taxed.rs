//! `gx-core::control::cast::costmods::taxed`: a target that makes the spell cost more
//! (`flag::TARGETING` with `flag::INCREASE`) is no choice when the total with its added cost
//! cannot be paid (CR 601.2c, 601.2f, 601.2h; 05 "Dead ends"; #7013).
//!
//! The added cost of each candidate goes to the payment judge ([`crate::judge`]) with the total
//! the cast would then lock. A candidate is left out only on its clear no: what the judge does
//! not know stays offered, as does every candidate without an added cost, unasked. A target can
//! make the spell cost less too, by a permanent or by the spell's own words: that is in the
//! total, and where a choice still to come could do it the question is not put.
//!
//! - [`list`]: the target decision of a cast, without the candidates [`refused`] leaves out.
//! - [`whole::hopeless`]: whether the listing leaves the cast out, since no choice of the targets
//!   it requires can be paid for.
//!
//! Cost: one program flag when no card has a cost modifier; the walk that collects them when
//! one does; past that nothing while no permanent taxes its being a target.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

pub(in crate::control::cast) mod number;
pub(in crate::control::cast) mod whole;

use gx_prog::costmod::{CostMod, flag as mods};
use gx_prog::filter::atom;
use gx_prog::spell::{FlexPip, Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::announce::mode_of;
use super::super::candidates::{listed, upto};
use super::super::modes::target_range;
use super::super::origin::harmonize;
use super::super::origin::target_match::{Records, passes, records};
use super::super::{FLAGS, MAX_MODES, SLOT_BASE, X_AT, flag, total};
use super::targeting::{Delta, Hits};
use super::{Active, Listing, eased};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::question::packed::{Of, Price};
use crate::control::question::{self, Change, Partial, Skip, choice};
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::judge::{Answer, Why};
use crate::legal::{Sink, class, code};
use whole::announced::Begun;

/// The slots of candidate objects, a bit each.
pub(in crate::control::cast) type Set = [u32; SLOT_WORDS];

/// The candidates of one place, and how many of them are no object (a player is never taxed).
#[derive(Clone, Copy)]
struct Place {
    objects: Set,
    players: u32,
}

impl Place {
    const NONE: Self = Self {
        objects: [0; SLOT_WORDS],
        players: 0,
    };

    fn add(&mut self, c: u32) -> bool {
        match c.checked_sub(SLOT_BASE) {
            None => self.players += 1,
            Some(s) => {
                if let Some(w) = self.objects.get_mut(s as usize / 32) {
                    *w |= 1 << (s % 32);
                }
            }
        }
        true
    }

    /// Without the candidate `c`.
    fn drop(&mut self, c: u32) {
        match c.checked_sub(SLOT_BASE) {
            None => self.players = self.players.saturating_sub(1),
            Some(s) => {
                if let Some(w) = self.objects.get_mut(s as usize / 32) {
                    *w &= !(1 << (s % 32));
                }
            }
        }
    }
}

/// [`kind`]: a modifier that makes a spell cost more for a target it has, and one that makes it
/// cost less, or gives it another way to pay ([`GRANTS`] too).
const MORE: u8 = 1;
const LESS: u8 = 2;
pub(super) const GRANTS: u8 = 4;

/// What the modifier `m` does by the spell's targets ([`MORE`], [`LESS`], [`GRANTS`]).
#[inline(always)]
pub(super) fn kind(m: &CostMod) -> u8 {
    match m.flags & (mods::TARGETING | mods::INCREASE) {
        mods::TARGETING if m.grant != 0 => LESS | GRANTS,
        mods::TARGETING => LESS,
        0 | mods::INCREASE => 0,
        _ => MORE,
    }
}

impl Active {
    /// Whether the targets, not chosen before the cast is begun, could make it cost more, and less
    /// (CR 601.2c, 601.2f).
    pub(in crate::control::cast) fn by_targets(&self) -> (bool, bool) {
        (self.by_target & MORE != 0, self.by_target & LESS != 0)
    }

    /// Whether the targets are asked about: some row makes a target cost more, and none gives
    /// the spell another way to pay for one, which the question does not hold (CR 601.2f).
    fn taxes(&self) -> bool {
        // Engine point (CR 601.2c, 601.2f, 601.2h): the added cost is not looked at.
        self.by_target & (MORE | GRANTS) == MORE && !gx_state::mutant::on("target-tax-unread")
    }

    /// Whether a target could make the spell cost less by one of the rows (CR 601.2f).
    pub(super) fn eases(&self) -> bool {
        self.by_target & LESS != 0
    }

    /// Whether a row reads the mana value of the spell, which an X not announced yet raises (CR
    /// 202.3e): a higher X can then cost less, and nothing asked at a lower one holds for it.
    pub(super) fn by_value(&self, prog: &dyn Program) -> bool {
        self.value_bound(prog) != 0
    }

    /// The mana value of a spell from which every row that reads it has its last answer; 0 when
    /// none does. The filter of a row by target reads the target's.
    pub(super) fn value_bound(&self, prog: &dyn Program) -> i16 {
        let rows = self.rows.iter().take(self.n).filter_map(|r| r.of(prog));
        rows.filter(|m| m.flags & mods::TARGETING == 0)
            .flat_map(|m| m.filter.atoms.iter().take(usize::from(m.filter.atoms_n)))
            .filter(|a| a.kind == atom::MANA_VALUE)
            .fold(0, |top, a| top.max(a.value.saturating_add(1)))
    }
}

/// What the spell's own words take off its cost for the target `v` (CR 601.2c, 601.2f).
fn own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    v: ObjRef,
    recs: &Records,
) -> Delta {
    let mut d = Delta::NONE;
    // Engine point (CR 601.2f, wrong): the spell's own reduction is not looked at.
    if gx_state::mutant::on("target-tax-own-reduction-unread") {
        return d;
    }
    for rec in recs.recs.iter().take(recs.n) {
        if passes(cx, seat, v.to_u32(), &rec.alt.filter) {
            let less = rec.pips;
            d = d.and(&Delta {
                less,
                ..Delta::NONE
            });
        }
    }
    d
}

/// The end of the last place of the modes in `word`; `None` when they have no place.
fn last_place(prog: &dyn Program, spell: &Spell<'_>, word: u32) -> Option<usize> {
    let offsets = prog.mode_targets(spell.routine);
    let n = spell.targets.len().min(8);
    (0..MAX_MODES)
        .filter(|m| word >> m & 1 != 0)
        .map(|m| target_range(offsets, n, m))
        .filter(|at| !at.is_empty())
        .map(|at| at.end)
        .max()
}

/// How a listed cast is made: what the listing's test of it says of its cost and its places.
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct Way {
    /// A commander cast from the command zone, whose tax is not in the cost given (CR 903.8).
    pub command: bool,
    /// `0` for the printed cast, `1` for its alternative cost, `2` kicked (CR 118.9, 702.33d).
    pub branch: u8,
    /// Whether the mana cost is the printed one, with its hybrid and Phyrexian symbols.
    pub printed_cost: bool,
    /// The one mode asked about, whose own cost is with the additional ones (CR 700.2h).
    pub mode: Option<u32>,
    /// The X in the cost given, when it is asked about at one X, with `Ctx::x_value` set for it;
    /// else the cost has the least X the targets allow.
    pub x: Option<u8>,
}

impl Way {
    /// The printed cast.
    pub(in crate::control::cast) const PRINTED: Self = Self {
        command: false,
        branch: 0,
        printed_cost: true,
        mode: None,
        x: None,
    };
}

/// The answer where the judge is not asked.
const NOT_ASKED: Answer = Answer::Unknown(Why::Partial);

/// Asks about one total after another whether it can be paid.
pub(super) struct Asker {
    /// Who pays for what, for the search ([`choice::pays`]).
    of: Option<(u8, Of)>,
    /// What the judge says where the search has no answer, for its no alone; `None` when it is not
    /// asked about such a payment.
    asked: Option<Partial>,
    /// The last change of the cost asked about, and whether its total cannot be paid.
    last: Option<(Delta, bool)>,
    /// What was said of every change, while nothing else changes from one question to the next.
    said: Option<Said>,
}

impl Asker {
    /// One that knows nothing: only a choice of targets there is none of is refused.
    pub(super) const SILENT: Self = Self {
        of: None,
        asked: None,
        last: None,
        said: None,
    };

    pub(super) fn new(of: Option<(u8, Of)>, asked: Result<Partial, Skip>) -> Self {
        Self {
            of,
            asked: asked.ok(),
            last: None,
            said: None,
        }
    }

    /// One for the cast of `seat` in frame `f`, as far as it is announced.
    pub(super) fn begun<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        f: FrameRef,
    ) -> Self {
        Self::new(Some((seat, Of::Window(f))), question::window_no(cx, f))
    }

    /// One that keeps what it is told, for costs that differ in their mana alone.
    pub(super) fn keeping(mut self) -> Self {
        self.said = Some(Said([None; KINDS]));
        self
    }

    /// The mana that the targets last asked about add.
    pub(super) fn last_mana(&self) -> u16 {
        let last = self.last.as_ref();
        last.map_or(0, |(d, _)| d.more.iter().map(|&p| u16::from(p)).sum())
    }

    /// Whether `total`, with `life` owed besides, cannot be paid, on a clear no alone.
    pub(super) fn refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        total: Pips,
        life: u16,
    ) -> bool {
        self.raw(cx, total, life) == Answer::No
    }

    /// Whether `total` with `life` owed besides can be paid.
    fn raw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        total: Pips,
        life: u16,
    ) -> Answer {
        match self.searched(cx, total, life) {
            Some(true) => Answer::Yes,
            Some(false) => Answer::No,
            None => self.judged(total, life),
        }
    }

    /// What the search says of it, if it has an answer.
    pub(super) fn searched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        total: Pips,
        life: u16,
    ) -> Option<bool> {
        let (seat, of) = self.of.filter(|_| !doubt_hides())?;
        choice::pays(cx, seat, of, Price { total, life })
    }

    /// What the judge's question says for itself ([`Partial::raw`]).
    pub(super) fn judged(&self, total: Pips, life: u16) -> Answer {
        if doubt_hides() {
            return Answer::No;
        }
        let Some(a) = &self.asked else {
            return NOT_ASKED;
        };
        // More life than there is cannot be paid (CR 119.4): the question tells that too.
        let c = Change {
            total: Some(total),
            life: life.into(),
            ..Change::default()
        };
        a.raw(&c)
    }
}

/// Engine point (wrong): what the judge does not know is a no, and the search is not asked.
fn doubt_hides() -> bool {
    gx_state::mutant::on("target-tax-in-doubt-hides")
}

/// Whether `refuses` every cost that `base` and the symbols `flex` make, each announced one of its
/// ways, with the life they cost (CR 107.4e, 107.4f, 601.2b).
fn no_way(
    flex: &[FlexPip],
    (base, life): (&Pips, u16),
    refuses: &mut impl FnMut(&Pips, u16) -> bool,
) -> bool {
    let Some((pip, rest)) = flex.split_first() else {
        return refuses(base, life);
    };
    // Engine point (CR 601.2b): wrong, a symbol is paid the first way alone.
    let ways = if gx_state::mutant::on("target-tax-first-way-only") {
        1
    } else {
        pip.options()
    };
    (0..ways).all(|way| {
        let (mut base, mut life) = (*base, life);
        pip.apply(way, &mut base, &mut life);
        no_way(rest, (&base, life), refuses)
    })
}

/// [`Asker::raw`] for the total of the cast `b` with what its targets change besides, `d`.
fn begun_raw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ask: &Asker,
    spell: &Spell<'_>,
    (b, d): (&Begun, &Delta),
) -> Result<Answer, StepError> {
    // The life of the symbols announced is off the question's already. A reduction of coloured
    // mana alone (CR 118.7) is taken as any: the total is too low, never too high.
    let d = d.and(&Delta {
        more: b.more,
        less: d.only,
        ..Delta::NONE
    });
    let d = d.and(&Delta {
        less: b.less,
        ..Delta::NONE
    });
    let t = total::locked_with(cx, b.f, b.o, spell, &d.less, (1, d.more))?;
    Ok(t.map_or(NOT_ASKED, |t| ask.raw(cx, t.saturating_pips(), b.life)))
}

/// The most kinds of targets that are asked about at one decision; a target of any further stays.
const KINDS: usize = 16;

/// One kind of target: the hits it gives, what it changes in the cost, and what the targets after it
/// add at the least.
#[derive(Clone, Copy)]
struct Kind {
    hits: Hits,
    by: Delta,
    sums: Option<number::Sums>,
    no: bool,
}

impl Kind {
    /// The changes to ask about: none, and nothing is told, with too few objects for the word.
    fn costs(&self) -> impl Iterator<Item = Delta> {
        let sums = self.sums.iter().flat_map(number::Sums::each);
        sums.map(|s| self.by.and(s))
    }
}

/// What the judge said of the changes asked about at one decision. What finds no room is asked again.
struct Said([Option<(Delta, Answer)>; KINDS]);

impl Said {
    /// Whether `d` cannot be paid, as `ask` says of it or said of another change: what cannot be paid
    /// cannot be with more on top, what has a payment has one with less, and where the search for
    /// more came to no end it is not begun again for less.
    fn refuses(
        &mut self,
        d: &Delta,
        ask: impl FnOnce(&Delta) -> Result<Answer, StepError>,
    ) -> Result<bool, StepError> {
        let told = |(c, said): &(Delta, Answer)| match said {
            Answer::No if c.within(d) => Some(true),
            Answer::Yes | Answer::Unknown(Why::Budget) if d.within(c) => Some(false),
            Answer::Unknown(_) if c == d => Some(false),
            _ => None,
        };
        if let Some(no) = self.0.iter().flatten().find_map(told) {
            return Ok(no);
        }
        let said = ask(d)?;
        if let Some(free) = self.0.iter_mut().find(|a| a.is_none()) {
            *free = Some((*d, said));
        }
        Ok(said == Answer::No)
    }
}

/// The candidates of one decision and what the cost has before it.
struct Offer<'a> {
    active: &'a Active,
    /// The objects that can be chosen, and how many players, which add nothing.
    place: &'a Place,
    /// The targets the spell has, and the hits they give.
    chosen: &'a [u32],
    before: Hits,
    /// How many more targets the word needs after this one ([`number`]).
    rest: usize,
    /// The caster, and the spell's own reductions by the target asked about.
    seat: u8,
    recs: &'a Records,
}

impl Offer<'_> {
    /// The hits the object in `slot` gives and what it changes; `None` for one that adds nothing, as
    /// one chosen already does: a target counts once, however often it is chosen (CR 601.2f).
    fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        slot: u16,
    ) -> Result<Option<(Hits, Delta)>, StepError> {
        let Some(s) = cx.g.regions().slots.get(usize::from(slot)) else {
            return Ok(None);
        };
        let v = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        if self.chosen.contains(&v.to_u32()) {
            return Ok(None);
        }
        let hits = self.active.own_hits(cx, v)?;
        let prog = cx.env.derive.prog;
        let (by, _) = self.active.beside(prog, &hits, &self.before);
        if by.more == [0; 8] {
            return Ok(None);
        }
        Ok(Some((hits, by.and(&own(cx, self.seat, v, self.recs)))))
    }

    /// The kinds of targets there are, none of them refused yet.
    fn kinds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<[Option<Kind>; KINDS], StepError> {
        let crowd = match self.rest {
            0 => None,
            _ => {
                let pool = number::Pool {
                    objects: &self.place.objects,
                    free: self.place.players,
                    not: None,
                    others: self.chosen,
                };
                Some(number::Crowd::of(cx, self.active, &pool)?)
            }
        };
        let prog = cx.env.derive.prog;
        let mut kinds: [Option<Kind>; KINDS] = [None; KINDS];
        for slot in bits(&self.place.objects) {
            let Some((hits, by)) = self.read(cx, slot)? else {
                continue;
            };
            let alike = |k: &Option<Kind>| k.is_none_or(|k| k.hits == hits && k.by == by);
            if let Some(k @ None) = kinds.iter_mut().find(|k| alike(k)) {
                let sums = match &crowd {
                    None => Some(number::Sums::NOTHING),
                    Some(c) => {
                        let (_, all) = self.active.beside(prog, &hits, &self.before);
                        number::least(prog, self.active, (c, Some(&hits)), &all, self.rest)
                    }
                };
                let no = false;
                *k = Some(Kind { hits, by, sums, no });
            }
        }
        Ok(kinds)
    }
}

/// Of the objects in `offer`, those whose added cost, with the least that the targets after them add,
/// makes a total that cannot be paid, as `raw` says of it.
fn unpayable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    offer: &Offer<'_>,
    mut raw: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, &Delta) -> Result<Answer, StepError>,
) -> Result<Set, StepError> {
    let mut kinds = offer.kinds(cx)?;
    // The highest first: its answer mostly is one for the others.
    let mut said = Said([None; KINDS]);
    let costs = kinds.iter().flatten().flat_map(Kind::costs);
    if let Some(d) = costs.max_by_key(|d| super::targeting::mana(&d.more)) {
        said.refuses(&d, |d| raw(cx, d))?;
    }
    for k in kinds.iter_mut().flatten() {
        let mut no = k.costs().next().is_some();
        for d in k.costs() {
            no = no && said.refuses(&d, |d| raw(cx, d))?;
        }
        k.no = no;
    }
    let mut out: Set = [0; SLOT_WORDS];
    if !kinds.iter().flatten().any(|k| k.no) {
        return Ok(out);
    }
    for slot in bits(&offer.place.objects) {
        let Some((hits, by)) = offer.read(cx, slot)? else {
            continue;
        };
        let mut kinds = kinds.iter().flatten();
        let no = kinds.any(|k| k.no && k.hits == hits && k.by == by);
        if let Some(w) = out.get_mut(usize::from(slot) / 32) {
            *w |= u32::from(no) << (slot % 32);
        }
    }
    Ok(out)
}

/// The candidates of place `i` of the spell `o`, cast in frame `f` and at its target decision,
/// that the decision leaves out; `None` when it leaves out none. `done`: the decision lists a
/// way to choose no target. Without one a place whose every candidate is refused lists them
/// all, and the cast is taken back as before: a decision always has an answer (CR 734.1).
#[inline]
pub(in crate::control::cast) fn refused<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    place: (&[Target], usize, bool),
    done: bool,
) -> Result<Option<Set>, StepError> {
    if !cx.env.derive.prog.has_cost_mods() {
        return Ok(None);
    }
    // CR 702.180a: a creature tapped for harmonize can pay for the target.
    if harmonize::cast_with(cx, f) {
        return harmonize::refused(cx, f, done, |cx, done| {
            refused_slow(cx, f, (o, spell), place, done)
        });
    }
    refused_slow(cx, f, (o, spell), place, done)
}

#[cold]
#[inline(never)]
fn refused_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    (specs, i, lookahead): (&[Target], usize, bool),
    done: bool,
) -> Result<Option<Set>, StepError> {
    let prog = cx.env.derive.prog;
    let at = usize::from(f.at);
    // New targets for a copy or a changed target cost nothing (CR 115.7, 707.10c).
    if cx.read(at + FLAGS, 1) as u8 & flag::NEW_TARGETS != 0 {
        return Ok(None);
    }
    // A later target could take something off the cost of this one (CR 601.2f). A spell's own
    // reduction reads its one target.
    let end = if spell.modes == 0 {
        Some(specs.len())
    } else {
        last_place(prog, spell, mode_of(cx.g, o))
    };
    let last = end == Some(i + 1)
        && prog.target_counts(spell.routine) == 0
        && prog.run_word(spell.routine) == 0;
    let mut rest = 0;
    if number::sets(prog.target_counts(spell.routine), i) {
        let (mut first, up_to) = (i, prog.up_to_targets(spell.routine));
        while first > 0 && upto::continues(up_to, first) {
            first -= 1;
        }
        rest = (cx.read(at + X_AT, 2) as usize).saturating_sub(i - first + 1);
    }
    let all = |cx: &mut Ctx<'_, '_, J, L, G, C>, by: u8| {
        let mut place = Place::NONE;
        listed(cx, (specs, i), (o.slot, lookahead), (by, 0), |c| {
            place.add(c)
        })?;
        Ok(place)
    };
    let mut place = Place::NONE;
    let each = |cx: &mut Ctx<'_, '_, J, L, G, C>, by: u8| {
        let found = all(cx, by);
        place = *found.as_ref().unwrap_or(&Place::NONE);
        found
    };
    let out = refused_of(cx, f, (o, spell), each, (i, rest, last), done)?;
    // Those that can be paid for alone are asked about with what the later places need.
    let mut left = place.objects;
    let had = out.unwrap_or([0; SLOT_WORDS]);
    left.iter_mut().zip(had).for_each(|(w, n)| *w &= !n);
    if left == [0; SLOT_WORDS] {
        return Ok(out);
    }
    let mut both = whole::together::refused(cx, f, (o, spell), (i, &left))?;
    if both == [0; SLOT_WORDS] {
        return Ok(out);
    }
    both.iter_mut().zip(had).for_each(|(w, n)| *w |= n);
    let left = place.players != 0 || both != place.objects || done;
    Ok(if left { Some(both) } else { out })
}

/// [`refused`] for the candidates `all` finds for the caster. `i`: how many targets are chosen;
/// `rest`: how many the word needs after this one; `last`: whether none is chosen after it.
fn refused_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    all: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, u8) -> Result<Place, StepError>,
    (i, rest, last): (usize, usize, bool),
    done: bool,
) -> Result<Option<Set>, StepError> {
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok(None);
    };
    // Engine point (CR 601.2c, wrong): the targets the word needs after this one are not counted.
    let rest = if gx_state::mutant::on("target-tax-later-picks-free") {
        0
    } else {
        rest
    };
    let prog = cx.env.derive.prog;
    let mut active = Active::NONE;
    // More modifiers than are kept is a stall counted where the total is set.
    if Active::collect(cx, s.controller(), &mut active).is_err() || !active.taxes() {
        return Ok(None);
    }
    let recs = records(prog, s.card, s.face);
    if (active.eases() || recs.n != 0) && !last {
        return Ok(None);
    }
    let place = all(cx, s.controller())?;
    let (chosen, _) = super::super::targets_run(cx.g, o);
    // A cast with a spliced card, whose cost is more yet, is not asked about.
    let ask = Asker::begun(cx, s.controller(), f);
    let chosen = chosen.get(..i).unwrap_or(&[]);
    let offer = Offer {
        active: &active,
        place: &place,
        chosen,
        before: active.target_hits(cx, o)?,
        rest,
        seat: s.controller(),
        recs: &recs,
    };
    let b = Begun {
        f,
        o,
        more: [0; 8],
        life: 0,
        less: [0; 8],
        told: 0,
    };
    let out = unpayable(cx, &offer, |cx, d| begun_raw(cx, &ask, spell, (&b, d)))?;
    let left = place.players != 0 || out != place.objects;
    Ok((out != [0; SLOT_WORDS] && (left || done)).then_some(out))
}

/// Lists the candidates of place `i` of the spell `o` for `by`, cast in frame `f`, at the target
/// decision `sink` is for, but for those with which the cost cannot be paid ([`refused`],
/// [`eased::last::short`]).
#[inline]
pub(in crate::control::cast) fn list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (ObjRef, &Spell<'_>),
    place: (&[Target], usize, bool, u8),
    sink: &mut Sink,
) -> Result<(), StepError> {
    // No card with a cost modifier: no candidate is asked about, and none is looked up.
    if cx.env.derive.prog.has_cost_mods() {
        return list_priced(cx, f, who, place, sink);
    }
    let (specs, i, lookahead, by) = place;
    listed(cx, (specs, i), (who.0.slot, lookahead), (by, 0), |c| {
        sink.push(code(class::CHOOSE, c))
    })
}

/// [`list`] in a program with cost modifiers.
#[inline(never)]
fn list_priced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    (specs, i, lookahead, by): (&[Target], usize, bool, u8),
    sink: &mut Sink,
) -> Result<(), StepError> {
    let done = sink.count() != 0;
    let mut active = Active::NONE;
    // More modifiers than are kept is a stall counted where the total is set.
    let read = Active::collect(cx, by, &mut active).is_ok() && active.by_target != 0;
    let (mut out, mut short) = (None, None);
    if read {
        out = refused(cx, f, (o, spell), (specs, i, lookahead), done)?;
        if active.eases() {
            let place = (specs, i, lookahead);
            short = eased::last::short(cx, &active, (f, o, spell), place, (&out, done))?;
        }
    }
    listed(cx, (specs, i), (o.slot, lookahead), (by, 0), |c| {
        holds(&out, c)
            || short.as_ref().is_some_and(|s| s.has(c))
            || sink.push(code(class::CHOOSE, c))
    })
}

/// Whether the candidate `c` is one [`refused`] leaves out.
pub(in crate::control::cast) fn holds(out: &Option<Set>, c: u32) -> bool {
    let slot = c.checked_sub(SLOT_BASE).map(|s| s as usize);
    let set = out.as_ref().zip(slot);
    set.is_some_and(|(set, s)| set.get(s / 32).is_some_and(|w| w >> (s % 32) & 1 != 0))
}

/// [`whole::hopeless`] for a listing with the modifiers it collected. Nothing past one flag while
/// no permanent makes a target cost more.
#[inline]
pub(in crate::control::cast) fn listing_refuses<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    who: (u8, u16, u16, u8),
    spell: &Spell<'_>,
    way: Way,
) -> Result<bool, StepError> {
    match memo.active.as_ref().filter(|a| a.taxes()) {
        Some(active) if !spell.targets.is_empty() => {
            let symbols = memo.symbols(cx.env.derive.prog, (who.2, who.3), way.printed_cost);
            whole::hopeless(cx, active, who, (spell, symbols), way)
        }
        _ => Ok(false),
    }
}
