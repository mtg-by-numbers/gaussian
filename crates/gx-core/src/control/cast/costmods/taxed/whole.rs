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
//! Each place is first read alone ([`Search::alone`]): one whose every object adds a cost that
//! cannot be paid hides the cast, however many choices the others leave.
//!
//! The answer is first looked for with the card where it is. Where a condition or a static could
//! read a hand or the stack, a no is asked for again with the card on the stack (CR 601.2a).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use core::ops::Range;

use gx_prog::filter::{Filter, MAX_TARGET_REFS, atom, cmp, needs};
use gx_prog::spell::{FlexPip, GENERIC, Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::candidates::feasible::{joint, x as feasible_x};
use super::super::super::candidates::{candidates, candidates_with, named_slots, upto};
use super::super::super::convoke::TapPay;
use super::super::super::modes::target_range;
use super::super::super::origin::target_match::records;
use super::super::super::{MAX_MODES, SLOT_BASE, on_stack, origin, total};
use super::super::targeting::Hits;
use super::super::{Active, MAX_ACTIVE, apply_active};
use super::{Asker, Set, no_way};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::{Ctx, GameStore, StepError, admit, commander, question};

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
    /// The optional places and the words, and the places the cast does not fill.
    up_to: u16,
    skip: u8,
    /// The least X its targets allow, which `base` pays for already.
    x: u8,
}

impl Cast<'_> {
    fn fills(&self, i: usize) -> bool {
        !upto::optional(self.up_to, i) && self.skip >> i & 1 == 0
    }
}

/// What a target changes: the cost it adds, the X it needs, and how often each modifier applies
/// with it (an effect about the spell once in all, CR 601.2f).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Adds {
    more: Pips,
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

/// The targets chosen so far.
#[derive(Clone, Copy)]
struct Chosen {
    /// As a filter reads them, and all of them.
    refs: [u32; MAX_TARGET_REFS],
    all: [u32; 8],
    /// What they add to the cost, and the X they need.
    more: Pips,
    x: u8,
    /// How often each modifier applies for them.
    hits: Hits,
}

impl Chosen {
    const NONE: Self = Self {
        refs: [0; MAX_TARGET_REFS],
        all: [u32::MAX; 8],
        more: [0; 8],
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
            self.more = [0; 8];
        }
        for (m, n) in self.more.iter_mut().zip(adds.more) {
            *m = m.saturating_add(n);
        }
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
}

/// Whether the cast of `spell` for its printed cost, by `who` (seat, slot, card, face) and a
/// commander from the command zone if `command`, has no choice of targets whose added costs can
/// be paid (CR 601.2c, 601.2f, 601.2h): the listing leaves it out. `skip`: the places another way
/// of casting it takes.
#[cold]
#[inline(never)]
pub(super) fn hopeless<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    who: (u8, u16, u16, u8),
    spell: &Spell<'_>,
    (command, skip): (bool, u8),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (seat, slot, card, face) = who;
    let flex = if cx.env.flex_pips {
        prog.flex_pips(card, face)
    } else {
        &[]
    };
    let ways = flex
        .iter()
        .fold(1u32, |n, p| n.saturating_mul(p.options().into()));
    // A number of targets chosen first, or more ways to announce the symbols than are tried:
    // today's answer.
    if !active.sure()
        || ways > WAYS
        || prog.target_counts(spell.routine) != 0
        || prog.run_word(spell.routine) != 0
        || records(prog, card, face).n != 0
    {
        return Ok(false);
    }
    // CR 609.4b: with mana spent as though it were of another type, the symbols to announce are
    // not read as that permission leaves them.
    if prog.has_play_permits() && origin::top_permit::spends(cx, seat, card)?.any() {
        return Ok(false);
    }
    let x = if spell.targets.iter().any(|t| t.filter.reads_x()) {
        feasible_x::first(cx, spell, (slot, seat, 0), (false, false))?
    } else {
        Some(0)
    };
    let Some(x) = x else {
        return Ok(false);
    };
    let own = origin::listed_reduction(cx, seat, slot, (card, face))?;
    let ids = (slot, card, face);
    let (inc, red, only, grants) = apply_active(cx, Some(active), seat, ids, None, own);
    let cast = Cast {
        who,
        spell,
        flex,
        base: commander_base(cx, (slot, command), spell),
        mods: (inc, red, only),
        grants,
        up_to: prog.up_to_targets(spell.routine),
        skip: joint::inactive_mask(spell.targets, true, false, skip),
        x,
    };
    if !refused(cx, &cast, active)? {
        return Ok(false);
    }
    if !cx.env.cond_read && !cx.env.reads_hand_stack {
        return Ok(true);
    }
    let Some((mark, moved)) = on_stack::put(cx, (slot, seat), (spell.routine, face)) else {
        return Ok(false);
    };
    let no = moved.and_then(|moved| Ok(moved && refused(cx, &cast, active)?));
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, mark)?;
    no
}

/// Whether every choice of targets for `cast` is refused, of the board as it is.
fn refused<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cast: &Cast<'_>,
    active: &Active,
) -> Result<bool, StepError> {
    let (prog, spell) = (cx.env.derive.prog, cast.spell);
    let n = spell.targets.len().min(8);
    let mut s = Search {
        cast,
        active,
        ask: None,
        from: 0,
        left: TRIES,
        asks: ASKS,
    };
    if spell.modes == 0 {
        return Ok(!s.can(cx, 0..n)?);
    }
    // CR 700.2a: a mode is chosen only if its targets can be. A mode is chosen once (700.2d).
    let mut need = prog.mode_pick(spell.routine).least();
    let offsets = prog.mode_targets(spell.routine);
    for m in 0..u32::from(spell.modes).min(MAX_MODES) {
        if need == 0 {
            break;
        }
        let at = target_range(offsets, n, m);
        if s.can(cx, at)? {
            need -= 1;
        }
    }
    Ok(need != 0)
}

impl Search<'_> {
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
    /// cost that cannot be paid: the others can only add to it (CR 601.2f). It spends nothing of
    /// what the search may try.
    fn alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: Range<usize>,
    ) -> Result<bool, StepError> {
        let cast = self.cast;
        // Engine point (CR 601.2c, wrong): the choices of all places are tried, and no place alone.
        if gx_state::mutant::on("target-tax-no-place-alone")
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
        if earlier && (by_x || !(self.from..k).all(|i| cast.fills(i))) {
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
        // A player adds nothing (CR 601.2f reads the objects that are targets).
        while seats != 0 {
            let p = seats.trailing_zeros();
            seats &= seats - 1;
            let none = Adds {
                more: [0; 8],
                x: 0,
                hits: so.hits,
            };
            if self.fill(cx, rest.clone(), so.with(k, p, &none))? {
                return Ok(true);
            }
        }
        self.objects(cx, (t, k, last), (&objects, rest), so)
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
                if (adds.more == [0; 8] && adds.x <= cast.x) != free {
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
            let Some(x) = feasible_x::least(cx, t, (me, seat, 0), v)? else {
                return Ok(None);
            };
            x
        } else {
            0
        };
        // A target counts once, however often it is chosen (CR 601.2f).
        let (more, hits) = if so.all.contains(&v.to_u32()) {
            ([0; 8], so.hits)
        } else {
            self.active.added_by(cx, v, &so.hits)?
        };
        Ok(Some(Adds { more, x, hits }))
    }

    /// Whether the total with what the targets `so` add cannot be paid, on a clear no alone.
    fn refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        so: &Chosen,
    ) -> Result<bool, StepError> {
        let cast = self.cast;
        let mut more = so.more;
        // CR 107.3a: X once for each `{X}`.
        let up = so.x.saturating_sub(cast.x).saturating_mul(cast.spell.x);
        if let Some(g) = more.get_mut(GENERIC) {
            *g = g.saturating_add(up);
        }
        if more == [0; 8] {
            return Ok(false);
        }
        let ask = match &mut self.ask {
            Some(a) => a,
            None => {
                let (seat, slot, card, face) = cast.who;
                let tap = TapPay(card, face, cx.env.has_casting, cast.grants);
                let admit = admit::listing_spell(cx, (card, face), None);
                let asked = question::listed(cx, seat, (slot, tap), admit);
                self.ask.insert(Asker::new(asked))
            }
        };
        if let Some((m, no)) = ask.last
            && m == more
        {
            return Ok(no);
        }
        let adds = [cast.spell.additional, more];
        let (inc, red, only) = &cast.mods;
        let left = &mut self.asks;
        let no = no_way(cast.flex, (&cast.base, 0), &mut |base, life| {
            // Past the most totals asked about the answer is not known, which is no no.
            let Some(n) = left.checked_sub(1) else {
                return false;
            };
            *left = n;
            let total = crate::cost::total_any(base, &adds, inc, (only, red));
            ask.refuses(total, life)
        });
        ask.last = Some((more, no));
        Ok(no)
    }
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
