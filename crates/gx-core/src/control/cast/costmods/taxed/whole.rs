//! `gx-core::control::cast::costmods::taxed::whole`: whether some whole choice of targets for a
//! spell not cast yet adds costs that can be paid together (CR 601.2c, 601.2f, 601.2h; #7049).
//!
//! The places a cast must fill are filled in order, an object without an added cost first, each
//! place read with the targets before it chosen. The costs the targets add are summed, one for
//! each object (CR 601.2f), an object that needs a higher X adds that, and the judge is asked
//! about the sum. The first choice it does not refuse ends the search, and so does the end of
//! [`TRIES`] or [`ASKS`]: only a certain no to every choice hides the cast. Of the objects that
//! change the cost alike and that every later place takes alike, one is tried ([`Alike`]). A modal
//! spell is hidden when fewer of its modes than it must choose have such a choice.
//!
//! What a target takes off the cost, by a permanent or by the spell's own words, is in the sum. A
//! place the cast may leave empty and a further mode could do that too, so with such a permanent
//! a spell that has one is not decided.
//!
//! Each place is first read alone ([`Search::alone`]): one whose every object adds a cost that
//! cannot be paid hides the cast, however many choices the others leave.
//!
//! The answer is first looked for with the card where it is. Where a condition or a static could
//! read a hand or the stack, a no is asked for again with the card on the stack (CR 601.2a).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

pub(in crate::control::cast) mod announced;
pub(super) mod together;

use core::ops::Range;

use gx_prog::filter::{Filter, MAX_TARGET_REFS, atom, cmp, needs};
use gx_prog::spell::{FlexPip, GENERIC, Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::super::candidates::feasible::{joint, x as feasible_x};
use super::super::super::candidates::{candidates, candidates_with, named_slots, upto};
use super::super::super::convoke::TapPay;
use super::super::super::modes::target_range;
use super::super::super::origin::inactive_alt_mask_for;
use super::super::super::origin::target_match::{Records, records};
use super::super::super::{MAX_MODES, SLOT_BASE, flex, on_stack, operand, origin, total};
use super::super::targeting::{Delta, Hits};
use super::super::{Active, MAX_ACTIVE, apply_active};
use super::{Asker, Set, Way, begun_raw, no_way, number, own};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::question::packed::{self, Of};
use crate::control::{Ctx, GameStore, StepError, admit, commander, question};
use crate::judge::Answer;
use crate::legal::{class, code};
use announced::Begun;

/// The most places filled in one search.
const TRIES: u16 = 96;

/// The most totals the judge is asked about in one search.
const ASKS: u16 = 768;

/// The most ways to announce a spell's hybrid and Phyrexian symbols that are asked about.
const WAYS: u32 = 32;

/// The most kinds of object told apart at one place; one past them is tried by itself.
const KINDS: usize = 8;

/// A cast in the listing: its caster, slot, card and face, and its cost but for its targets.
struct Cast<'a> {
    who: (u8, u16, u16, u8),
    spell: &'a Spell<'a>,
    flex: &'a [FlexPip],
    base: Pips,
    /// The increases, the reductions, and those of coloured mana alone.
    mods: (Pips, Pips, Pips),
    grants: u8,
    /// The spell's own reductions by its one target.
    recs: Records,
    /// The one mode asked about.
    mode: Option<u32>,
    /// The optional places and the words, and the places the cast does not fill.
    up_to: u16,
    skip: u8,
    /// The places of modes that are not chosen (CR 700.2c), and those whose target the cast has.
    off: u8,
    known: u8,
    /// The X the total has already: the least its targets allow in the listing, else what is announced.
    x: u8,
    /// The words whose number of targets X sets, as `Program::target_counts`, and that number, or a
    /// lower one while X is not announced.
    counts: u16,
    number: usize,
    /// Whether that X is the one announced, at which the targets must be legal.
    exact: bool,
    /// The play that the search is asked about, before the cast is begun.
    of: Option<(u8, Of)>,
    /// The cast begun, whose frame gives the total in place of the parts here.
    begun: Option<Begun>,
    /// A no is asked for once more with the card on the stack: that it leaves the hand is in no doubt.
    again: bool,
}

impl Cast<'_> {
    fn fills(&self, i: usize) -> bool {
        let open = if number::sets(self.counts, i) {
            // The whole word is asked about at its first place.
            self.number == 0 || !number::starts(self.counts, self.up_to, i)
        } else {
            upto::optional(self.up_to, i)
        };
        !open && (self.skip | self.off) >> i & 1 == 0
    }

    /// Whether what place `i` takes is known when a later place reads it, or no place reads it.
    fn told(&self, i: usize) -> bool {
        self.fills(i) || (self.off | self.known) >> i & 1 != 0
    }
}

/// What a target changes: the cost, the X it needs, and how often each modifier applies
/// with it (an effect about the spell once in all, CR 601.2f).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Adds {
    by: Delta,
    x: u8,
    hits: Hits,
}

/// What tells the objects of one place apart: what they change, and the later places that take them.
type Alike = (Adds, u8);

/// The kinds of object tried at one place, each with no way to pay.
struct Met([Option<Alike>; KINDS]);

impl Met {
    fn has(&self, a: Option<Alike>) -> bool {
        a.is_some() && self.0.contains(&a)
    }

    fn note(&mut self, a: Option<Alike>) {
        if let Some(m) = self.0.iter_mut().find(|m| m.is_none()) {
            *m = a;
        }
    }
}

/// Totals that the search refused, with the life owed besides. It reads them with the card on the stack,
/// so its no holds once the card is there.
#[derive(Clone, Copy)]
struct Lost([Option<(Pips, u16)>; KINDS]);

impl Lost {
    const NONE: Self = Self([None; KINDS]);

    /// Whether `total` and `life` are no less than one of them.
    fn has(&self, total: &Pips, life: u16) -> bool {
        let less = |(t, l): &(Pips, u16)| *l <= life && t.iter().zip(total).all(|(a, b)| a <= b);
        self.0.iter().flatten().any(less)
    }

    fn note(&mut self, total: Pips, life: u16) {
        if let Some(to) = self.0.iter_mut().find(|t| t.is_none()) {
            *to = Some((total, life));
        }
    }
}

/// The targets chosen so far.
#[derive(Clone, Copy)]
struct Chosen {
    /// As a filter reads them, and all of them.
    refs: [u32; MAX_TARGET_REFS],
    all: [u32; 8],
    /// What they change in the cost, and the X they need.
    by: Delta,
    x: u8,
    /// How often each modifier applies for them.
    hits: Hits,
}

impl Chosen {
    const NONE: Self = Self {
        refs: [0; MAX_TARGET_REFS],
        all: [u32::MAX; 8],
        by: Delta::NONE,
        x: 0,
        hits: [0; MAX_ACTIVE],
    };

    /// With `v` at place `k`, which changes what `adds` says.
    fn with(mut self, k: usize, v: u32, adds: &Adds) -> Self {
        if let Some(r) = self.refs.get_mut(k) {
            *r = v;
        }
        if let Some(r) = self.all.get_mut(k) {
            *r = v;
        }
        // Engine point (CR 601.2f, wrong): of the targets' added costs only the last is asked about.
        if gx_state::mutant::on("target-tax-each-alone") {
            self.by = Delta::NONE;
        }
        self.by = self.by.and(&adds.by);
        self.x = self.x.max(adds.x);
        self.hits = adds.hits;
        self
    }

    /// The targets before place `k` of the same word, which are other objects (CR 115.3).
    fn word(&self, cast: &Cast<'_>, k: usize) -> &[u32] {
        let mut lo = k;
        while lo > 0 && upto::continues(cast.up_to, lo) {
            lo -= 1;
        }
        self.all.get(lo..k).unwrap_or(&[])
    }

    /// Whether place `k` cannot have the player `p`, who is a target of the same word or of a place
    /// in `other`, a bit each, which `k` asks for another than (CR 115.3).
    fn player(&self, cast: &Cast<'_>, k: usize, other: u8, p: u32) -> bool {
        // Engine point (CR 115.3, wrong): one player is a target and another target too.
        !gx_state::mutant::on("target-tax-player-chosen-again")
            && (self.word(cast, k).contains(&p)
                || (self.all.iter().take(k).zip(0..)).any(|(&t, j)| t == p && other >> j & 1 != 0))
    }
}

/// One search.
struct Search<'a> {
    cast: &'a Cast<'a>,
    active: &'a Active,
    ask: Option<Asker>,
    /// The first place of the mode, how many places may still be filled, and how many totals asked
    /// about.
    from: usize,
    left: u16,
    asks: u16,
    lost: Lost,
}

/// Whether the cast of `spell` by `who` (seat, slot, card, face), made as `way` says, has no
/// choice of targets whose added costs can be paid (CR 601.2c, 601.2f, 601.2h): the listing leaves
/// it out.
#[cold]
#[inline(never)]
pub(super) fn hopeless<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    who: (u8, u16, u16, u8),
    spell: &Spell<'_>,
    way: Way,
) -> Result<bool, StepError> {
    // CR 601.2b, 702.174m: a gift costs nothing, so the spell with its promise may be payable.
    let gift = spell.gift && spell.targets.iter().any(|t| t.unkicked_only);
    Ok(hopeless_as(cx, active, who, spell, (way, way.branch == 2))?
        && (!gift || hopeless_as(cx, active, who, spell, (way, true))?))
}

/// [`hopeless`] with the targets of a spell that has its optional extra (`extra`), or has not.
fn hopeless_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    who: (u8, u16, u16, u8),
    spell: &Spell<'_>,
    (way, extra): (Way, bool),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (seat, slot, card, face) = who;
    let alt = way.branch == 1;
    let flex = if cx.env.flex_pips && way.printed_cost {
        prog.flex_pips(card, face)
    } else {
        &[]
    };
    let ways = flex
        .iter()
        .fold(1u32, |n, p| n.saturating_mul(p.options().into()));
    let by_x = spell.targets.iter().any(|t| t.filter.reads_x());
    let any_x = way.x.is_none() && spell.x != 0 && active.by_value(prog);
    if ways > WAYS || any_x || unread(cx, slot, (alt, by_x), active) {
        return Ok(false);
    }
    let by_cost = cx.env.has_casting.then_some((card, face, alt));
    let skip = unfilled(prog, spell, by_cost, extra);
    let more = active.eases() && chooses_more(prog, spell, skip);
    if more && !gx_state::mutant::on("target-tax-lone-target-eases") {
        return Ok(false);
    }
    // CR 609.4b: with mana spent as though it were of another type, the symbols to announce are
    // not read as that permission leaves them.
    if as_any_type(cx, seat, slot, card)? {
        return Ok(false);
    }
    let x = least_x(cx, spell, (slot, seat), way, by_x)?;
    let Some(x) = x else {
        return Ok(false);
    };
    let own = if cx.env.has_casting {
        origin::untargeted_reduction(cx, seat, slot, (card, face))?
    } else {
        [0; 8]
    };
    let ids = (slot, card, face);
    let (inc, red, only, grants) = apply_active(cx, Some(active), seat, ids, None, own);
    // What a cost choice takes depends on the way it is paid, which the total here has already.
    let recs = prog.casting(card, face);
    let of = Of::Play {
        code: code(class::CAST, operand(slot, face, 0)),
        way: if alt { packed::OTHER } else { 0 },
        // The total has the symbols, and the life for them comes with it.
        symbols: Some(0),
    };
    let of = (!recs.iter().any(|c| c.choice())).then_some((seat, of));
    // CR 601.2a: what is read of a hand or of a condition is asked again with the card on the stack.
    let again = cx.env.cond_read || cx.env.reads_hand_stack;
    let cast = Cast {
        who,
        spell,
        flex,
        base: commander_base(cx, (slot, way.command), spell),
        mods: (inc, red, only),
        grants,
        recs: records(prog, card, face),
        mode: way.mode,
        up_to: prog.up_to_targets(spell.routine),
        skip,
        off: 0,
        known: 0,
        x,
        counts: prog.target_counts(spell.routine),
        // With no X asked about, X = 0 needs no target of such a word and adds the least.
        number: way.x.filter(|_| !alt).map_or(0, usize::from),
        exact: way.x.is_some(),
        of,
        begun: None,
        again,
    };
    let mut lost = Lost::NONE;
    if !refused(cx, &cast, active, &mut lost)? {
        return Ok(false);
    }
    if !again {
        return Ok(true);
    }
    let Some((mark, moved)) = on_stack::put(cx, (slot, seat), (spell.routine, face)) else {
        return Ok(false);
    };
    let no = moved.and_then(|moved| Ok(moved && refused(cx, &cast, active, &mut lost)?));
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, mark)?;
    no
}

/// The places of `spell` that a cast paid so does not fill (CR 601.2c), as a bit set. `by_cost`: its
/// card, its face and whether its alternative cost is paid, where the program has such costs.
fn unfilled(
    prog: &dyn Program,
    spell: &Spell<'_>,
    by_cost: Option<(u16, u8, bool)>,
    kicked: bool,
) -> u8 {
    let skip = by_cost.map_or(0, |(card, face, alt)| {
        inactive_alt_mask_for(prog, card, face, alt)
    });
    joint::inactive_mask(spell.targets, kicked, skip)
}

/// Whether the cast could choose something besides, a further mode or a place that it may leave empty
/// (`skip`: those it does not fill): that could take something off the cost (CR 601.2f).
fn chooses_more(prog: &dyn Program, spell: &Spell<'_>, skip: u8) -> bool {
    let up_to = prog.up_to_targets(spell.routine);
    let empty = |i| upto::optional(up_to, i) || skip >> i & 1 != 0;
    let modes = spell.modes != 0
        && (prog.mode_pick(spell.routine).max > 1 || !prog.mode_costs(spell.routine).is_empty());
    modes || (0..spell.targets.len().min(8)).any(empty)
}

/// The X that the cost given has: the one asked about, or the least that the targets allow.
fn least_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (slot, seat): (u16, u8),
    way: Way,
    by_x: bool,
) -> Result<Option<u8>, StepError> {
    if way.x.is_some() || !by_x {
        return Ok(way.x.or(Some(0)));
    }
    let kicked = way.branch == 2;
    feasible_x::first(cx, spell, (slot, seat, 0), (false, kicked))
}

/// Whether an alternative cost has an X (CR 107.3a) that a target or a modifier reads (CR 202.3e):
/// the search does not read these, and the spell is offered as before. Else that X changes only what
/// is given up for the cost, not the total.
fn unread<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    (alt, by_x): (bool, bool),
    active: &Active,
) -> bool {
    let prog = cx.env.derive.prog;
    // Engine point (CR 118.9, wrong): a cost with an X of its own is not asked about.
    let whole = gx_state::mutant::on("target-tax-alternative-x-unread");
    alt && (by_x
        || (whole || active.by_value(prog)) && feasible_x::alt_leg(cx.g, prog, slot).is_some())
}

/// Whether `seat` may spend mana as though it were of another type for the card in `slot`.
fn as_any_type<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    card: u16,
) -> Result<bool, StepError> {
    Ok(
        (cx.env.derive.prog.has_play_permits()
            && origin::top_permit::spends(cx, seat, card)?.any())
            || origin::exile_permit::held_any(cx, seat, slot).any(),
    )
}

/// Whether every choice of targets for `cast` is refused, of the board as it is.
fn refused<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cast: &Cast<'_>,
    active: &Active,
    lost: &mut Lost,
) -> Result<bool, StepError> {
    let mut s = Search {
        cast,
        active,
        ask: None,
        from: 0,
        left: TRIES,
        asks: ASKS,
        lost: *lost,
    };
    let no = s.none(cx);
    *lost = s.lost;
    no
}

impl Search<'_> {
    /// Whether no choice of modes and targets can be paid for.
    fn none<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<bool, StepError> {
        let cast = self.cast;
        let (prog, spell) = (cx.env.derive.prog, cast.spell);
        let n = spell.targets.len().min(8);
        if spell.modes == 0 {
            return Ok(!self.can(cx, 0..n)?);
        }
        let offsets = prog.mode_targets(spell.routine);
        if let Some(m) = cast.mode {
            return Ok(!self.can(cx, target_range(offsets, n, m))?);
        }
        // CR 700.2a: a mode is chosen only if its targets can be. A mode is chosen once (700.2d).
        let mut need = prog.mode_pick(spell.routine).least();
        for m in 0..u32::from(spell.modes).min(MAX_MODES) {
            if need == 0 {
                break;
            }
            let at = target_range(offsets, n, m);
            if self.can(cx, at)? {
                need -= 1;
            }
        }
        Ok(need != 0)
    }

    /// Whether the places `at` of one mode can be filled for a total that is not refused, or that
    /// is not told.
    fn can<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: Range<usize>,
    ) -> Result<bool, StepError> {
        if self.alone(cx, at.clone())? {
            return Ok(false);
        }
        self.from = at.start;
        self.fill(cx, at, Chosen::NONE)
    }

    /// Whether one of several places `at` takes only targets each of which, chosen alone, adds a
    /// cost that cannot be paid: the others can only add to it, or it is not asked (CR 601.2f). It
    /// spends nothing of what the search may try.
    fn alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: Range<usize>,
    ) -> Result<bool, StepError> {
        let cast = self.cast;
        // Engine point (CR 601.2c, wrong): the choices of all places are tried, and no place alone.
        if gx_state::mutant::on("target-tax-no-place-alone")
            || self.active.eases()
            || at.clone().filter(|&k| cast.fills(k)).count() < 2
        {
            return Ok(false);
        }
        let (left, asks) = (self.left, self.asks);
        for k in at.filter(|&k| cast.fills(k)) {
            let t = cast.spell.targets.get(k);
            // What a place takes that reads an earlier target is not known alone.
            if t.is_none_or(|t| t.filter.needs & needs::TARGETS != 0) {
                continue;
            }
            (self.from, self.left, self.asks) = (k, TRIES, ASKS);
            let can = self.fill(cx, k..k + 1, Chosen::NONE)?;
            (self.left, self.asks) = (left, asks);
            if !can {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the places `at`, after the targets `so`, can be filled for a total that is not
    /// refused, or too many ways are tried to tell.
    fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: Range<usize>,
        so: Chosen,
    ) -> Result<bool, StepError> {
        let (cast, (seat, me, ..)) = (self.cast, self.cast.who);
        let mut places = at.clone().filter(|&i| cast.fills(i));
        let Some(k) = places.next() else {
            return Ok(!self.refuses(cx, &so)?);
        };
        let last = places.next().is_none();
        let Some(t) = cast.spell.targets.get(k) else {
            return Ok(true);
        };
        let earlier = t.filter.needs & needs::TARGETS != 0;
        let by_x = t.filter.reads_x();
        // A place that reads one the cast may leave empty, or X beside another target.
        if earlier && (by_x || !(self.from..k).all(|i| cast.told(i))) {
            return Ok(true);
        }
        let Some(left) = self.left.checked_sub(1) else {
            return Ok(true);
        };
        self.left = left;
        let (mut objects, mut seats) = ([0u32; SLOT_WORDS], 0u32);
        let mut add = |c: u32| {
            match c.checked_sub(SLOT_BASE) {
                None => seats |= 1 << (c & 31),
                Some(s) => {
                    if let Some(w) = objects.get_mut(s as usize / 32) {
                        *w |= 1 << (s % 32);
                    }
                }
            }
            true
        };
        if by_x && !t.players {
            let layout = cx.layout_seats();
            objects = named_slots(cx, t.zones, layout);
        } else {
            candidates_with(cx, t, me, (seat, 0), Some(&so.refs), &mut add)?;
        }
        let rest = k + 1..at.end;
        if number::sets(cast.counts, k) {
            // Another place could take an object of the word again, which then adds nothing.
            return if last && !by_x && cast.recs.n == 0 {
                self.word(cx, k, (&objects, seats), so)
            } else {
                Ok(true)
            };
        }
        let other = joint::excluded(t, false);
        // A player adds nothing (CR 601.2f reads the objects that are targets).
        while seats != 0 {
            let p = seats.trailing_zeros();
            seats &= seats - 1;
            if so.player(cast, k, other, p) {
                continue;
            }
            let none = Adds {
                by: Delta::NONE,
                x: 0,
                hits: so.hits,
            };
            if self.fill(cx, rest.clone(), so.with(k, p, &none))? {
                return Ok(true);
            }
        }
        self.objects(cx, (t, k, last), (&objects, rest), so)
    }

    /// [`Self::fill`] with as many targets as X says for the word of place `k`, the last one asked
    /// about, of the `objects` and as many `seats` as it takes.
    fn word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        k: usize,
        (objects, seats): (&Set, u32),
        so: Chosen,
    ) -> Result<bool, StepError> {
        let me = self.cast.who.1;
        let own = cx.g.regions().slots.get(usize::from(me)).map(|s| {
            ObjRef {
                slot: me,
                incarnation: s.incarnation,
            }
            .to_u32()
        });
        let pool = number::Pool {
            objects,
            free: seats.count_ones(),
            not: own,
            others: &so.all,
        };
        let number = self.cast.number;
        let crowd = number::Crowd::of(cx, self.active, &pool)?;
        let prog = cx.env.derive.prog;
        let Some(sums) = number::least(prog, self.active, (&crowd, None), &so.hits, number) else {
            return Ok(true);
        };
        for sum in sums.each() {
            let adds = Adds {
                by: *sum,
                x: 0,
                hits: so.hits,
            };
            if !self.refuses(cx, &so.with(k, u32::MAX, &adds))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// [`Self::fill`] with the objects of the place `k`: those that add nothing first.
    fn objects<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (t, k, last): (&Target, usize, bool),
        (objects, rest): (&Set, Range<usize>),
        so: Chosen,
    ) -> Result<bool, StepError> {
        let (cast, me) = (self.cast, self.cast.who.1);
        let word = so.word(cast, k);
        let later = self.later(cx, rest.clone())?;
        let mut met = Met([None; KINDS]);
        for free in [true, false] {
            for slot in bits(objects) {
                let Some(s) = cx.g.regions().slots.get(usize::from(slot)) else {
                    continue;
                };
                let v = ObjRef {
                    slot,
                    incarnation: s.incarnation,
                };
                let r = v.to_u32();
                if slot == me || word.contains(&r) {
                    continue;
                }
                let Some(adds) = self.kind(cx, t, v, &so)? else {
                    continue;
                };
                if (adds.by.more == [0; 8] && adds.x <= cast.x) != free {
                    continue;
                }
                // An object that is a target already is like no other: chosen again it adds nothing.
                let told = last || !so.all.contains(&r);
                let alike = later.as_ref().filter(|_| told);
                let alike = alike.map(|l| (adds, takes(l, slot)));
                if met.has(alike) {
                    continue;
                }
                if self.fill(cx, rest.clone(), so.with(k, r, &adds))? {
                    return Ok(true);
                }
                met.note(alike);
            }
        }
        Ok(false)
    }

    /// The objects each of the places `rest` takes, whatever is chosen before it; `None` when one of
    /// them reads X, or an earlier target for more than being another object (CR 115.3): objects
    /// that change the cost alike are then not told to be alike.
    fn later<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        rest: Range<usize>,
    ) -> Result<Option<[Set; 8]>, StepError> {
        let (cast, (seat, me, ..)) = (self.cast, self.cast.who);
        let mut out = [[0; SLOT_WORDS]; 8];
        for j in rest.filter(|&j| cast.fills(j)) {
            let (Some(t), Some(set)) = (cast.spell.targets.get(j), out.get_mut(j)) else {
                return Ok(None);
            };
            if !only_another(&t.filter) {
                return Ok(None);
            }
            candidates(cx, t, me, (seat, 0), |c| {
                if let Some(s) = c.checked_sub(SLOT_BASE)
                    && let Some(w) = set.get_mut(s as usize / 32)
                {
                    *w |= 1 << (s % 32);
                }
                true
            })?;
        }
        Ok(Some(out))
    }

    /// What the target `v` of `t` changes beside the targets `so`; `None` when no X makes it legal.
    fn kind<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: &Target,
        v: ObjRef,
        so: &Chosen,
    ) -> Result<Option<Adds>, StepError> {
        let (seat, me, ..) = self.cast.who;
        let x = if t.filter.reads_x() {
            let of = (me, seat, 0);
            let x = if self.cast.exact {
                let at = feasible_x::at_which(cx, t, of, v)?;
                Some(self.cast.x).filter(|x| at >> x.min(&63) & 1 != 0)
            } else {
                feasible_x::least(cx, t, of, v)?
            };
            let Some(x) = x else {
                return Ok(None);
            };
            x
        } else {
            0
        };
        // A target counts once, however often it is chosen (CR 601.2f).
        let (by, hits) = if so.all.contains(&v.to_u32()) {
            (Delta::NONE, so.hits)
        } else {
            self.active.added_by(cx, v, &so.hits)?
        };
        let by = by.and(&own(cx, seat, v, &self.cast.recs));
        Ok(Some(Adds { by, x, hits }))
    }

    /// Whether the total with what the targets `so` add cannot be paid, on a clear no alone.
    fn refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        so: &Chosen,
    ) -> Result<bool, StepError> {
        let cast = self.cast;
        let mut by = so.by;
        // CR 107.3a: X once for each `{X}`.
        let up = so.x.saturating_sub(cast.x).saturating_mul(cast.spell.x);
        if let Some(g) = by.more.get_mut(GENERIC) {
            *g = g.saturating_add(up);
        }
        // The listing asked about the cost with the best of the spell's own reductions.
        if by.more == [0; 8] {
            return Ok(false);
        }
        let ask = match &mut self.ask {
            Some(a) => a,
            None => {
                let (seat, slot, card, face) = cast.who;
                let tap = TapPay(card, face, cx.env.has_casting, cast.grants);
                let admit = admit::listing_spell(cx, (card, face), None);
                let asked = question::listed(cx, seat, (slot, tap), admit, !cast.again);
                self.ask.insert(Asker::new(cast.of, asked))
            }
        };
        if let Some((d, no)) = ask.last
            && d == by
        {
            return Ok(no);
        }
        if let Some(b) = cast.begun {
            let no = begun(cx, (ask, &mut self.asks), cast.spell, (&b, &by))?;
            ask.last = Some((by, no));
            return Ok(no);
        }
        let adds = [cast.spell.additional, by.more];
        let (inc, red, only) = &cast.mods;
        let less = by.and(&Delta {
            more: [0; 8],
            less: *red,
            only: *only,
        });
        let (left, lost) = (&mut self.asks, &mut self.lost);
        let no = no_way(cast.flex, (&cast.base, 0), &mut |base, life| {
            // Past the most totals asked about the answer is not known, which is no no.
            let Some(n) = left.checked_sub(1) else {
                return false;
            };
            *left = n;
            let total = crate::cost::total_any(base, &adds, inc, (&less.only, &less.less));
            if lost.has(&total, life) {
                return true;
            }
            let no = ask.searched(cx, total, life).map(|can| !can);
            if no == Some(true) {
                lost.note(total, life);
            }
            no.unwrap_or_else(|| ask.judged(total, life) == Answer::No)
        });
        ask.last = Some((by, no));
        Ok(no)
    }
}

/// Whether the total of the cast `b` with what its targets change, `by`, cannot be paid, whichever way
/// the symbols still to be announced are paid (CR 107.4e, 601.2b). `left`: how many totals may still be
/// asked about.
fn begun<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (ask, left): (&mut Asker, &mut u16),
    spell: &Spell<'_>,
    (b, by): (&Begun, &Delta),
) -> Result<bool, StepError> {
    let flex = flex::to_come(cx, b.f, b.o).get(b.told..).unwrap_or(&[]);
    let ways = (flex.iter()).fold(1u32, |n, p| n.saturating_mul(p.options().into()));
    // Engine point (CR 601.2b, wrong): a symbol not announced yet costs nothing. So it is where there
    // are too many ways to ask about each.
    let free = ways > WAYS || gx_state::mutant::on("target-tax-symbols-to-come-free");
    let flex = if free { &[] } else { flex };
    let mut failed = Ok(());
    let no = no_way(flex, (&b.more, b.life), &mut |more, life| {
        // Past the most totals asked about the answer is not known, which is no no.
        let Some(n) = left.checked_sub(1) else {
            return false;
        };
        *left = n;
        let b = Begun {
            more: *more,
            life,
            ..*b
        };
        let said = match ask.said.take() {
            // What is said of a total holds for others with the same life.
            Some(mut said) if life == 0 => {
                let more = Delta {
                    more: *more,
                    ..Delta::NONE
                };
                let no = said.refuses(&by.and(&more), |_| begun_raw(cx, ask, spell, (&b, by)));
                ask.said = Some(said);
                no
            }
            said => {
                ask.said = said;
                begun_raw(cx, ask, spell, (&b, by)).map(|a| a == Answer::No)
            }
        };
        said.unwrap_or_else(|e| {
            failed = Err(e);
            false
        })
    });
    failed.map(|()| no)
}

/// The places whose objects in `later` have the one in `slot`, a bit each.
fn takes(later: &[Set; 8], slot: u16) -> u8 {
    let has = |s: &Set| {
        s.get(usize::from(slot) / 32)
            .is_some_and(|w| w >> (slot % 32) & 1 != 0)
    };
    (later.iter().zip(0..8)).fold(0, |out, (s, j)| out | u8::from(has(s)) << j)
}

/// Whether `f` reads neither X nor an earlier target, but to ask for another object (CR 115.3).
fn only_another(f: &Filter) -> bool {
    if f.needs & (needs::TARGETS | needs::X | needs::OPERANDS) == 0 {
        return true;
    }
    // With more clauses than one an object could pass by the part that asks for another alone.
    let mut rest = *f;
    let mut n = 0;
    for a in f.atoms.iter().take(usize::from(f.atoms_n)) {
        if a.kind == atom::TARGET_REF && a.cmp == cmp::NE {
            continue;
        }
        if let Some(to) = rest.atoms.get_mut(usize::from(n)) {
            *to = *a;
            n += 1;
        }
    }
    rest.atoms_n = n;
    f.n <= 1 && rest.with_needs().needs & (needs::TARGETS | needs::X | needs::OPERANDS) == 0
}

/// `spell`'s mana cost with the tax of a commander cast from the command zone (CR 903.8).
fn commander_base<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, command): (u16, bool),
    spell: &Spell<'_>,
) -> Pips {
    let tax = if command {
        commander::tax(cx.g, slot)
    } else {
        0
    };
    total::with_generic(spell.cost, tax)
}
