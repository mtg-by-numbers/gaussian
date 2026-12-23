//! `gx-core::control::cast::costmods::taxed`: a target that makes the spell cost more
//! (`flag::TARGETING` with `flag::INCREASE`) is no choice when the total with its added cost
//! cannot be paid (CR 601.2c, 601.2f, 601.2h; 05 "Dead ends"; #7013).
//!
//! The added cost of each candidate goes to the payment judge ([`crate::judge`]) with the total
//! the cast would then lock. A candidate is left out only on its clear no: what the judge does
//! not know stays offered, as does every candidate without an added cost, unasked. Any later
//! choice can only add to the total, or the question is not put ([`Active::sure`]).
//!
//! - [`list`]: the target decision of a cast, without the candidates [`refused`] leaves out.
//! - [`hopeless`]: whether the listing leaves the cast out, since a target it requires has only
//!   such candidates.
//!
//! Cost: one program flag when no card has a cost modifier; the walk that collects them when
//! one does; past that nothing while no permanent taxes its being a target.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use gx_prog::costmod::flag as mods;
use gx_prog::filter::needs;
use gx_prog::spell::{Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::candidates::feasible::joint;
use super::super::candidates::{candidates, listed, upto};
use super::super::convoke::TapPay;
use super::super::origin::target_match::records;
use super::super::{FLAGS, SLOT_BASE, flag, total};
use super::targeting::Hits;
use super::{Active, Listing, MAX_ACTIVE, apply_active};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::question::{self, Asked, Skip};
use crate::control::{Ctx, FrameRef, GameStore, StepError, admit, commander};
use crate::judge::{Answer, Plan, Question, Yield, judge};
use crate::legal::{Sink, class, code};

/// The slots of candidate objects, a bit each.
pub(in crate::control::cast) type Set = [u32; SLOT_WORDS];

/// The candidates of one place, and whether one of them is no object (a player is never taxed).
struct Place {
    objects: Set,
    player: bool,
}

impl Place {
    const NONE: Self = Self {
        objects: [0; SLOT_WORDS],
        player: false,
    };

    fn add(&mut self, c: u32) -> bool {
        match c.checked_sub(SLOT_BASE) {
            None => self.player = true,
            Some(s) => {
                if let Some(w) = self.objects.get_mut(s as usize / 32) {
                    *w |= 1 << (s % 32);
                }
            }
        }
        true
    }
}

/// [`kind`]: a modifier that makes a spell cost more for a target it has, and one that makes it
/// cost less.
const MORE: u8 = 1;
const LESS: u8 = 2;

/// What a modifier with these `flags` does by the spell's targets ([`MORE`], [`LESS`]).
#[inline(always)]
pub(super) fn kind(flags: u16) -> u8 {
    match flags & (mods::TARGETING | mods::INCREASE) {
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

    /// Whether a clear no about one target stays one whatever else the cast chooses: some row
    /// makes a target cost more, and none could make this one or a later one cost less (CR
    /// 601.2f).
    fn sure(&self) -> bool {
        // Engine point (CR 601.2c, 601.2f, 601.2h): the added cost is not looked at.
        self.by_target == MORE && !gx_state::mutant::on("target-tax-unread")
    }
}

/// Asks the judge about one total after another, with one reading of the position.
struct Asker {
    /// The reading; `None` when the judge is not asked about such a payment.
    asked: Option<Asked>,
    /// The last added cost asked about, and whether its total cannot be paid.
    last: Option<(Pips, bool)>,
}

impl Asker {
    fn new(asked: Result<Asked, Skip>) -> Self {
        Self {
            asked: asked.ok(),
            last: None,
        }
    }

    /// Whether `total` cannot be paid, on a clear no alone.
    fn refuses(&self, total: Pips) -> bool {
        // Engine point (wrong): what the judge does not know is a no.
        let hides = gx_state::mutant::on("target-tax-in-doubt-hides");
        let Some(a) = &self.asked else {
            return hides;
        };
        let q = Question {
            total,
            ..a.question()
        };
        let mut plan = Plan::NONE;
        let answer = judge(&q, &mut plan);
        answer == Answer::No || (hides && answer != Answer::Yes)
    }
}

/// Of the objects in `at`, those whose added cost makes the total one `total_of` gives that
/// cannot be paid. `chosen`: the targets the spell has, which give the hits `before`.
fn unpayable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (at, chosen, before): (&Set, &[u32], &Hits),
    ask: &mut Asker,
    mut total_of: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, &Pips) -> Result<Option<Pips>, StepError>,
) -> Result<Set, StepError> {
    let mut out: Set = [0; SLOT_WORDS];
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
        let more = active.added_by(cx, v, before)?;
        if more == [0; 8] {
            continue;
        }
        let no = match ask.last {
            Some((m, no)) if m == more => no,
            _ => {
                let no = total_of(cx, &more)?.is_some_and(|t| ask.refuses(t));
                ask.last = Some((more, no));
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
fn refused<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    let at = usize::from(f.at);
    // New targets for a copy or a changed target cost nothing (CR 115.7, 707.10c).
    if cx.read(at + FLAGS, 1) as u8 & flag::NEW_TARGETS != 0 {
        return Ok(None);
    }
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok(None);
    };
    let prog = cx.env.derive.prog;
    let mut active = Active::NONE;
    // More modifiers than are kept is a stall counted where the total is set.
    if Active::collect(cx, s.controller(), &mut active).is_err()
        || !active.sure()
        || records(prog, s.card, s.face).n != 0
    {
        return Ok(None);
    }
    let mut place = Place::NONE;
    let by = (s.controller(), 0);
    listed(cx, (specs, i), (o.slot, lookahead), by, |c| place.add(c))?;
    let chosen = super::super::targets_of(cx.g, o, i);
    // A cast with a spliced card, whose cost is more yet, is not asked about.
    let mut ask = Asker::new(question::window(cx, f, Yield::default()));
    let chosen = chosen.get(..i).unwrap_or(&[]);
    let before = active.target_hits(cx, o)?;
    let at = (&place.objects, chosen, &before);
    let out = unpayable(cx, &active, at, &mut ask, |cx, m| {
        let t = total::locked_with(cx, f, o, spell, &[0; 8], (1, *m))?;
        Ok(t.map(|t| t.saturating_pips()))
    })?;
    let left = place.player || out != place.objects;
    Ok((out != [0; SLOT_WORDS] && (left || done)).then_some(out))
}

/// Lists the candidates of place `i` of the spell `o` for `by`, cast in frame `f`, at the target
/// decision `sink` is for, but for those whose added cost cannot be paid ([`refused`]).
#[inline]
pub(in crate::control::cast) fn list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    (specs, i, lookahead, by): (&[Target], usize, bool, u8),
    sink: &mut Sink,
) -> Result<(), StepError> {
    // No card with a cost modifier: no candidate is asked about, and none is looked up.
    if !cx.env.derive.prog.has_cost_mods() {
        return listed(cx, (specs, i), (o.slot, lookahead), (by, 0), |c| {
            sink.push(code(class::CHOOSE, c))
        });
    }
    let done = sink.count() != 0;
    let out = refused(cx, f, (o, spell), (specs, i, lookahead), done)?;
    let held = |c: u32| {
        let slot = c.checked_sub(SLOT_BASE).map(|s| s as usize);
        let set = out.as_ref().zip(slot);
        set.is_some_and(|(set, s)| set.get(s / 32).is_some_and(|w| w >> (s % 32) & 1 != 0))
    };
    listed(cx, (specs, i), (o.slot, lookahead), (by, 0), |c| {
        held(c) || sink.push(code(class::CHOOSE, c))
    })
}

/// [`hopeless`] for a listing with the modifiers it collected, noted for another copy of the
/// card. Nothing past one flag while no permanent makes a target cost more.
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
    memo: &mut Listing<MODS, FLEX>,
    who: (u8, u16, u16, u8),
    spell: &Spell<'_>,
    how: (bool, u8),
) -> Result<bool, StepError> {
    let Some(active) = memo.active.as_ref().filter(|a| a.sure()) else {
        return Ok(false);
    };
    if spell.targets.is_empty() || !hopeless(cx, active, who, spell, how)? {
        return Ok(false);
    }
    let (card, face) = (who.2, who.3);
    // A commander's cast pays its tax too: its answer is its own.
    if !how.0 && memo.get_paid(card, face) == Some(true) {
        memo.note_paid(card, face, false);
    }
    Ok(true)
}

/// Whether the cast of `spell` for its printed cost, by `who` (seat, slot, card, face) and a
/// commander from the command zone if `command`, has a required target whose every candidate
/// adds a cost that cannot be paid (CR 601.2c, 601.2f, 601.2h): the listing leaves it out.
/// `skip`: the places another way of casting it takes.
#[cold]
#[inline(never)]
fn hopeless<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (seat, slot, card, face): (u8, u16, u16, u8),
    spell: &Spell<'_>,
    (command, skip): (bool, u8),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let flexible = cx.env.flex_pips && !prog.flex_pips(card, face).is_empty();
    // A choice of modes, a choice between costs, a number of targets chosen first, or a legal
    // target or a mana source that depends on where the card is: today's answer.
    if !active.sure()
        || spell.modes != 0
        || flexible
        || cx.env.reads_hand_stack
        || cx.env.cond_read
        || prog.target_counts(spell.routine) != 0
        || prog.run_word(spell.routine) != 0
        || records(prog, card, face).n != 0
    {
        return Ok(false);
    }
    let base = commander_base(cx, (slot, command), spell);
    let up_to = prog.up_to_targets(spell.routine);
    let skip = joint::inactive_mask(spell.targets, true, false, skip);
    let mut ask: Option<Asker> = None;
    for (i, t) in spell.targets.iter().enumerate().take(8) {
        if upto::optional(up_to, i)
            || skip >> i & 1 != 0
            || t.filter.needs & (needs::X | needs::TARGETS) != 0
        {
            continue;
        }
        let mut place = Place::NONE;
        candidates(cx, t, slot, (seat, 0), |c| place.add(c) && !place.player)?;
        if place.player || place.objects == [0; SLOT_WORDS] {
            continue;
        }
        let own = super::super::origin::listed_reduction(cx, seat, slot, (card, face))?;
        let ids = (slot, card, face);
        let (inc, red, only, grants) = apply_active(cx, Some(active), seat, ids, None, own);
        let ask = match &mut ask {
            Some(a) => a,
            None => {
                let tap = TapPay(card, face, cx.env.has_casting, grants);
                let admit = admit::listing_spell(cx, (card, face), None);
                ask.insert(Asker::new(question::listed(cx, seat, (slot, tap), admit)))
            }
        };
        let at = (&place.objects, &[][..], &[0; MAX_ACTIVE]);
        let out = unpayable(cx, active, at, ask, |_, m| {
            let adds = [spell.additional, *m];
            Ok(Some(crate::cost::total_any(
                &base,
                &adds,
                &inc,
                (&only, &red),
            )))
        })?;
        if out == place.objects {
            return Ok(true);
        }
    }
    Ok(false)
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
