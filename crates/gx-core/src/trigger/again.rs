//! `gx-core::trigger::again`: an ability that triggers an additional time
//! (CR 603.2d), or not at all (CR 101.2, 603.2).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").
//! The observe step repeats each match it keeps [`extra`] more times, reading
//! the permanent as the observing phase does: before the batch for a look-back
//! match (CR 603.10a), after it otherwise. Rows add, never multiply. One flag
//! read per observed batch while no face carries the ability.

use super::observe::Seen;
use super::{Match, Matches, TrigError, slot_of};
use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::emit::{ce_scope, dur};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Op, layer};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, Source};
use gx_view::trig_index::{ABILITY_RECORD, flags};

/// The most extra-trigger abilities one face lists.
const MAX_ROWS: u8 = 8;

/// Pushes match `m` of entry `e` once more for each additional trigger
/// ([`extra`]).
#[cold]
#[inline(never)]
pub(super) fn repeat<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (e, at): (&TrigEntry, &Seen<'_>),
    m: Match,
    out: &mut Matches,
) -> Result<(), TrigError> {
    for _ in 0..extra(g, d, prog, e, at) {
        out.push(m)?;
    }
    Ok(())
}

/// How many times (CR 603.2d) the ability of `source` that the engine itself
/// pends for event `ev` triggers: a keyword's trigger (`trigger::keyword`) or a
/// Room's door trigger, which no index entry stands for. Once, and once more
/// for each effect that says so ([`extra`]). Expects fresh `chars`.
pub(crate) fn times<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    source: u32,
    ev: &Event,
) -> usize {
    // Engine point (CR 603.2d, 702.83a): a keyword's trigger is not counted.
    if !prog.has_trigger_again() || gx_state::mutant::on("extra-triggers-skip-keywords") {
        return 1;
    }
    let e = TrigEntry {
        source,
        ..TrigEntry::ZERO
    };
    let at = Seen {
        ev,
        rows: &[],
        subject: ev.a,
        from: 0,
        ri: 0,
        card: 0,
        pile_comp: 0,
    };
    1 + extra(g, d, prog, &e, &at)
}

/// How many additional times entry `e` triggers for the event at `at`
/// (CR 603.2d). Delayed, reflexive, once-only and once-each-turn entries get
/// none: 603.2d names triggers of an ability, and 603.2h limits the ability
/// itself. A state trigger is a triggered ability of the object and gets its
/// extra triggers with no event to read.
pub(super) fn extra<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> usize {
    if e.flags & (flags::DELAYED | flags::ONCE | flags::ONCE_EACH_TURN) != 0
        || e.ability & ABILITY_RECORD != 0
        || gx_state::mutant::on("extra-triggers-once-only")
        // Engine point (CR 603.2d): a state trigger never triggers an additional time.
        || (e.flags & flags::STATE != 0 && gx_state::mutant::on("state-triggers-never-again"))
    {
        return 0;
    }
    let made = if prog.has_made_trigger_rule() {
        made(g, prog, e.source)
    } else {
        0
    };
    let count = rows(g, d, prog, (e, at), false) + made;
    // Engine point (CR 603.2d): the extra triggers multiply instead of adding.
    if count > 1 && gx_state::mutant::on("extra-triggers-multiply") {
        return count * count;
    }
    count
}

/// How many continuous effects active on the permanent `source` make one of its triggered abilities
/// trigger an additional time (CR 603.2d, 611.2b): a live rules-layer part `Op::Rule(0)` marked
/// `p == gx_core::control::combat::require::TRIGGERS_AGAIN` in its record whose scope holds `source`.
/// The record itself ends with its maker (CR 611.2b, 400.7; `gx_view::ce::durations`): it is gone
/// once the maker untaps, leaves, or another object takes its slot. Only called when the program's
/// `has_made_trigger_rule` fact is true.
/// Engine point (CR 603.2d): wrong, a made extra-trigger rule is not counted.
fn made<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, source: u32) -> usize {
    if gx_state::mutant::on("made-extra-triggers-uncounted") {
        return 0;
    }
    let r = g.regions();
    let src_slot = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(source));
    let mut count = 0usize;
    for (k, rec) in r.ce.iter().enumerate() {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        if free || dur::asleep(rec.dur_kind) {
            continue;
        }
        let in_scope = match ce_scope::set(rec.scope) {
            Some(s) => {
                let Some(si) = src_slot else { continue };
                let words = r.locked.len() / ce_scope::SETS as usize;
                let si = usize::from(si);
                si / 32 < words
                    && r.locked
                        .get(s * words + si / 32)
                        .is_some_and(|w| w & (1 << (si % 32)) != 0)
            }
            None => rec.scope == source,
        };
        if !in_scope {
            continue;
        }
        let Some(part) = prog.part(rec.routine, rec.part) else {
            continue;
        };
        if part.layer != layer::RULES
            || part.op != Op::Rule
            || part.arg != 0
            || part.p != crate::control::combat::require::TRIGGERS_AGAIN
            || part.t != 0
            || part.from_regs
        {
            continue;
        }
        count += 1;
    }
    count
}

/// The `nth` face whose abilities the permanent in slot `si` has now ([`chars::ability_faces`]), with its
/// controller and the object: `None` past the last, and for one that is phased out, face down or
/// without its abilities.
fn face_at<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    v: &gx_view::derive::View<'_>,
    si: usize,
    nth: usize,
) -> Option<(u16, u8, (u8, u32))> {
    let r = g.regions();
    let patches = &*r.patches;
    let slot = r.slots.get(si)?;
    let ch = chars::get(v, si)?;
    if slot.status & (status::PHASED_OUT | status::FACE_DOWN) != 0
        || ch.flags & ch_flag::LOST_ALL != 0
    {
        return None;
    }
    let copies = chars::copies(v.ce_orders);
    let (card, face) = chars::ability_faces(prog, (copies, patches), slot, v.chars, si).nth(nth)?;
    let obj = gx_state::store::ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    };
    Some((card, face, (ch.controller(), obj.to_u32())))
}

/// How many rows of the face `at`, one of the permanent `who` in slot `si`, apply as [`rows`] counts them.
fn said<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (ev, src): ((&TrigEntry, &Seen<'_>), Option<(ChEntry, usize)>),
    ((card, face), si, who): ((u16, u8), usize, (u8, u32)),
    never: bool,
) -> usize {
    let mut count = 0;
    for k in 0..MAX_ROWS {
        let Some(a) = prog.trigger_again(card, face, k) else {
            break;
        };
        if a.never == never
            && when_ok(g, d, prog, &a, (si, who))
            && row_ok(g, d, prog, ev, src, (&a, who))
        {
            count += 1;
        }
    }
    count
}

/// Whether entry `e` does not trigger for the event at `at` because a permanent says that an
/// object that enters or dies causes no ability to trigger (CR 101.2, 603.2). It is no limit on the ability:
/// a delayed trigger goes on waiting. Expects a program with [`gx_prog::again`] rows.
#[cold]
#[inline(never)]
pub(super) fn silenced<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> bool {
    // Engine points: wrong, no permanent stops a trigger, or none stops a delayed one (CR 603.7a).
    !(gx_state::mutant::on("stopped-triggers-trigger")
        || e.flags & flags::DELAYED != 0 && gx_state::mutant::on("stopped-triggers-not-delayed"))
        && matches!(at.ev.event_kind(), Some(K::ZoneMove | K::DeclareAttacker))
        && rows(g, d, prog, (e, at), true) != 0
}

/// How many rows of the permanents on the battlefield apply to entry `e` for the event at `at`:
/// those that keep it from triggering if `never`, those that make it trigger once more otherwise.
fn rows<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (e, at): (&TrigEntry, &Seen<'_>),
    never: bool,
) -> usize {
    let v = d.view();
    let src = slot_of(g, e.source).and_then(|si| Some((chars::get(&v, si)?, si)));
    if src.is_none() && !never {
        return 0;
    }
    let segment = |g: &mut G, j: usize| {
        let f = g.facts();
        zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n))
            .get(j)
            .copied()
    };
    let mut count = 0usize;
    for j in 0.. {
        let Some(si) = segment(g, j) else {
            break;
        };
        let si = usize::from(si);
        // CR 702.140e: a merged permanent says what each component says.
        for nth in 0.. {
            let Some((card, face, who)) = face_at(g, prog, &v, si, nth) else {
                break;
            };
            count += said(g, d, prog, ((e, at), src), ((card, face), si, who), never);
        }
    }
    count
}

/// Whether the gate of extra-trigger row `a` ("as long as this is equipped", "as long as you
/// have an enduring story", a word before it, CR 603.2d, 611.3a, 607.2m) holds for the permanent `who` in slot `si`, read when the
/// trigger is put on the stack. A row with no gate always holds.
fn when_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    a: &gx_prog::again::Again,
    (si, (you, obj)): (usize, (u8, u32)),
) -> bool {
    if a.seat
        .is_some_and(|id| !super::cond::designated_row(g, you, id))
    {
        return false;
    }
    if a.when.is_none() && a.word.is_none() {
        return true;
    }
    // Engine point (CR 603.2d): the gate is not read.
    if gx_state::mutant::on("extra-trigger-ignores-condition") {
        return true;
    }
    // CR 607.2m: an ability a word precedes is there only while that word is the chosen one.
    if (a.word).is_some_and(|w| !super::cond::chosen_word(g, obj, i16::from(w))) {
        return false;
    }
    let Some(f) = a.when.as_ref() else {
        return true;
    };
    let attached = if f.reads_attached() {
        super::attached_of(g.regions().slots, obj)
    } else {
        0
    };
    let v = d.view();
    let Some(ch) = chars::get(&v, si) else {
        return false;
    };
    let r = g.regions();
    let mut c = chars::candidate(prog, &ch, obj, f, r.slots.get(si));
    // CR 700.9, 122.1: "equipped" and "modified" read attachments and counters.
    if f.reads_counters() {
        chars::fill_counters(&mut c, f, r.counter_spill, r.slots.get(si));
        chars::fill_worn(&mut c, f, (&v, prog), (r.slots, r.counter_spill), (si, you));
    }
    let cx = FilterCx {
        controller: you,
        source: obj,
        attached,
        ..FilterCx::default()
    };
    pf::test(f, &c, &cx)
}

/// Controller of the permanent `attached` if it is live, phased in, face up, and still has its
/// abilities (CR 603.2d, 613.1f).
fn attached_controller<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    attached: u32,
) -> Option<u8> {
    let v = d.view();
    let att_si = slot_of(g, attached)?;
    let att_slot = g.regions().slots.get(att_si)?;
    let att_ch = chars::get(&v, att_si)?;
    if att_slot.status & (status::PHASED_OUT | status::FACE_DOWN) != 0
        || att_ch.flags & ch_flag::LOST_ALL != 0
    {
        return None;
    }
    Some(att_ch.controller())
}

/// Whether extra-trigger row `a` of the permanent `who` (its controller, its
/// object) applies to entry `e`, whose source's characteristics and slot are
/// `src` (`None`: it is gone), for the event at `at`.
fn row_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (e, at): (&TrigEntry, &Seen<'_>),
    src: Option<(gx_state::store::d06_layers::ChEntry, usize)>,
    (a, (you, obj)): (&gx_prog::again::Again, (u8, u32)),
) -> bool {
    // CR 603.2, 603.7d: "abilities" are those of any source, one that is gone too.
    if a.never && a.sources == pf::Filter::ANY
        // Engine point (CR 603.2): wrong, the abilities one side's permanents have are not told apart.
        || a.never && gx_state::mutant::on("stopped-triggers-of-everybody")
    {
        return a
            .cause
            .is_some_and(|c| cause_ok(g, d, prog, &c, e, at, you));
    }
    let Some((src, src_si)) = src else {
        return false;
    };
    let src = &src;
    let r = g.regions();
    let slot_src = r.slots.get(src_si);
    // CR 110.1, 109.2: the abilities of permanents, so of no card in another zone, save an emblem
    // in the command zone when the row names one (CR 114.2, 603.2d). What leaves the battlefield
    // is still there while a trigger looks back (CR 603.10a). CR 603.2d: a delayed trigger is no
    // ability that the permanent has.
    let there = slot_src.is_some_and(|s| {
        s.zone == zone::battlefield(r.n)
            || a.sources.reads_zone()
                && s.zone == zone::command(r.n)
                && gx_view::emblem::functions(s, prog, r.n)
                && !gx_state::mutant::on("extra-trigger-skips-emblems")
    });
    if !(there || gx_state::mutant::on("trigger-rows-reach-every-zone"))
        || a.never && e.flags & flags::DELAYED != 0
    {
        return false;
    }
    let c = chars::candidate(prog, src, e.source, &a.sources, slot_src);
    // "Another creature", "a creature of the chosen type": the filter reads
    // the extra-trigger permanent as its source (CR 113.7). A row granted to
    // the attached permanent (CR 603.2d, 613.1f) reads that permanent's
    // controller as "you" and stops when it loses abilities or phases out.
    let attached = if a.granted || a.sources.reads_attached() {
        super::attached_of(g.regions().slots, obj)
    } else {
        0
    };
    let you = if a.granted {
        let Some(ctl) = attached_controller(g, d, attached) else {
            return false;
        };
        ctl
    } else {
        you
    };
    let mut cx = FilterCx {
        controller: you,
        // Engine point (CR 603.2d): "another" cannot tell the permanent.
        source: if gx_state::mutant::on("extra-trigger-source-unread") {
            0
        } else {
            obj
        },
        attached,
        ..FilterCx::default()
    };
    if a.sources.reads_chosen() {
        crate::chosen::fill_cx(g, &mut cx);
    }
    // "Triggers an additional time" with no cause hears every event the
    // trigger did; with a cause, only that one. Engine point (CR 603.2d): the
    // cause is not read.
    pf::test(&a.sources, &c, &cx)
        && a.cause.is_none_or(|c| {
            gx_state::mutant::on("extra-trigger-ignores-cause")
                || cause_ok(g, d, prog, &c, e, at, you)
        })
}

/// Whether the event at `at` is the cause an extra-trigger row names (CR 603.2d):
/// an event of the kind `c.on` names (a zone change of its class), then the
/// row's seat, relation and filter tests as for a trigger row, read for `you`,
/// the extra-trigger permanent's controller, and for the ability entry `e`
/// triggers.
fn cause_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    c: &gx_prog::again::Cause,
    e: &TrigEntry,
    at: &Seen<'_>,
    you: u8,
) -> bool {
    use gx_prog::spell::On;
    let ev = at.ev;
    let mut on = c.on;
    let entered = ev.event_kind() == Some(K::DeclareAttacker)
        && ev.flags() & super::program::ENTERED_ATTACKER != 0;
    if let Some(k) = cause_kind(c.on) {
        if ev.event_kind() != Some(k) {
            return false;
        }
        // A step row names its step: the event's operand is the step id.
        if let gx_prog::spell::On::Step(s) = c.on
            && ev.c() != u32::from(s)
            && !gx_state::mutant::on("extra-trigger-any-step")
        {
            return false;
        }
    } else if entered {
        // CR 508.4: it entered attacking, so its entry caused the trigger.
        if on != On::Enter {
            return false;
        }
        on = On::EntersAttacking;
    } else {
        if ev.event_kind() != Some(K::ZoneMove) {
            return false;
        }
        if !hears_move(prog, e) {
            return false;
        }
        let class = super::observe::move_class(g, ev, at.from);
        if gx_view::trig_index::zone_classes(c.on) & (1 << class as u16) == 0 {
            return false;
        }
    }
    let t = gx_prog::spell::Trigger {
        on,
        // Engine point (CR 603.2d): a cast cause hears every player's spells.
        seat: if c.on == gx_prog::spell::On::Cast
            && gx_state::mutant::on("extra-trigger-cast-any-seat")
        {
            gx_prog::spell::seat::ANY
        } else {
            c.seat
        },
        this: c.this,
        filter: c.filter,
        effect: gx_prog::spell::Spell::default(),
    };
    super::program::event_ok(g, d, prog, &t, e, at, you)
}

/// Whether entry `e` triggers on an object's entering, dying or leaving, not on what else the same
/// move is: a land played (CR 305.1), a token created (CR 111.2), a permanent sacrificed (CR 701.21a)
/// or a card that leaves a graveyard is another event than the one a cause row names. So is that a card
/// is itself put into a graveyard from anywhere: its ability triggers from there (CR 603.6c, 603.10a).
fn hears_move(prog: &dyn Program, e: &TrigEntry) -> bool {
    use gx_prog::spell::{On, this};
    prog.trigger_by_routine(e.ability & !ABILITY_RECORD)
        .is_none_or(|t| {
            matches!(t.on, On::Enter | On::EntersAttacking | On::Die | On::Leave)
            // Engine point (CR 603.6c): wrong, a card's own way to a graveyard is its dying.
            || t.on == On::ToGraveyard
                && (t.this & this::RELATION_MASK != this::SOURCE
                    || gx_state::mutant::on("own-graveyard-trigger-is-dying"))
            // Engine point (CR 603.2): wrong, every ability that hears the move is meant.
            || gx_state::mutant::on("move-cause-of-every-kind")
        })
}

/// The event kind of the non-zone events an extra-trigger cause may name
/// (CR 603.2d): an attack declaration, a draw, a life gain or loss, damage, a
/// permanent turned face up, a spell cast or copied, a step beginning;
/// `None` for any other row, whose cause is a zone change
/// (`gx_view::trig_index::zone_classes`) or refused at compile time.
fn cause_kind(on: gx_prog::spell::On) -> Option<K> {
    use gx_prog::spell::On;
    match on {
        On::Attacks => Some(K::DeclareAttacker),
        On::Draw => Some(K::Draw),
        On::GainLife => Some(K::GainLife),
        On::LoseLife => Some(K::LoseLife),
        On::Damage => Some(K::DamageDealt),
        // Engine point (CR 701.28b): a transform turns a permanent face up.
        On::TurnedFaceUp if gx_state::mutant::on("extra-trigger-face-up-hears-set-face") => {
            Some(K::SetFace)
        }
        On::TurnedFaceUp => Some(K::TurnFaceUp),
        On::Cast => Some(K::CastCommitted),
        // Engine point (CR 707.10): a copied spell causes no extra trigger.
        On::CopiesSpell if gx_state::mutant::on("extra-trigger-hears-no-copy") => None,
        On::CopiesSpell => Some(K::CopyStack),
        On::Step(_) => Some(K::StepBegin),
        _ => None,
    }
}
