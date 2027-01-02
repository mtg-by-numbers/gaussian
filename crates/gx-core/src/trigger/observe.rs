//! `gx-core::trigger::observe`: the matching half of the observe step.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").
//! One phase's matching over a batch: the candidate bucket, the entry tests
//! (qualifier, subject filter, "one or more", the intervening "if") and the
//! match list they fill. Moved out of `trigger.rs` unchanged.

use super::group::{EntryMatch, batch_in_matches, batch_in_pending, same_ability};
use super::subject::subject_of;
use super::{
    Match, Matches, TrigError, bits, carry, dmgtrig, group, last_removed, link, program, slot_of,
    subject, turn_no,
};
use crate::act::lki::BeforeRow;
use gx_state::event::emit::{kind_of, pile};
use gx_state::event::{EmitStore, Event, EventKind as K, bucket};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::{self, Cause, ZoneClass, unpack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};
use gx_view::trig_index::{self, ABILITY_RECORD, Bits, TrigIndex, condition, filter, flags};

/// The candidate entries for `ev`: one AND of the kind bit, the class
/// bit for a `ZoneMove`, then its bucket (08 "Per-event cost").
// inline(always): called apart it costs `trigger_wipe` 1.0% of its instructions (4 seats, batch 25).
#[inline(always)]
pub(super) fn candidates<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &TrigIndex<'_>,
    ev: &Event,
    from: u8,
) -> Option<Bits> {
    let kind = kind_of(ev.kind)?;
    if idx.kinds() & kind.mask() == 0 {
        return None;
    }
    let cl = if kind == K::ZoneMove {
        let mut c = move_class(g, ev, from);
        // Engine point (CR 111.7, 603.6c, 603.10a): wrong, a token that leaves
        // the battlefield for a zone other than a graveyard is classed as
        // ceasing to exist on the spot, a move no leaves ability hears.
        if gx_state::mutant::on("token-leaving-ceases-at-once") && token_left(g, ev, c) {
            c = ZoneClass::Cease;
        }
        if ev.cause == Cause::Play as u8 && c != ZoneClass::Enter {
            return Some(played_elsewhere(idx, c));
        }
        if ev.b & pile::ORIG_DEST != 0 {
            return split_pile_candidates(g, idx, ev, (from, c));
        }
        if idx.zq() & (1 << c as u16) == 0 {
            return None;
        }
        c
    } else {
        ZoneClass::Enter
    };
    Some(idx.bucket(bucket::id(kind, cl)))
}

/// Candidate entries for a merged or melded permanent whose components split across two
/// destinations (`ORIG_DEST`; CR 731.3e, 903.9c): unions both destination buckets.
#[cold]
#[inline(never)]
fn split_pile_candidates<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &TrigIndex<'_>,
    ev: &Event,
    (from, c1): (u8, ZoneClass),
) -> Option<Bits> {
    let to2 = unpack_dest(ev.b >> 8).0;
    let c2 = zone::zone_class(ev.cause, from, to2, g.regions().n);
    let m1 = idx.zq() & (1 << c1 as u16) != 0;
    let m2 = c2 != c1 && idx.zq() & (1 << c2 as u16) != 0;
    if !m1 && !m2 {
        return None;
    }
    let mut set = if m1 {
        idx.bucket(bucket::id(K::ZoneMove, c1))
    } else {
        [0; _]
    };
    if m2 {
        for (to, of) in set.iter_mut().zip(idx.bucket(bucket::id(K::ZoneMove, c2))) {
            *to |= of;
        }
    }
    Some(set)
}

/// The candidate entries for a land play whose land goes to another zone than the battlefield (a
/// move of class `c`; CR 614.6): those that hear such a move, and those that hear the play itself
/// (CR 305.1, 116.2a), which happened wherever the land is put.
#[cold]
#[inline(never)]
fn played_elsewhere(idx: &TrigIndex<'_>, c: ZoneClass) -> Bits {
    let mut set = idx.bucket(bucket::id(K::ZoneMove, c));
    // Engine point (CR 305.1, 614.6): wrong, only a land that enters was played.
    if !gx_state::mutant::on("land-play-heard-only-as-it-enters") {
        let plays = idx.bucket(bucket::id(K::ZoneMove, ZoneClass::Other));
        for (to, of) in set.iter_mut().zip(plays) {
            *to |= of;
        }
    }
    set
}

/// The class of the `ZoneMove` `ev` from zone `from`, as a trigger hears it. A phased-in permanent
/// that leaves the game with its owner leaves the battlefield (CR 603.6c, 800.4a), though it goes
/// to no zone; one that becomes part of a melded permanent does not.
pub(super) fn move_class<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, from: u8) -> ZoneClass {
    let n = g.regions().n;
    let c = zone::zone_class(ev.cause, from, unpack_dest(ev.c()).0, n);
    // Engine point (CR 603.6c, 708.9): wrong, one that lay face down, whose card the row names, is unheard.
    let part = crate::act::entering::meld::is_meld_cease(ev)
        || ev.b != 0 && gx_state::mutant::on("face-down-leaving-with-its-owner-is-unheard");
    if c == ZoneClass::Cease && from == zone::battlefield(n) && !part && phased_in(g, ev) {
        return ZoneClass::LeaveOther;
    }
    c
}

/// Whether the object `ev` moves out of the game is phased in: only then is its leaving heard.
#[cold]
#[inline(never)]
fn phased_in<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    // Engine point (CR 603.6c): wrong, a permanent that leaves with its owner is heard by nothing.
    if gx_state::mutant::on("leaving-with-its-owner-is-unheard") {
        return false;
    }
    let phased_out = slot_of(g, ev.a)
        .and_then(|si| g.regions().slots.get(si))
        .is_some_and(|s| s.status & zone::status::PHASED_OUT != 0);
    // Engine point (CR 702.26b): wrong, one that is phased out is heard too.
    !phased_out || gx_state::mutant::on("phased-out-leaving-with-its-owner-is-heard")
}

/// Whether `ev` moves a token from the battlefield to a zone other than a
/// graveyard (class `c`): the engine point of [`candidates`].
#[cold]
#[inline(never)]
fn token_left<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, c: ZoneClass) -> bool {
    let leaves = matches!(
        c,
        ZoneClass::LeaveExile
            | ZoneClass::LeaveHand
            | ZoneClass::LeaveLibrary
            | ZoneClass::LeaveOther
    );
    let Some(si) = slot_of(g, ev.a).filter(|_| leaves) else {
        return false;
    };
    (g.regions().slots.get(si)).is_some_and(|s| s.status & zone::status::TOKEN != 0)
}

/// The controller of an entry's source (CR 603.3a): the delayed record's
/// controller, or on the battlefield the source's layer-2 controller from
/// `chars` (D12, CR 613.1b; pre-batch in phase 2), else the slot's.
pub(super) fn controller_of<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    e: &TrigEntry,
) -> u8 {
    if e.flags & flags::DELAYED != 0 {
        return g
            .facts()
            .delayed
            .get(e.row as usize)
            .map_or(0, |d| d.controller);
    }
    // Engine point (CR 603.3a): the ability is the active player's, whoever
    // controlled its source when it triggered.
    if gx_state::mutant::on("trigger-controller-active") {
        return g.regions().turn_plan.active;
    }
    let Some(si) = slot_of(g, e.source) else {
        return 0;
    };
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    r.slots.get(si).map_or(0, |s| {
        if s.zone == bf
            && gx_state::mutant::on("command-zone-trigger-for-the-owner-of-a-stolen-one")
        {
            // Engine point (CR 113.8, 603.3a): a permanent's trigger is its owner's.
            s.owner()
        } else if s.zone == bf {
            chars::get(&d.view(), si).map_or(s.controller(), |c| c.controller())
        } else {
            s.controller()
        }
    })
}

/// The seat an event names: its seat operand, else the active seat (a
/// `StepBegin` names the active seat's step, CR 503).
pub(super) fn event_seat<G: Source + ?Sized>(g: &G, ev: &Event) -> u8 {
    match ev.seat() {
        15 => g.facts().active,
        s => s,
    }
}

/// An event as observed: the row and its object (08 "Observe": `subject(E)`).
pub(super) struct Seen<'a> {
    pub(super) ev: &'a Event,
    /// The rows of the batch `ev` is one of ([`Seen::later`], [`Seen::earlier`]).
    pub(super) rows: &'a [Event],
    pub(super) subject: u32,
    pub(super) from: u8, // `Match::from`
    /// The row's place in the batch (its `Matches::before` slot).
    pub(super) ri: usize,
    /// The card a discard row discards or a land play plays (`BeforeRow::discarded`), or of damage the toughness it
    /// was dealt to (`BeforeRow::with_toughness`).
    pub(super) card: u16,
    /// Packed component of a leaving merged/melded permanent observed in phase 2 (`look_back`),
    /// or `0` for every ordinary observation (CR 603.10a, 731.3, 713.8).
    pub(super) pile_comp: u32,
}

impl<'a> Seen<'a> {
    /// Row `ri` of `rows`, `ev`, with its object and its pre-batch record.
    pub(super) fn of(
        (rows, ri, ev): (&'a [Event], usize, &'a Event),
        subject: u32,
        before: BeforeRow,
    ) -> Self {
        Seen {
            ev,
            rows,
            subject,
            from: before.zone(),
            ri,
            card: before.discarded(),
            pile_comp: 0,
        }
    }

    /// The events of the batch after `ev`: their folds are already in the
    /// seat tallies (CR 603.2, 119.9).
    pub(super) fn later(&self) -> &'a [Event] {
        self.rows.get(self.ri + 1..).unwrap_or(&[])
    }

    /// The events of the batch before `ev`.
    pub(super) fn earlier(&self) -> &'a [Event] {
        self.rows.get(..self.ri).unwrap_or(&[])
    }
}

/// Whether delayed entry `e`'s event names the object its record follows,
/// when it follows one (CR 603.7c; `link::NAMED`).
pub(super) fn named_ok<G: Source + ?Sized>(g: &G, e: &TrigEntry, at: &Seen<'_>) -> bool {
    g.facts().delayed.get(e.row as usize).is_none_or(|r| {
        // CR 702.55c, 400.7, 800.4a: a Haunt delayed trigger (`PROGRAM` + `reserve != 0`) fires only
        // while the haunting card (`r.source`) is still in exile.
        if r.subject_filter == gx_prog::delayed::PROGRAM
            && r.reserve != 0
            && !gx_state::mutant::on("haunt-triggers-after-leaving-exile")
        {
            let facts = g.facts();
            let in_exile =
                gx_state::store::resolve(facts.slots, gx_state::store::ObjRef::from_u32(r.source))
                    .and_then(|si| facts.slots.get(usize::from(si)))
                    .is_some_and(|s| s.zone == zone::exile(facts.n));
            if !in_exile {
                return false;
            }
        }
        let dealt_to = r.flags & link::DEALT_TO != 0;
        // CR 603.7c, 510.2: a damage event's followed object is its source, not a moved object.
        let who = if at.ev.kind == K::DamageDealt as u8
            && !gx_state::mutant::on("delayed-damage-names-none")
        {
            dmgtrig::followed(at.ev, dealt_to)
        } else {
            at.subject
        };
        // CR 603.7c, 120.3: damage dealt to the player the record keeps.
        // Engine point (CR 603.7c): wrong, damage to any player triggers it.
        if dealt_to && r.player != 0 && !gx_state::mutant::on("delayed-damage-to-any-player") {
            return at.ev.b == u32::from(r.player) - 1;
        }
        r.flags & link::NAMED == 0
                || r.named == who
                // Engine point (CR 603.7c): any object's event triggers it.
                || gx_state::mutant::on("delayed-named-ignored")
    })
}

/// The subject filter (08 "Observe": `sig_test` and the residual ops).
// inline(always): called apart it costs `trigger_wipe` 0.6% of its instructions (4 seats, batch 25).
#[inline(always)]
pub(super) fn subject_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let ev = at.ev;
    let f = e.subject_filter;
    if f & filter::PROGRAM != 0 {
        // A delayed record's entry names its row's routine past `ABILITY_RECORD`.
        let row = TrigEntry {
            ability: e.ability & !ABILITY_RECORD,
            ..*e
        };
        return program::subject_ok(g, d, prog, &row, at, ctl);
    }
    if f & filter::YOUR_SEAT != 0 {
        // CR 122.6: an object's removal row names its remover, or no player.
        let s = if ev.kind == K::RemoveCounters as u8 && ev.a != 0 {
            last_removed::remover(g, ev)
        } else {
            event_seat(g, ev)
        };
        if s != ctl {
            return false;
        }
    }
    if f & (filter::CREATURE | filter::YOURS | filter::OTHER | filter::SELF) == 0 {
        return true;
    }
    if kind_of(ev.kind) != Some(K::ZoneMove) {
        return false;
    }
    let same = at.subject == e.source;
    if (f & filter::OTHER != 0 && same) || (f & filter::SELF != 0 && !same) {
        return false;
    }
    if f & filter::SELF != 0 && f & (filter::CREATURE | filter::YOURS) == 0 {
        return true;
    }
    let v = d.view();
    let Some(ch) = slot_of(g, at.subject).and_then(|si| chars::get(&v, si)) else {
        return false;
    };
    (f & filter::CREATURE == 0 || chars::types(&ch) & trig_index::TYPE_CREATURE != 0)
        && (f & filter::YOURS == 0 || ch.controller() == ctl)
}

/// Runs condition `c` for controller `ctl` (CR 603.4, 603.8).
pub fn condition_holds<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &D,
    c: u16,
    ctl: u8,
) -> bool {
    let f = g.facts();
    match c {
        condition::NONE => true,
        condition::LIFE_10 => f.seats.get(ctl as usize).is_some_and(|s| s.life >= 10),
        condition::NO_CREATURES => {
            // The battlefield's segment, not every slot (W4B-7); a
            // phased-out creature does not exist (CR 702.26b, F15).
            let v = d.view();
            let bf = zone::battlefield(f.n);
            !zone::segment(f.order, f.zones, f.index, bf)
                .iter()
                .any(|&si| {
                    let si = usize::from(si);
                    f.slots
                        .get(si)
                        .is_some_and(|s| s.status & zone::status::PHASED_OUT == 0)
                        && chars::get(&v, si).is_some_and(|ch| {
                            ch.controller() == ctl
                                && chars::types(&ch) & trig_index::TYPE_CREATURE != 0
                        })
                })
        }
        // The stack's segment, not every slot (W4B-7, CR 603.8).
        condition::STACK_EMPTY => {
            zone::segment(f.order, f.zones, f.index, zone::stack(f.n)).is_empty()
        }
        _ => false,
    }
}

/// [`group::MANA_NOW`] when `e` is a sacrifice row marked as a mana ability
/// and a mana ability's frame is on top, whether the sacrifice is its cost or
/// its effect (CR 605.1b); 0 otherwise. One flag test in a game with no such row.
fn mana_now<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, e: &TrigEntry) -> u8 {
    if e.subject_filter & filter::PROGRAM == 0 || !prog.has_mana_trigger() {
        return 0;
    }
    mana_row(g, prog, e)
}

/// [`mana_now`] in a program with such a row.
#[cold]
#[inline(never)]
fn mana_row<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, e: &TrigEntry) -> u8 {
    // Engine points (CR 605.1b, 603.3): every sacrifice runs it at once, or
    // none does.
    if gx_state::mutant::on("sacrifice-mana-counted-not-made")
        || !(crate::control::activate::paying_mana_ability(g)
            || gx_state::mutant::on("sacrifice-mana-at-once-always"))
    {
        return 0;
    }
    match prog.trigger_by_routine(e.ability) {
        Some(t)
            if t.on == gx_prog::spell::On::Sacrifice
                && t.this & gx_prog::spell::this::FOR_MANA != 0 =>
        {
            group::MANA_NOW
        }
        _ => 0,
    }
}

/// Whether entry `e` stays out of `ev`'s matching: a Room's own "fully
/// unlock" row ([`own_fully_unlock`]), or a wrong engine's deaf row.
fn passed_over<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
    e: &TrigEntry,
) -> bool {
    own_fully_unlock(prog, ev, e)
        || (gx_state::mutant::LIVE && mana_sacrifice_unheard(g, prog, ev, e))
}

/// Engine point (CR 605.3b, 700.4, 603.6c): wrong, a permanent sacrificed while
/// a mana ability is paid or resolves (not a pay frame's cost) dies unheard: no
/// dies or leaves row hears the move, only a "sacrifice" row does. Debug
/// builds only.
#[cold]
#[inline(never)]
fn mana_sacrifice_unheard<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
    e: &TrigEntry,
) -> bool {
    ev.kind == K::ZoneMove as u8
        && ev.cause == zone::Cause::Sacrifice as u8
        && gx_state::mutant::on("mana-sacrifice-death-unheard")
        && {
            use crate::control::activate::{flag, top_activate_flags};
            top_activate_flags(g) & (flag::NO_STACK | flag::COST_ONLY) == flag::NO_STACK
        }
        && prog
            .trigger_by_routine(e.ability)
            .is_none_or(|t| t.on != gx_prog::spell::On::Sacrifice)
}

/// The marks of a match of cast row `e`, 0 for any other: [`group::SPELL_SOURCE`] for an
/// ability a permanent gives to the spells it hears (CR 113.7, 702.85a), and
/// [`group::SPELL_X`] for one that reads the X of the spell cast (CR 107.3e).
fn cast_marks(prog: &dyn Program, ev: &Event, e: &TrigEntry) -> u8 {
    if ev.kind != K::CastCommitted as u8 || e.subject_filter & filter::PROGRAM == 0 {
        return 0;
    }
    cast_row_marks(prog, e)
}

/// [`cast_marks`] of cast row `e`.
#[inline(never)]
fn cast_row_marks(prog: &dyn Program, e: &TrigEntry) -> u8 {
    use gx_prog::spell::this;
    let of = |t: gx_prog::spell::Trigger<'_>| match t.on == gx_prog::spell::On::Cast {
        true => t.this,
        false => 0,
    };
    let row = (prog.trigger_by_routine(e.ability & !ABILITY_RECORD)).map_or(0, of);
    // Engine point (CR 113.7): a given ability keeps the permanent as its source.
    let given =
        row & this::SPELL_SOURCE != 0 && !gx_state::mutant::on("given-ability-source-is-the-giver");
    let is_before = row & this::INSTANT_SORCERY_BEFORE != 0
        && row & this::SPELL_SOURCE == 0
        && row & this::RELATION_MASK != this::SOURCE;
    let x = row & this::SPELL_X != 0 && !is_before;
    (u8::from(given) * group::SPELL_SOURCE) | (u8::from(x) * group::SPELL_X)
}

/// CR 709.5i: whether `e` is a Room's own "fully unlock" row met by the
/// `FULLY_UNLOCKED` act: `door::pend_opened` pends those per half, so this event
/// is for the rows of other permanents.
fn own_fully_unlock(prog: &dyn Program, ev: &Event, e: &TrigEntry) -> bool {
    ev.cause == gx_state::event::emit::act_kind::FULLY_UNLOCKED
        && ev.kind == K::Act as u8
        && prog.trigger_by_routine(e.ability).is_some_and(|t| {
            t.this & gx_prog::spell::this::RELATION_MASK == gx_prog::spell::this::SOURCE
        })
}

/// The matching of the entries that hear an event as it is once it has happened (phase 4), with
/// what the matches keep of it ([`group::mark_others`]).
pub(super) fn collect_new<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    batch: u16,
    out: &mut Matches,
) -> Result<(), TrigError> {
    collect(g, d, prog, rows, batch, false, out)?;
    group::mark_others(d, prog, rows, out)
}

/// Whether the phase that `back` selects passes entry `e` over for row `ri`, `ev`, of a batch of `len` rows. The one
/// before the batch is written notes for a later one what the damage is dealt to ([`dmgtrig::note_toughness`]).
#[inline]
fn skipped<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    (e, back): (&TrigEntry, bool),
    (len, ri, ev): (usize, usize, &Event),
    out: &mut Matches,
) -> bool {
    let mut entry_back = e.flags & flags::LOOK_BACK != 0;
    // CR 603.10a: a trigger on an object put into a hand or library looks back only when all
    // players could see the object before the move (a public zone), not out of a hidden zone.
    if entry_back && ev.kind == K::ZoneMove as u8 {
        let n = g.regions().n;
        let to = zone::kind(unpack_dest(ev.c()).0, n);
        if matches!(to, zone::ZoneKind::Library | zone::ZoneKind::Hand) {
            let from = out.before().get(ri).map_or(zone::NONE, |b| b.zone());
            if from != zone::NONE && !zone::kind(from, n).is_public() {
                entry_back = false;
            }
        }
    }
    if entry_back == back {
        return passed_over(g, prog, ev, e);
    }
    if back && ev.kind == K::DamageDealt as u8 {
        dmgtrig::note_toughness((g, d, prog), e, (len, ri, ev), out);
    }
    true
}

/// One phase's matching over `rows` (08 "Observe"); `back` selects phase 2.
pub(super) fn collect<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    batch: u16,
    back: bool,
    out: &mut Matches,
) -> Result<(), TrigError> {
    let idx = trig_index::read(d).map_err(TrigError::Derive)?;
    let again = prog.has_trigger_again();
    let has_piles = if back {
        let (_, (piles, piles_free)) = g.regions_piles();
        pile::any(piles, piles_free)
    } else {
        out.has_pile_extras()
    };
    for (ri, ev) in rows.iter().enumerate() {
        let before = out.before().get(ri).copied().unwrap_or(BeforeRow::NONE);
        if has_piles {
            if back {
                if let Some(p) = leaving_pile(g, ev, before.zone()) {
                    collect_pile_back(
                        g,
                        d,
                        prog,
                        (&idx, rows, ri, ev),
                        (before, p),
                        (batch, again),
                        out,
                    )?;
                    continue;
                }
            } else if let Some(extras) = out.pile_extras_of(ri) {
                collect_pile(
                    g,
                    d,
                    prog,
                    (&idx, rows, ri, ev),
                    (before, extras),
                    (batch, again),
                    out,
                )?;
                continue;
            }
        }
        let from = before.zone();
        let Some(c) = candidates(g, &idx, ev, from) else {
            continue;
        };
        let at = Seen::of((rows, ri, ev), subject_of(g, ev, back), before);
        collect_one(g, d, prog, (&idx, &c), &at, (batch, back, again), out)?;
    }
    Ok(())
}

/// Returns the live `Pile` of a merged or melded permanent leaving the battlefield in phase 2, or
/// `None` for any ordinary move.
#[cold]
#[inline(never)]
fn leaving_pile<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
    from: u8,
) -> Option<gx_state::store::d11_copy_faces::Pile> {
    if ev.kind != K::ZoneMove as u8 || ev.cause == Cause::Create as u8 {
        return None;
    }
    let (r, (piles, piles_free)) = g.regions_piles();
    if from != zone::battlefield(r.n) {
        return None;
    }
    let si = usize::from(ObjRef::from_u32(ev.a).slot);
    let pid = usize::from(r.slots.get(si)?.pile.checked_sub(1)?);
    if zone::bit(piles_free, pid) {
        return None;
    }
    piles.get(pid).copied().filter(|p| p.len > 1)
}

/// Phase-2 (`look_back`) candidate loop for a leaving merged or melded permanent (CR 603.10a,
/// 731.3, 713.8): permanent/creature leaves rows observe the single permanent once, while
/// card-destination rows (`is_card_dest`) observe each component with its own destination and
/// characteristics before the batch writes.
#[cold]
#[inline(never)]
fn collect_pile_back<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (idx, rows, ri, ev): (&TrigIndex<'_>, &[Event], usize, &Event),
    (before, p): (BeforeRow, gx_state::store::d11_copy_faces::Pile),
    (batch, again): (u16, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    let from = before.zone();
    let Some(c_perm) = candidates(g, idx, ev, from) else {
        return Ok(());
    };
    let n = g.regions().n;
    let subj = subject_of(g, ev, true);
    let (top_only, multiply_top) = wrong_components();
    let count = if top_only { 1 } else { usize::from(p.len) };
    for i in bits(&c_perm) {
        let e = idx.entry(i);
        let is_card = e.flags & flags::LOOK_BACK != 0
            && e.subject_filter & filter::PROGRAM != 0
            && prog
                .trigger_by_routine(e.ability & !ABILITY_RECORD)
                .is_some_and(|t| trig_index::is_card_dest(&t));
        if !is_card {
            let at = Seen::of((rows, ri, ev), subj, before);
            collect_card(g, d, prog, (idx, i), &at, (batch, true, again), out)?;
            continue;
        }
        let (word, mask) = (i / 64, 1u64 << (i % 64));
        for k in 0..count {
            let comp = pile::pile_comp(&p, if k == 0 || multiply_top { 0 } else { k });
            let comp_ev = ev.with_c(pile::dest_of(comp, ev, n)).with_b(0);
            let Some(c_k) = candidates(g, idx, &comp_ev, from) else {
                continue;
            };
            if c_k.get(word).is_none_or(|w| w & mask == 0) {
                continue;
            }
            let at = Seen {
                pile_comp: comp,
                ..Seen::of((rows, ri, &comp_ev), subj, before)
            };
            collect_card(g, d, prog, (idx, i), &at, (batch, true, again), out)?;
        }
    }
    Ok(())
}

/// The two wrong readings of the components of a merged or melded permanent that left: only the top one is seen,
/// and the top one is seen once for each.
#[inline(always)]
fn wrong_components() -> (bool, bool) {
    // Engine point (CR 731.3, 713.8): wrong, only the top component is observed.
    let top_only = gx_state::mutant::on("merged-card-reads-top-only");
    // Engine point (CR 731.3, 713.8): wrong, the top component is repeated once per component
    // instead of observing each component with its own characteristics and ObjRef.
    let multiply_top = gx_state::mutant::on("merged-card-multiplies-top");
    (top_only, multiply_top)
}

/// Phase-4 candidate loop for a merged or melded permanent that left the battlefield (CR 731.3,
/// 713.8, 603.2c): each component (slot 0 plus its `extras` slots) is observed in its own
/// destination zone with its own `ObjRef` and characteristics, so the filter runs unchanged on each.
#[cold]
#[inline(never)]
fn collect_pile<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (idx, rows, ri, ev): (&TrigIndex<'_>, &[Event], usize, &Event),
    (before, (extras, n_extra)): (BeforeRow, ([u16; pile::MAX_EXTRA], u8)),
    (batch, again): (u16, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    let slot0 = ObjRef::from_u32(ev.a).slot;
    let from = before.zone();
    let (top_only, multiply_top) = wrong_components();
    let count = if top_only {
        1
    } else {
        1 + usize::from(n_extra)
    };
    let mut comps: [(Event, u32, Bits); pile::MAX_COMPONENTS] =
        [(Event::ZERO, 0, [0; _]); pile::MAX_COMPONENTS];
    let mut all_c: Bits = [0; _];
    let mut n_comps = 0usize;
    for k in 0..count {
        let si = if k == 0 || multiply_top {
            slot0
        } else {
            let Some(&s) = extras.get(k - 1) else {
                continue;
            };
            s
        };
        let r = g.regions();
        let si_u = usize::from(si);
        let Some(sl) = r
            .slots
            .get(si_u)
            .filter(|sl| !zone::bit(r.free, si_u) && sl.zone != zone::NONE)
        else {
            continue;
        };
        let obj = ObjRef {
            slot: si,
            incarnation: sl.incarnation,
        }
        .to_u32();
        let comp_ev = ev
            .with_a(obj)
            .with_c(zone::pack_dest(sl.zone, zone::Pos::Top))
            .with_b(0);
        let Some(c) = candidates(g, idx, &comp_ev, from) else {
            continue;
        };
        for (to, of) in all_c.iter_mut().zip(c) {
            *to |= of;
        }
        if let Some(dst) = comps.get_mut(n_comps) {
            *dst = (comp_ev, obj, c);
            n_comps += 1;
        }
    }
    for i in bits(&all_c) {
        let (word, mask) = (i / 64, 1u64 << (i % 64));
        for (comp_ev, obj, c) in comps.iter().take(n_comps) {
            if c.get(word).is_none_or(|w| w & mask == 0) {
                continue;
            }
            let at = Seen::of((rows, ri, comp_ev), *obj, before);
            collect_card(g, d, prog, (idx, i), &at, (batch, false, again), out)?;
        }
    }
    Ok(())
}

/// Tests every candidate entry in `c` against the single observed event `at`.
#[inline(always)]
fn collect_one<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (idx, c): (&TrigIndex<'_>, &Bits),
    at: &Seen<'_>,
    (batch, back, again): (u16, bool, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    for i in bits(c) {
        collect_entry(g, d, prog, (idx, i), at, (batch, back, again), out)?;
    }
    Ok(())
}

/// [`collect_entry`] for one card of a merged or melded permanent that left, apart from the common loop.
#[cold]
#[inline(never)]
fn collect_card<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (idx, i): (&TrigIndex<'_>, usize),
    at: &Seen<'_>,
    how: (u16, bool, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    collect_entry(g, d, prog, (idx, i), at, how, out)
}

/// Tests one candidate entry `i` against the single observed event `at`.
#[inline(always)]
fn collect_entry<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (idx, i): (&TrigIndex<'_>, usize),
    at: &Seen<'_>,
    (batch, back, again): (u16, bool, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    let (rows, ri, ev, from) = (at.rows, at.ri, at.ev, at.from);
    let e = idx.entry(i);
    if skipped((g, d, prog), (&e, back), (rows.len(), ri, ev), out) {
        return Ok(());
    }
    // CR 704.8: a wrong engine lets a leaver see the batch after the
    // other leavers are gone, so it hears none of their departures.
    if back
        && at.subject != e.source
        && gx_state::mutant::on("leaver-sees-state-after-others")
        && rows.iter().any(|r| subject_of(g, r, back) == e.source)
    {
        return Ok(());
    }
    let found = match test_entry(g, d, prog, (idx, &e), at, batch, out) {
        EntryMatch::None => return Ok(()),
        // CR 101.2, 603.2: a permanent may say that this event causes no trigger.
        _ if again && super::again::silenced(g, d, prog, &e, at) => return Ok(()),
        found => found,
    };
    match found {
        // CR 603.2c, 120.3a: a seat's simultaneous damage losses are one event.
        EntryMatch::Leader(_) if dmgtrig::fold_loss(idx, out, rows, (&e, ri)) => {}
        EntryMatch::Leader(ctl) => {
            push_leader(g, d, prog, (i, &e, at), (ctl, back, again), out)?;
        }
        EntryMatch::GroupMember(..) if group::counted_past(prog, idx, out, i) => {}
        EntryMatch::GroupMember(ctl, key) => {
            group::append_continuation(idx, out, (i, ri), from, (ctl, key), at.subject)?;
        }
        EntryMatch::Fold => fold_counters(idx, out, rows, (&e, ri)),
        EntryMatch::None => {}
    }
    Ok(())
}

/// Pushes a leader match of entry `i` (`e`) for observed event `at`, folding damage groups and
/// applying occurrence/again multipliers.
#[inline(always)]
fn push_leader<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (i, e, at): (usize, &TrigEntry, &Seen<'_>),
    (ctl, back, again): (u8, bool, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    let (rows, ri, ev, from) = (at.rows, at.ri, at.ev, at.from);
    // CR 603.2, 603.2c, 510.2: a per-recipient or per-source
    // damage row folds later occurrences of the same group into
    // its leader (CR 120.3), and a damage row's "that creature"
    // is the object its entry tests (CR 603.2, 120.3).
    if ev.kind == K::DamageDealt as u8 && dmgtrig::join(prog, (e, i as u16), rows, ev, out) {
        // CR 608.2c: the source is also a member of the leader's group.
        if e.flags & flags::GROUP != 0 {
            dmgtrig::member(prog, (e, i as u16), (rows, ev), (ri as u16, from, ctl), out)?;
        }
        return Ok(());
    }
    let subject = leader_subject(g, prog, e, at);
    let n = carry::number((g, d, prog), e, at, (ctl, back));
    let mut amount = dmgtrig::all_sources(rows, ev, n);
    if ev.kind == K::DamageDealt as u8
        && let Some(n) = dmgtrig::of_batch(g, d, prog, (e, ctl), at)
    {
        if n == 0 {
            return Ok(());
        }
        amount = n;
    }
    let (times, amount) = last_removed::occurrences(prog, e, ev, amount);
    let amount = super::attack::leader_amount(prog, e, ev, amount);
    let m = Match {
        entry: i as u16,
        row: ri as u16,
        from,
        ctl: ctl | mana_now(g, prog, e) | cast_marks(prog, ev, e),
        subject,
        amount,
    };
    push_times(g, d, prog, (e, at), (m, times, again), out)?;
    // Engine point (CR 702.29d): a cycled card's discard matches twice.
    if gx_state::mutant::on("cycled-discard-triggers-twice")
        && ev.flags() & gx_state::event::emit::CYCLED != 0
    {
        out.push(m)?;
    }
    Ok(())
}

/// Pushes match `m` of entry `e` for each of its `times` occurrences (CR
/// 603.2c), and with `again` once more for each additional trigger (CR 603.2d). A cast row whose group
/// is the spell's targets pushes those ([`group::push_targets`]).
#[inline(always)]
fn push_times<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (e, at): (&TrigEntry, &Seen<'_>),
    (m, times, again): (Match, u32, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    if e.flags & flags::GROUP != 0
        && at.ev.kind == K::CastCommitted as u8
        && group::is_of_targets(prog, e)
    {
        return group::push_targets(g, d, prog, (e, at), (m, again), out);
    }
    for _ in 0..times {
        out.push(m)?;
        if again {
            super::again::repeat(g, d, prog, (e, at), m, out)?;
        }
    }
    Ok(())
}

/// CR 603.2c, 608.2h: a placement of the same kind of counter on an object a
/// counters row already matched in this batch adds its count to that match,
/// so the ability reads the sum (`ctx.event_n`), as a damage group does
/// (`dmgtrig::join`). "One or more counters" taken off it are summed over their
/// kinds. The count saturates to the pending row's two bytes.
#[cold]
#[inline(never)]
fn fold_counters(
    idx: &TrigIndex<'_>,
    m: &mut Matches,
    rows: &[Event],
    (e, ri): (&TrigEntry, usize),
) {
    let Some(ev) = rows.get(ri) else { return };
    // Engine point (CR 608.2h): the amount stays the first placement's.
    if gx_state::mutant::on("counter-placements-sum-first-only") {
        return;
    }
    let subject = ev.a;
    // Every copy of the match takes the sum: an ability made to trigger an
    // additional time has one match for each (CR 603.2d).
    for x in m.as_mut_slice() {
        let first = rows.get(usize::from(x.row));
        let same = x.subject == subject
            && same_ability(&idx.entry(x.entry as usize), e)
            && (ev.kind == K::RemoveCounters as u8
                // A row of every kind (`On::ANY_COUNTER`) counts them all.
                || e.qualifier == 0
                || first.is_some_and(|r| r.c() & 0xff == ev.c() & 0xff));
        if !same {
            continue;
        }
        let base = match x.amount {
            0 => first.map_or(0, |r| r.c() >> 8),
            n => u32::from(n),
        };
        x.amount = u16::try_from(base.saturating_add(ev.c() >> 8)).unwrap_or(u16::MAX);
    }
}

/// The object a leader match names (CR 603.2, 120.3, 303.4, 509.3c): what its
/// entry's row reads as "that creature". A move names what moved.
fn leader_subject<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> u32 {
    if at.ev.kind == K::ZoneMove as u8 {
        return at.subject;
    }
    unmoved_subject(g, prog, e, at)
}

/// [`leader_subject`] of an event that moves nothing.
#[inline(never)]
fn unmoved_subject<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> u32 {
    let ev = at.ev;
    if ev.kind == K::DamageDealt as u8 {
        if e.flags & flags::GROUP != 0 {
            dmgtrig::subject(prog, e, ev)
        } else {
            at.subject
        }
    } else if e.flags & flags::GROUP != 0
        && ev.cause == gx_state::event::emit::act_kind::BLOCKERS_DECLARED
        && gx_state::mutant::on("blocked-group-unnamed")
    {
        // Engine point (CR 509.3c, 603.2): the declaration of blockers
        // names no attacker for its group.
        0
    } else if ev.kind == K::DeclareBlocker as u8
        && e.flags & flags::GROUP != 0
        && attacker_subject(prog, e)
    {
        // CR 509.3a, 603.2: "that creature" of a block row is the attacker.
        ev.b
    } else if ev.kind == K::StepBegin as u8 && e.flags & flags::GROUP != 0 {
        // CR 303.4, 603.2: a step row about the controller of the
        // enchanted object reads that object as "that creature".
        subject::step_host(g, e)
    } else if ev.kind == K::CastCommitted as u8 && gx_state::mutant::on("cast-subject-reads-source")
    {
        // Engine point (CR 603.2, 601.2i): the cast's group names the
        // trigger's own source, not the spell that was cast.
        e.source
    } else {
        at.subject
    }
}

/// Whether `e`'s block row names the attacker as its subject ([`seat::ATTACKER_SUBJECT`]).
#[cold]
#[inline(never)]
fn attacker_subject(prog: &dyn Program, e: &TrigEntry) -> bool {
    // Engine point (CR 509.3a, 603.2): the group names the blocker, as a plain block row's does.
    !gx_state::mutant::on("block-group-names-the-blocker")
        && prog
            .trigger_by_routine(e.ability & !gx_view::trig_index::ABILITY_RECORD)
            .is_some_and(|t| t.seat & gx_prog::spell::seat::ATTACKER_SUBJECT != 0)
}

/// Whether step `s` is a main phase, for a trigger that waits for the next one (CR 505.1).
fn main_phase(s: u32) -> bool {
    use crate::control::step::id;
    // Engine point (CR 505.1a): only the precombat one is a main phase.
    s == u32::from(id::MAIN1)
        || s == u32::from(id::MAIN2) && !gx_state::mutant::on("next-main-is-precombat")
}

/// Whether step `s`, which begins, is the main phase the qualifier `q` names: either one, or the second of
/// the turn (CR 505.1, 505.1b).
#[cold]
#[inline(never)]
fn main_named<G: EmitStore + ?Sized>(g: &mut G, q: u8, s: u32) -> bool {
    match q {
        gx_prog::delayed::EITHER_MAIN => main_phase(s),
        gx_prog::delayed::SECOND_MAIN if main_phase(s) => match crate::control::turn::mains(g) {
            0 => false,
            1 => true,
            _ => gx_state::mutant::on("later-main-is-second"),
        },
        _ => false,
    }
}

/// The tests [`test_entry`] makes of an event by its kind, for any kind but a move: the answer
/// when one of them settles it.
fn own_kind<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, e): (&TrigIndex<'_>, &TrigEntry),
    at: &Seen<'_>,
    m: &Matches,
) -> Option<EntryMatch> {
    let ev = at.ev;
    if kind_of(ev.kind) == Some(K::StepBegin)
        && e.qualifier != 0
        && ev.c() + 1 != u32::from(e.qualifier)
        && !(e.qualifier >= gx_prog::delayed::EITHER_MAIN && main_named(g, e.qualifier, ev.c()))
    {
        return Some(EntryMatch::None);
    }
    if !crate::replace::chance::trig_ok(ev, e.qualifier) {
        return Some(EntryMatch::None);
    }
    // CR 121.4: a draw from an empty library draws no card, so
    // nothing triggers; the row itself stays for 704.5b and draw replacements.
    if kind_of(ev.kind) == Some(K::Draw) && m.before().get(at.ri).is_some_and(|b| b.no_card()) {
        return Some(EntryMatch::None);
    }
    // CR 122.1a, 702.63a: a counters row's qualifier is the counter kind it hears.
    if !last_removed::heard(g, ev, e.qualifier, || last_removed::every(prog, e)) {
        return Some(EntryMatch::None);
    }
    // CR 603.2c, 608.2f: the counters one instruction puts on one object are
    // one event, so a counters row already matched for this object in the
    // batch hears no second placement; another object's placement, or another
    // kind's (its own row), is an event of its own. So are the counters one event takes
    // off one object, as two attackers do to a planeswalker (CR 510.2), unless the row
    // hears each counter.
    if (kind_of(ev.kind) == Some(K::AddCounters) || last_removed::one_or_more(prog, e, ev))
        && m.as_slice()
            .iter()
            .any(|x| x.subject == at.subject && same_ability(&idx.entry(x.entry as usize), e))
        // Engine point (CR 603.2c): each placement of one object triggers.
        && !gx_state::mutant::on("counter-placements-trigger-each")
        // CR 603.2c: a row that hears each counter hears those of every placement.
        && !last_removed::each(prog, e)
    {
        return Some(EntryMatch::Fold);
    }
    None
}

/// The tests after the bucket: qualifier, subject filter, "one or more",
/// a once-only delayed trigger, and the intervening "if" (CR 603.4).
// inline(always): called apart it costs `trigger_wipe` 3.7% of its instructions (4 seats, batch 35).
#[inline(always)]
pub(super) fn test_entry<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (idx, e): (&TrigIndex<'_>, &TrigEntry),
    at: &Seen<'_>,
    batch: u16,
    m: &Matches,
) -> EntryMatch {
    let ev = at.ev;
    // A move, of which a batch holds the most, has no test of its own kind.
    if ev.kind != K::ZoneMove as u8
        && let Some(out) = own_kind(g, prog, (idx, e), at, m)
    {
        return out;
    }
    // CR 603.2h: a once-each-turn row that fired this turn is spent (once a batch below).
    // CR 603.2h: the events of one printed ability share the limit, so a row of
    // its group that fired this turn, or that is matched in this batch, spends it.
    if e.flags & flags::ONCE_EACH_TURN != 0 {
        let turn = turn_no(g);
        let group = group::limit_group(prog, e.ability);
        let goes_on = |g: &mut G| {
            ev.cause == Cause::Mill as u8
                && batch_in_pending(g, e, batch)
                && group::counts_all(prog, e.ability)
        };
        if turn != 0 && group::spent(g, e, &group, turn) && !goes_on(g) {
            return EntryMatch::None;
        }
        if group::limit_mate_taken(g, idx, e, group, (batch, m)) {
            return EntryMatch::None;
        }
    }
    // CR 603.2h: a printed row that triggers only once is spent for as long as its source is that object.
    if group::is_once_ever(e) && group::fired(g, e) {
        return EntryMatch::None;
    }
    if e.flags & flags::DELAYED != 0 && !named_ok(g, e, at) {
        return EntryMatch::None;
    }
    // CR 603.10d: a control-loss trigger looks back to the source's controller
    // before the change (the pre-fold store, since `chars` already holds layer 2's
    // new controller). Wrong engine reads the new controller via `controller_of`.
    let ctl = if ev.kind == K::ControlChange as u8
        && e.flags & (flags::LOOK_BACK | flags::DELAYED) == flags::LOOK_BACK
        && !program::control_change::reads_new_controller()
    {
        slot_of(g, e.source)
            .and_then(|si| g.regions().slots.get(si))
            .map_or(0, |s| s.controller())
    } else {
        controller_of(g, d, e)
    };
    if !subject_ok(g, d, prog, e, at, ctl) {
        return EntryMatch::None;
    }
    let is_batch = e.flags & flags::BATCH != 0 && !gx_state::mutant::on("batch-trigger-per-event");
    let is_once = e.flags & flags::ONCE != 0;
    if is_batch || is_once || e.flags & flags::ONCE_EACH_TURN != 0 {
        // CR 508.3b, 603.2c: a "one or more attack a player" row triggers once
        // for each player, so an attacker of a player no leader covers leads.
        // So does the first card discarded or milled by a player no leader is of.
        let another = |g: &mut G| {
            (ev.cause == Cause::Discard as u8 || ev.cause == Cause::Mill as u8)
                && ev.kind == K::ZoneMove as u8
                && group::opens_new_discarder(g, prog, (idx, e), (at.subject, batch, m))
        };
        let matched = batch_in_matches(idx, e, m);
        // A batch can be the rest of the event it has the id of (`exec::sets`).
        if !matched && batch_in_pending(g, e, batch) && !another(g) {
            return group::later_card(prog, e, ctl);
        }
        if matched
            && !(ev.kind == K::DeclareAttacker as u8
                && super::attack::opens_new_player(g, d, prog, (idx, e), (ev, m)))
            && !another(g)
        {
            return if e.flags & flags::GROUP != 0 && !is_once {
                // CR 603.2c: a per-player attack row's member names its defender.
                EntryMatch::GroupMember(ctl, super::attack::member_key(prog, e, ev))
            } else {
                EntryMatch::None
            };
        }
    }
    // CR 603.2c, 603.4: an "if" about the objects that entered together is asked once, of them all.
    if is_batch && !group::if_holds((g, d, prog), e, at, ctl, m) {
        return EntryMatch::None;
    }
    if condition_holds(g, d, e.condition, ctl) {
        EntryMatch::Leader(ctl)
    } else {
        EntryMatch::None
    }
}
