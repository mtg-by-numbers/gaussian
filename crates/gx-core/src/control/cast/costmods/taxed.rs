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

use core::ops::Range;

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
use super::super::origin::target_match::{Records, passes, records};
use super::super::{FLAGS, MAX_MODES, SLOT_BASE, X_AT, flag, total};
use super::targeting::{Delta, Hits};
use super::{Active, Listing, eased};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::question::{self, Asked, Change, Partial, Skip};
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::judge::{Answer, Yield};
use crate::legal::{Sink, class, code};
use whole::announced::Begun;

/// The slots of candidate objects, a bit each.
pub(in crate::control::cast) type Set = [u32; SLOT_WORDS];

/// The candidates of one place, and how many of them are no object (a player is never taxed).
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

    /// Without the object `v`.
    fn drop(&mut self, v: u32) {
        let slot = ObjRef::from_u32(v).slot;
        if let Some(w) = self.objects.get_mut(usize::from(slot) / 32) {
            *w &= !(1 << (slot % 32));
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
        let rows = self.rows.iter().take(self.n).filter_map(|r| {
            let m = prog.cost_mods(r.card, r.meta & 15);
            m.get(usize::from(r.meta >> 4))
        });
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

/// The places of the one mode in `word`; `None` for none or more than one.
fn only_mode(prog: &dyn Program, spell: &Spell<'_>, word: u32) -> Option<Range<usize>> {
    let offsets = prog.mode_targets(spell.routine);
    let n = spell.targets.len().min(8);
    (word.count_ones() == 1).then(|| target_range(offsets, n, word.trailing_zeros()))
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

/// Asks the judge about one total after another, with one reading of the position.
pub(super) struct Asker {
    /// The reading, for its no alone; `None` when the judge is not asked about such a payment.
    asked: Option<Partial>,
    /// The last change of the cost asked about, and whether its total cannot be paid.
    last: Option<(Delta, bool)>,
}

impl Asker {
    pub(super) fn new(asked: Result<Partial, Skip>) -> Self {
        Self {
            asked: asked.ok(),
            last: None,
        }
    }

    /// Whether `total`, with `life` owed besides, cannot be paid, on a clear no alone.
    pub(super) fn refuses(&self, total: Pips, life: u16) -> bool {
        // Engine point (wrong): what the judge does not know is a no.
        let hides = gx_state::mutant::on("target-tax-in-doubt-hides");
        let Some(a) = &self.asked else {
            return hides;
        };
        // More life than there is cannot be paid (CR 119.4): `says` tells that too.
        let c = Change {
            total: Some(total),
            life: life.into(),
            ..Change::default()
        };
        hides || a.says(&c) == Answer::No
    }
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

/// Whether the total of the cast `b` with what its targets change besides, `d`, cannot be paid.
fn begun_refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ask: &Asker,
    spell: &Spell<'_>,
    (b, d): (&Begun, &Delta),
) -> Result<bool, StepError> {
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
    Ok(t.is_some_and(|t| ask.refuses(t.saturating_pips(), b.life)))
}

/// Of the objects in `at`, those whose added cost makes a total that cannot be paid, as `refuses`
/// says of it. `chosen`: the targets the spell has, which give the hits `before`. `rest`: how many
/// more targets its word needs, beside `free` players that add nothing ([`number`]). `recs`: the
/// spell's own reductions by the target asked about, for its caster.
fn unpayable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (at, chosen, before): (&Set, &[u32], &Hits),
    (free, rest): (u32, usize),
    (seat, recs): (u8, &Records),
    ask: &Asker,
    mut refuses: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, &Asker, &Delta) -> Result<bool, StepError>,
) -> Result<Set, StepError> {
    let mut out: Set = [0; SLOT_WORDS];
    let mut met: Option<(Delta, Hits, bool)> = None;
    for slot in bits(at) {
        let Some(s) = cx.g.regions().slots.get(usize::from(slot)) else {
            continue;
        };
        let v = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        // A target counts once, however often it is chosen (CR 601.2f).
        if chosen.contains(&v.to_u32()) {
            continue;
        }
        let (by, hits) = active.added_by(cx, v, before)?;
        if by.more == [0; 8] {
            continue;
        }
        let by = by.and(&own(cx, seat, v, recs));
        let no = match met {
            Some((d, h, no)) if d == by && (rest == 0 || h == hits) => no,
            _ => {
                let mut no = false;
                let pool = number::Pool {
                    objects: at,
                    free,
                    word: &[v.to_u32()],
                    others: chosen,
                };
                if let Some(sums) = number::least(cx, active, &pool, &hits, rest)? {
                    // With too few objects for the rest of the word nothing is told.
                    no = sums.each().next().is_some();
                    for sum in sums.each() {
                        no = no && refuses(cx, ask, &by.and(sum))?;
                    }
                }
                met = Some((by, hits, no));
                no
            }
        };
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
    refused_of(cx, f, (o, spell), all, (i, rest, last), done)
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
    let ask = Asker::new(question::window(cx, f, Yield::default()).map(Asked::partial));
    let chosen = chosen.get(..i).unwrap_or(&[]);
    let before = active.target_hits(cx, o)?;
    let at = (&place.objects, chosen, &before);
    let own = (s.controller(), &recs);
    let out = unpayable(
        cx,
        &active,
        at,
        (place.players, rest),
        own,
        &ask,
        |cx, ask, d| {
            let b = Begun {
                f,
                o,
                more: [0; 8],
                life: 0,
                less: [0; 8],
            };
            begun_refuses(cx, ask, spell, (&b, d))
        },
    )?;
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
        Some(active) if !spell.targets.is_empty() => whole::hopeless(cx, active, who, spell, way),
        _ => Ok(false),
    }
}
