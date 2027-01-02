//! Event-group collection and `TriggerPend` staging for "one or more" batch
//! triggers (CR 603.2c, 603.10a, 608.2h).

use super::observe::Seen;
use super::subject::subject_of;
use super::{
    Before, Match, Matches, TrigError, attacked_before, facts_before, gone_image, is_free, kept,
    left_source, lki_image, program, put_image, slot_of,
};
use crate::act::lki::{BeforeRow, LeftRows};
use gx_prog::spell::{Cond, cond};
use gx_state::event::emit::{
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, act_kind, bytes_to_words, pend as pbit, pending_to_bytes,
    trig_put,
};
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::{Pending, TrigEntry};
use gx_view::derive::{Buffer, Program, Source};
use gx_view::trig_index::{self, ABILITY_RECORD, NIL, TrigIndex, flags};

/// Bit 7 of `Match.ctl`: this match is a continuation member of an earlier
/// `BATCH` match for the same entry in the same phase (`0` bytes added to
/// `Matches`).
pub(super) const BATCH_CONT: u8 = 0x80;

/// Bit 6 of `Match.ctl`: a sacrifice row marked as a mana ability matched while
/// a mana ability's frame was on top (CR 605.1b), so its pending row is made
/// `ONE_SHOT` and the activation runs it at once (CR 605.4a).
pub(super) const MANA_NOW: u8 = 0x40;

/// Bit 5 of `Match.ctl`: a cast row of an ability a permanent gives to the
/// spells it hears (CR 113.7, 702.85a), so the pending row's source is the
/// spell cast, not the permanent that lists the row.
pub(super) const SPELL_SOURCE: u8 = 0x20;

/// Bit 4 of `Match.ctl`: a cast row whose amount is the X of the spell cast
/// (`gx_prog::spell::this::SPELL_X`, CR 107.3e), not the turn's count of casts.
pub(super) const SPELL_X: u8 = 0x10;

/// Bit 3 of `Match.ctl`: the ability names the other object of its event, which its pending row
/// keeps ([`event_other`]).
pub(super) const KEEPS_OTHER: u8 = 0x08;

/// The bits of `Match.ctl` that are not the controller's seat.
pub(super) const MARKS: u8 = BATCH_CONT | MANA_NOW | SPELL_SOURCE | SPELL_X | KEEPS_OTHER;

/// The other object of event `ev`, beside the one its trigger is about (CR 603.2), 0 for an event
/// that has none: the spell or ability a permanent or a player became the target of, the ability that
/// was activated, the source of damage, or what an object becomes attached to or does something to. The one place that says which event carries one, and where.
pub(super) fn event_other(ev: &Event) -> u32 {
    if ev.kind == K::DamageDealt as u8 {
        return ev.a;
    }
    if ev.kind == K::Attach as u8 {
        return ev.b;
    }
    let named = ev.kind == K::Act as u8
        && matches!(
            ev.cause,
            act_kind::BECOMES_TARGET
                | act_kind::PLAYER_TARGETED
                | act_kind::ACTIVATED
                | act_kind::CREWS
                | act_kind::SADDLES
                | act_kind::ENLISTS
                | act_kind::REVEALS_DRAWN
                | act_kind::PERMISSION_USED
                | act_kind::EXPLOITED
        );
    if named { ev.b } else { 0 }
}

/// Marks with [`KEEPS_OTHER`] each match in `m` of an ability that names the other object of its
/// event (CR 603.2). A batch whose events have none pays one look at each row.
#[inline]
pub(super) fn mark_others<D: Buffer + ?Sized>(
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    m: &mut Matches,
) -> Result<(), TrigError> {
    if rows.iter().all(|ev| event_other(ev) == 0) {
        return Ok(());
    }
    mark(d, prog, rows, m)
}

#[cold]
#[inline(never)]
fn mark<D: Buffer + ?Sized>(
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    m: &mut Matches,
) -> Result<(), TrigError> {
    let idx = trig_index::read(d).map_err(TrigError::Derive)?;
    for x in m.as_mut_slice() {
        let ev = rows.get(usize::from(x.row));
        if ev.is_none_or(|ev| event_other(ev) == 0) {
            continue;
        }
        let e = idx.entry(usize::from(x.entry));
        let row = prog.trigger_by_routine(e.ability & !ABILITY_RECORD);
        if row.is_some_and(|t| gx_prog::spell::names_other(t.effect.ops)) {
            x.ctl |= KEEPS_OTHER;
        }
    }
    Ok(())
}

/// Whether the "if" of batch entry `e` about the objects that entered together holds (CR 603.2c,
/// 603.4): true for a row that has none.
#[inline]
pub(super) fn if_holds<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
    m: &Matches,
) -> bool {
    if e.subject_filter & trig_index::filter::PROGRAM == 0 {
        return true;
    }
    let c = prog.trigger_cond(e.ability & !ABILITY_RECORD);
    c.kind == cond::NONE || group_if((g, d, prog), (e, &c), at, ctl, m)
}

/// [`if_holds`] of a row with the condition `c`: its test or the two of a compound.
#[cold]
#[inline(never)]
fn group_if<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    (e, c): (&TrigEntry, &Cond),
    at: &Seen<'_>,
    ctl: u8,
    m: &Matches,
) -> bool {
    let row = TrigEntry {
        ability: e.ability & !ABILITY_RECORD,
        ..*e
    };
    let [a, b] = match c.kind {
        cond::ANY_OF | cond::ALL_OF => prog.trigger_cond_members(row.ability),
        _ => [*c, *c],
    };
    let Some(t) = prog
        .trigger_by_routine(row.ability)
        .filter(|_| a.filter.is_event_group())
    else {
        return true;
    };
    let mut holds = |x: &Cond| {
        let (mut n, mut entered) = (0, 0);
        for (ri, ev) in at.rows.iter().enumerate() {
            let before = m.before().get(ri).copied().unwrap_or(BeforeRow::NONE);
            let one = Seen::of((at.rows, ri, ev), subject_of(g, ev, false), before);
            if !program::event_ok(g, d, prog, &t, &row, &one, ctl) {
                continue;
            }
            entered += 1;
            // Engine point (CR 603.2c): wrong, the first one alone is asked.
            if entered > 1 && gx_state::mutant::on("group-if-asks-the-first") {
                break;
            }
            n += i32::from(program::entered_passes(
                (g, d, prog),
                (&t, &row),
                &x.filter,
                &one,
                ctl,
            ));
        }
        super::cond::compare(n, x.cmp, x.value)
    };
    match c.kind {
        cond::ANY_OF => holds(&a) || holds(&b),
        cond::ALL_OF => holds(&a) && holds(&b),
        _ => holds(&a),
    }
}

/// Whether the pending row of match `x` of entry `e` keeps its event's other object and no group: a
/// group's row keeps it itself ([`emit_group`]).
#[inline]
pub(super) fn other_alone(e: &TrigEntry, x: &Match) -> bool {
    x.ctl & KEEPS_OTHER != 0 && !is_grouped(e, x)
}

/// Whether the pending row of match `x` of entry `e` names a group ([`emit_group`]).
#[inline]
pub(super) fn is_grouped(e: &TrigEntry, x: &Match) -> bool {
    e.flags & flags::GROUP != 0 && x.subject != 0
}

/// The other object of `ev` that the pending row of a match with the marks `ctl` keeps, 0 for none.
pub(super) fn kept_other(ctl: u8, ev: &Event) -> u32 {
    if ctl & KEEPS_OTHER != 0 {
        event_other(ev)
    } else {
        0
    }
}

/// Maximum staged words for a `TriggerPend` of `n` group members: record +
/// subject/source LKI and their facts words + count + `n` member `ObjRef`s +
/// `n` member LKI images and their facts words.
const fn words(n: usize) -> usize {
    TRIG_RECORD_WORDS
        + 2 * (TRIG_LKI_WORDS + gx_state::facts::WORDS)
        + 1
        + n * (2 + TRIG_LKI_WORDS + gx_state::facts::WORDS)
}
/// The [`words`] of a group that a short run holds, nearly every group.
pub(super) const RUN_WORDS: usize = words(stack_word::MAX_RUN);
/// The [`words`] of the largest group.
pub(super) const MAX_GROUP_WORDS: usize = words(stack_word::MAX_GROUP);

/// The counted stall of a group of more than [`stack_word::MAX_GROUP`] members.
pub(super) const fn group_full() -> TrigError {
    TrigError::Emit(EmitError::Capacity(CapacityExceeded {
        what: Capacity::Pool,
        need: stack_word::MAX_GROUP as u32 + 1,
        free: stack_word::MAX_GROUP as u32,
    }))
}

/// Whether `o` and `e` are one ability for "one or more" (CR 603.2c): the
/// same source and routine and, for delayed records, the same record row
/// (CR 603.7), or for a once-each-turn row the same instance ([`instance`]).
/// One `On::Unattached` trigger has three index entries (`ZoneMove`,
/// `Unattach`, host-change `Attach`; CR 603.10c) under one key.
pub(super) fn same_ability(o: &TrigEntry, e: &TrigEntry) -> bool {
    o.source == e.source
        && o.ability == e.ability
        && (e.flags & (flags::DELAYED | flags::ONCE_EACH_TURN) == 0 || o.row == e.row)
}

/// The per-grant key in `e.row` for a granted once-each-turn trigger, or `None`
/// for a printed or delayed trigger (CR 113.2c, 602.5c).
#[inline]
pub(super) fn grant_key(e: &TrigEntry) -> Option<u16> {
    (e.flags & flags::ONCE_EACH_TURN != 0
        && e.flags & flags::DELAYED == 0
        && trig_index::is_grant_row(e.row))
    .then_some(e.row)
}

/// The object that gave the granted trigger `e` to its source, when its text names that object: the
/// index lists its slot as the entry's `row` (CR 113.10, 201.5a), and an object that gives an ability
/// is there (CR 611.3a). `None`, by one compare, for every other entry.
#[inline]
pub(super) fn given_by<G: EmitStore + ?Sized>(g: &mut G, e: &TrigEntry) -> Option<u32> {
    if e.row == NIL || e.flags & (flags::DELAYED | flags::ONCE_EACH_TURN) != 0 {
        return None;
    }
    let incarnation = g.regions().slots.get(usize::from(e.row))?.incarnation;
    let slot = e.row;
    Some(named_giver(ObjRef { slot, incarnation }.to_u32(), e.source))
}

/// The object an ability of `source` names as the one that gave it, which is `giver` (CR 113.10,
/// 201.5a): the one place an activated and a triggered ability both ask.
#[inline]
pub(crate) fn named_giver(giver: u32, source: u32) -> u32 {
    // Engine point (CR 113.10, 201.5a): wrong, the text names the object that has the ability.
    if gx_state::mutant::on("giver-is-the-ability-source") {
        return source;
    }
    giver
}

/// Which of the like printed abilities of its source once-each-turn entry `e` is, from 0.
fn instance(e: &TrigEntry) -> usize {
    if e.flags & flags::ONCE_EACH_TURN == 0
        || e.flags & flags::DELAYED != 0
        || e.row == NIL
        || trig_index::is_grant_row(e.row)
    {
        return 0;
    }
    usize::from(e.row)
}

/// Whether once-each-turn entry `e`, whose limit the routines `group` share, has triggered in turn
/// `turn` (CR 113.2c, 602.5c): a granted entry checks its per-turn `TRIG_ONCE_GRANT` link row
/// keyed by `(source, grant key)`, while a printed entry checks `trig_records`.
pub(super) fn spent<G: EmitStore + ?Sized>(
    g: &mut G,
    e: &TrigEntry,
    group: &core::ops::RangeInclusive<u16>,
    turn: u16,
) -> bool {
    let r = g.regions();
    if let Some(key) = grant_key(e) {
        return crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
            r.links.get(i).is_some_and(|rec| {
                rec.owner == e.source
                    && rec.link == crate::marks::link::TRIG_ONCE_GRANT
                    && rec.value == key
            })
        });
    }
    let mut used = r.trig_records.iter().enumerate().filter(|(i, m)| {
        !is_free(r.trig_free, *i)
            && m.source == e.source
            && group.contains(&m.ability)
            && m.last_turn() == turn
    });
    used.nth(instance(e)).is_some()
}

/// Whether `e` is the row of a printed ability that triggers only once (CR 603.2h, `Program::once_ever`).
#[inline]
pub(super) fn is_once_ever(e: &TrigEntry) -> bool {
    e.flags & (flags::ONCE | flags::DELAYED) == flags::ONCE
}

/// Whether the once-ever ability of `e` has triggered since its source became the object it is (CR 400.7,
/// 603.2h): its `TRIG_ONCE_EVER` link row, by the object and the routine.
#[cold]
pub(super) fn fired<G: EmitStore + ?Sized>(g: &mut G, e: &TrigEntry) -> bool {
    let r = g.regions();
    // Engine point (CR 400.7, 603.2h): wrong, the mark is that of every object with the ability.
    let of = |owner: u32| owner == e.source || gx_state::mutant::on("once-ever-is-every-objects");
    crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
        r.links.get(i).is_some_and(|rec| {
            rec.link == crate::marks::link::TRIG_ONCE_EVER
                && rec.value == e.ability
                && of(rec.owner)
        })
    })
}

/// Whether match entry `x` is batch entry `entry` or another entry of their
/// one ability ([`same_ability`]); the equal-entry test runs first.
fn same_key(idx: &TrigIndex<'_>, x: u16, entry: u16) -> bool {
    x == entry || same_ability(&idx.entry(x as usize), &idx.entry(entry as usize))
}

/// Engine point (CR 603.2d): wrong, each extra copy of a match counts as a member of its
/// own, and takes a real member's room. Debug builds only.
#[inline]
fn copies_count() -> bool {
    gx_state::mutant::on("extra-copies-count-as-members")
}

/// Counts members already recorded in `m` for batch entry `entry`'s ability
/// and reports whether `subject` is already among them.
pub(super) fn count_in(
    idx: &TrigIndex<'_>,
    m: &Matches,
    entry: u16,
    subject: u32,
) -> (usize, bool) {
    let mut n = 0usize;
    let mut seen = false;
    let mut before: Option<&Match> = None;
    for x in m.as_slice() {
        if x.subject != 0 && same_key(idx, x.entry, entry) {
            // An extra copy of a match (CR 603.2d) repeats its subject: one member.
            // `again::repeat` puts the copies directly behind their match, and a
            // later member goes to the end, so the neighbour tells a copy.
            let copy = before
                .is_some_and(|y| (y.entry, y.row, y.subject) == (x.entry, x.row, x.subject))
                && !copies_count();
            if !copy {
                n += 1;
            }
            if x.subject == subject {
                seen = true;
            }
        }
        before = Some(x);
    }
    (n, seen)
}

/// Engine point (CR 603.2c, 603.7c; wrong): whether a group that has `count` members takes no
/// more, since it has 32.
#[inline(always)]
pub(super) fn keeps_32(count: usize) -> bool {
    count >= stack_word::MAX_RUN && gx_state::mutant::on("group-keeps-thirty-two")
}

/// One collected group member: its `ObjRef`, its zone before the batch, and
/// whether it stays on the battlefield after becoming unattached
/// ([`super::live_unattach`]; CR 603.10c).
pub(super) type Member = (u32, u8, bool);

/// No other object.
#[cfg(test)]
const NO_OTHER: Member = (0, gx_state::zone::NONE, false);

/// Collects up to `N` distinct members for `leader` and
/// its continuations in `m`: every `BATCH_CONT` match of the leader's ability,
/// whichever of its index entries matched (CR 603.2c, 603.10c). The effect acts on
/// every member (CR 608.2c), so a larger group is none, never a short group.
fn collect_members<const N: usize>(
    idx: &TrigIndex<'_>,
    rows: &[Event],
    m: &Matches,
    leader: usize,
) -> Option<([Member; N], usize)> {
    let slice = m.as_slice();
    let mut members = [(0u32, 0u8, false); N];
    let Some(&head) = slice.get(leader) else {
        return Some((members, 0));
    };
    let mut count = 0usize;
    let head_row = rows.get(head.row as usize);
    let head_dmg = head_row.is_some_and(|r| r.kind == K::DamageDealt as u8);
    let head_to = head_row.map_or(0, |r| r.b);
    for (i, x) in slice.iter().enumerate().skip(leader) {
        let is_head = i == leader;
        let is_cont = !is_head && x.ctl & BATCH_CONT != 0 && same_key(idx, x.entry, head.entry);
        if (!is_head && !is_cont) || x.subject == 0 {
            continue;
        }
        if members.iter().take(count).any(|&(s, _, _)| s == x.subject) {
            continue;
        }
        // CR 510.2, 603.2c: one batch of combat damage has a leader for each damaged
        // recipient; a continuation belongs to the leader of its own recipient.
        // Engine point: every continuation of the ability joins every leader.
        if head_dmg
            && rows.get(x.row as usize).map(|r| r.b) != Some(head_to)
            && !gx_state::mutant::on("damage-members-of-every-player")
        {
            continue;
        }
        // CR 508.3b, 603.2c: a per-player attack row has a leader for each
        // defending player, and a member joins the leader of its own player.
        if x.amount != 0
            && head_row.is_some_and(|r| {
                r.kind == K::DeclareAttacker as u8 && super::attack::leader_key(r) != x.amount
            })
        {
            continue;
        }
        // Engine point (CR 508.3a, 603.2c): the group holds only its leader.
        if count >= 1 && gx_state::mutant::on("attack-group-leader-only") {
            break;
        }
        if keeps_32(count) {
            break;
        }
        let dst = members.get_mut(count)?;
        let ev = rows.get(x.row as usize).copied().unwrap_or(Event::ZERO);
        *dst = (
            x.subject,
            x.from,
            super::live_unattach(&idx.entry(x.entry as usize), &ev),
        );
        count += 1;
    }
    Some((members, count))
}

fn stage_head_lki<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    p: &Pending,
    (head, live): (Match, bool),
    before: Before<'_>,
    w: &mut [u16],
) -> (usize, u8) {
    let moved = |g: &mut G, r: u32| r != 0 && slot_of(g, r).is_none();
    let mut at = TRIG_RECORD_WORDS;
    let mut cause = pbit::GROUP;
    let mut source_done = false;
    if p.subject == head.subject && (live || moved(g, p.subject)) {
        let facts = facts_before(g, p.subject, before);
        let img = lki_image(g, d, p.subject, head.from, before);
        let bit = put_image(w, at, img, facts, pbit::SUBJECT_FACTS);
        cause |= pbit::SUBJECT_LKI | bit;
        at += TRIG_LKI_WORDS + if bit != 0 { gx_state::facts::WORDS } else { 0 };
        if p.source == p.subject {
            cause |= pbit::SOURCE_IS_SUBJECT;
            source_done = true;
        }
    }
    if !source_done && let Some((img, facts)) = left_source(g, d, p, before) {
        let bit = put_image(w, at, img, facts, pbit::SOURCE_FACTS);
        cause |= pbit::SOURCE_LKI | bit;
        at += TRIG_LKI_WORDS + if bit != 0 { gx_state::facts::WORDS } else { 0 };
    }
    (at, cause)
}

/// The `count` members in `list` with the event's `other` object after them, if it has one, and how
/// many entries that is; `None` when there is no room.
fn with_other<const N: usize>(
    mut list: [Member; N],
    count: usize,
    other: Member,
) -> Option<([Member; N], usize)> {
    if other.0 == 0 {
        return Some((list, count));
    }
    *list.get_mut(count)? = other;
    Some((list, count + 1))
}

/// Cold path of `trigger::pend` for a `BATCH` trigger with at least one object
/// subject: collects the leader and continuation matches for `x.entry`'s
/// ability, stages the pending record, optional subject/source LKI, member
/// `ObjRef`s, and their pre-batch LKI images (members that departed, and
/// members that stay on the battlefield after becoming unattached, CR
/// 603.10c), and emits one `TriggerPend`.
///
/// `other` is the event's other object, as a [`Member`] (its word 0 for none): it goes last in the
/// run and the row says so ([`Pending::has_other`]), so no reader of the group takes it for a
/// member. It keeps an image of its own when it departed, like one.
///
/// Working memory for 32 members serves nearly every group; a larger one takes the
/// memory of the largest, and one past that is a counted stall.
#[cold]
#[inline(never)]
pub(super) fn emit_group<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    at: (&[Event], LeftRows<'_>, u16),
    of: (&Matches, usize),
    (p, other): (&Pending, Member),
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    const RUN: usize = stack_word::MAX_RUN;
    const GROUP: usize = stack_word::MAX_GROUP;
    if emit_grouped::<J, L, G, RUN, RUN_WORDS>(g, d, log, at, of, (p, other))?
        || emit_grouped::<J, L, G, GROUP, MAX_GROUP_WORDS>(g, d, log, at, of, (p, other))?
    {
        return Ok(());
    }
    Err(group_full())
}

/// [`emit_group`] for a group of at most `N` members, `W` staged words; `false`, with
/// nothing done, for a larger one.
#[inline(never)]
fn emit_grouped<
    J: Journal,
    L: FullLog + ?Sized,
    G: EmitStore + Source + ?Sized,
    const N: usize,
    const W: usize,
>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (rows, left, batch): (&[Event], LeftRows<'_>, u16),
    (m, leader): (&Matches, usize),
    (p, other): (&Pending, Member),
) -> Result<bool, TrigError>
where
    G::Derived: Buffer,
{
    let Some(&head) = m.as_slice().get(leader) else {
        return Ok(true);
    };
    let found = {
        let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
        collect_members::<N>(&idx, rows, m, leader)
    };
    let Some((members, count)) = found.and_then(|(m, n)| with_other(m, n, other)) else {
        return Ok(false);
    };
    let mut p = *p;
    if other.0 != 0 {
        p.set_other();
    }
    let p = &p;
    if count == 0 {
        return Ok(true);
    }
    let head_live = members
        .first()
        .is_some_and(|&(s, _, l)| l && s == head.subject);
    let mut w = [0u16; W];
    bytes_to_words(&pending_to_bytes(p), &mut w);
    let (mut at, mut cause) = stage_head_lki(g, &*d, p, (head, head_live), (m, rows, left), &mut w);
    // A member holds an image when it departed or is a live unattached one.
    let held = |g: &mut G, (s, _, live): Member| s != 0 && (live || slot_of(g, s).is_none());
    let has_lki = members.iter().take(count).any(|&x| held(g, x));
    if let Some(dst) = w.get_mut(at) {
        *dst = count as u16;
    }
    at += 1;
    for &(subj, _, _) in members.iter().take(count) {
        if let Some(dst) = w.get_mut(at..at + 2)
            && let [lo, hi] = dst
        {
            *lo = subj as u16;
            *hi = (subj >> 16) as u16;
        }
        at += 2;
    }
    if has_lki {
        cause |= pbit::GROUP_LKI;
        // Every member image is followed by its facts word when any member has
        // one, zero allowed (D-ARCH1).
        let before = (m, rows, left);
        let has_facts = members
            .iter()
            .take(count)
            .any(|&x| held(g, x) && gone_image(g, &*d, (x.0, x.1), before).1 != 0);
        if has_facts {
            cause |= pbit::GROUP_FACTS;
        }
        for &x in members.iter().take(count) {
            // Other still-live members in a mixed group stage a zero image
            // (`old == 0`) so `fold_trigger_pend_group` keeps their live ObjRef
            // with no LKI row.
            let (img, facts) = if held(g, x) {
                gone_image(g, &*d, (x.0, x.1), before)
            } else {
                ([0u8; TRIG_LKI_WORDS * 2], facts_before(g, x.0, before))
            };
            if let Some(dst) = w.get_mut(at..at + TRIG_LKI_WORDS) {
                bytes_to_words(&img, dst);
            }
            at += TRIG_LKI_WORDS;
            if has_facts {
                if let Some(dst) = w.get_mut(at..at + gx_state::facts::WORDS) {
                    dst.copy_from_slice(&gx_state::facts::to_words(facts));
                }
                at += gx_state::facts::WORDS;
            }
        }
    }
    let ev = Event::new(K::TriggerPend, batch)
        .with_cause(cause)
        .with_b(attacked_before((m, rows, left), p.source));
    let holds = |o| o == p.source || members.iter().take(count).any(|x| x.0 == o);
    let words = w.get(..at).unwrap_or(&[]);
    kept::emit_pend::<J, L, G>(g, d, log, (ev, words), left, holds)?;
    Ok(true)
}

/// Whether the group of a cast row is the spell's targets, not the spell
/// ([`cond::TARGETS_ARE_GROUP`]).
#[cold]
#[inline(never)]
pub(super) fn is_of_targets(prog: &dyn Program, e: &TrigEntry) -> bool {
    let c = prog.trigger_cond(e.ability);
    c.kind == cond::SPELL_TARGETS
        && c.value & cond::TARGETS_ARE_GROUP != 0
        // Engine point (CR 603.2, 608.2c): "those creatures" is the spell that was cast.
        && !gx_state::mutant::on("cast-group-is-the-spell")
}

/// Pushes the match `m` of a cast row whose group is the spell's targets that pass its test
/// ([`is_of_targets`]), each object once: the first leads and the others follow it. They are the
/// targets as the ability triggers (CR 603.2), so it knows them when the spell is gone or has other ones
/// (CR 608.2h).
#[cold]
#[inline(never)]
pub(super) fn push_targets<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (e, at): (&TrigEntry, &super::Seen<'_>),
    (m, again): (Match, bool),
    out: &mut Matches,
) -> Result<(), TrigError> {
    let mut found = [0u32; stack_word::MAX_TARGETS];
    let mut n = 0usize;
    let c = prog.trigger_cond(e.ability);
    let of = (m.ctl & !MARKS, e.source);
    super::cond::spell_targets(g, d, prog, &c, of, at.ev, |t| {
        if !found.iter().take(n).any(|&x| x == t)
            && let Some(dst) = found.get_mut(n)
        {
            *dst = t;
            n += 1;
        }
    });
    let mut left = found.iter().take(n);
    let Some(&first) = left.next() else {
        return Ok(());
    };
    let m = Match {
        subject: first,
        ..m
    };
    out.push(m)?;
    if again {
        super::again::repeat(g, d, prog, (e, at), m, out)?;
    }
    for &subject in left {
        // Engine point (CR 608.2c): only the first target is one of "those creatures".
        if gx_state::mutant::on("cast-group-first-target-only") {
            break;
        }
        out.push(Match {
            ctl: m.ctl | BATCH_CONT,
            subject,
            ..m
        })?;
    }
    Ok(())
}

/// Appends a continuation member for a `GROUP` batch entry that already has a
/// leader in `m`, deduplicating by `subject`. It counts no limit: these members may
/// belong to several leaders, and [`collect_members`] sizes each leader's own group.
pub(super) fn append_continuation(
    idx: &TrigIndex<'_>,
    m: &mut Matches,
    (entry, row): (usize, usize),
    from: u8,
    (ctl, key): (u8, u16),
    subject: u32,
) -> Result<(), TrigError> {
    if subject == 0 {
        return Ok(());
    }
    let (entry, row) = (entry as u16, row as u16);
    let (n, seen) = count_in(idx, m, entry, subject);
    // Engine points (wrong): the last members are dropped once the members of every
    // attacked player (CR 508.3b), or those and the extra copies (CR 603.2d), are 32.
    let shared = || gx_state::mutant::on("attack-groups-share-one-room") || copies_count();
    if seen || (n >= stack_word::MAX_RUN && shared()) {
        return Ok(());
    }
    m.push(Match {
        entry,
        row,
        from,
        ctl: ctl | BATCH_CONT,
        subject,
        // A per-player attack row's member keeps its defender (see `collect_members`).
        amount: key,
    })
}

/// Whether the pending area already holds (source, ability) for this batch, for each instance of
/// the ability up to `e`'s.
pub(super) fn batch_in_pending<G: EmitStore + ?Sized>(
    g: &mut G,
    e: &TrigEntry,
    batch: u16,
) -> bool {
    if grant_key(e).is_some() {
        return false;
    }
    let r = g.regions();
    let mut held = r.pending.iter().enumerate().filter(|(i, p)| {
        !is_free(r.pending_free, *i)
            && p.source == e.source
            && p.ability == e.ability
            && p.batch == batch
    });
    held.nth(instance(e)).is_some()
}

/// Whether the trigger of routine `ability` counts all the cards of its event in the pending row's amount, beside the
/// group: a mill is one event however many batches write it, and the group has room for the first one (CR 603.2c,
/// 701.17a). Nothing else gives such a row an amount.
pub(crate) fn counts_all(prog: &dyn Program, ability: u16) -> bool {
    let row = prog.trigger_by_routine(ability & !ABILITY_RECORD);
    row.is_some_and(|t| t.on == gx_prog::spell::On::Mills)
}

/// Adds a card to the amount of its trigger by entry `entry` when the group that `m` has is full
/// ([`counts_all`]): a replacement can make a batch of mills larger than any group.
#[inline]
pub(super) fn counted_past(
    prog: &dyn Program,
    idx: &TrigIndex<'_>,
    m: &mut Matches,
    entry: usize,
) -> bool {
    m.as_slice().len() >= stack_word::MAX_GROUP && past_group(prog, idx, m, entry as u16)
}

#[cold]
#[inline(never)]
fn past_group(prog: &dyn Program, idx: &TrigIndex<'_>, m: &mut Matches, entry: u16) -> bool {
    let of = |x: &Match| same_key(idx, x.entry, entry);
    let leads = |x: &Match| x.ctl & BATCH_CONT == 0 && of(x);
    if count_in(idx, m, entry, 0).0 < stack_word::MAX_GROUP
        || !counts_all(prog, idx.entry(usize::from(entry)).ability)
        || !m.as_slice().iter().any(leads)
    {
        return false;
    }
    for x in m.as_mut_slice().iter_mut().filter(|x| leads(x)) {
        x.amount = x.amount.saturating_add(1);
    }
    true
}

/// The verdict on a card of a later batch of an event whose trigger by `e` waits already.
#[cold]
#[inline(never)]
pub(super) fn later_card(prog: &dyn Program, e: &TrigEntry, ctl: u8) -> EntryMatch {
    // Engine point (CR 603.2c, 701.17a): wrong, the trigger knows the cards of the first batch alone.
    if e.flags & flags::GROUP == 0
        || !counts_all(prog, e.ability)
        || gx_state::mutant::on("later-milled-cards-uncounted")
    {
        return EntryMatch::None;
    }
    EntryMatch::GroupMember(ctl, 0)
}

/// Adds the cards in `m` of a later batch ([`later_card`]) to the triggers of their event that wait, before this batch's own do.
#[cold]
#[inline(never)]
pub(super) fn add_later<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    (m, batch): (&Matches, u16),
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    for row in 0..g.regions().pending.len() {
        let more = {
            let r = g.regions();
            let Some(p) = r.pending.get(row).filter(|p| p.batch == batch) else {
                continue;
            };
            if is_free(r.pending_free, row) || !counts_all(prog, p.ability) {
                continue;
            }
            let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
            let own = per_player(prog, p.ability);
            let of = |o: u32| {
                let s = r.slots.get(usize::from(ObjRef::from_u32(o).slot));
                s.filter(|_| own).map(|s| s.owner())
            };
            let later = m.as_slice().iter().filter(|x| {
                let e = idx.entry(usize::from(x.entry));
                x.ctl & BATCH_CONT != 0
                    && (e.source, e.ability) == (p.source, p.ability)
                    && instance(&e) == 0
                    && of(x.subject) == of(p.subject)
            });
            later.count()
        };
        if more != 0 {
            let ev = Event::new(K::TriggerPut, batch)
                .with_cause(trig_put::MORE)
                .with_b(more as u32)
                .with_c(row as u32);
            emit::<J, L, G>(g, d, log, &ev, &[])?;
        }
    }
    Ok(())
}

/// The routines of the printed ability whose once-each-turn limit routine
/// `ability` has (CR 603.2h): the rows an "or" trigger split into, one after
/// another, each but the first saying it shares the limit of the one before
/// it (`Program::once_with_prev`). `ability..=ability` for a row of its own.
pub(super) fn limit_group(prog: &dyn Program, ability: u16) -> core::ops::RangeInclusive<u16> {
    // Engine point (CR 603.2h): each event has a limit of its own.
    if gx_state::mutant::on("shared-limit-counts-each-event") || ability >= ABILITY_RECORD {
        return ability..=ability;
    }
    let (mut lo, mut hi) = (ability, ability);
    while prog.once_with_prev(lo) && lo > 0 {
        lo -= 1;
    }
    while hi < ABILITY_RECORD - 1 && prog.once_with_prev(hi + 1) {
        hi += 1;
    }
    lo..=hi
}

/// Whether another row of `e`'s limit group `group` already triggers in this
/// batch: it is pending for it, or matched in `m` (CR 603.2h).
pub(super) fn limit_mate_taken<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &TrigIndex<'_>,
    e: &TrigEntry,
    group: core::ops::RangeInclusive<u16>,
    (batch, m): (u16, &Matches),
) -> bool {
    let mate = |a: u16| a != e.ability && group.contains(&a);
    if let Some(key) = grant_key(e) {
        return m.as_slice().iter().any(|x| {
            let o = idx.entry(x.entry as usize);
            o.source == e.source && mate(o.ability) && grant_key(&o) == Some(key)
        });
    }
    let r = g.regions();
    let mut held = r.pending.iter().enumerate().filter(|(i, p)| {
        !is_free(r.pending_free, *i) && p.source == e.source && mate(p.ability) && p.batch == batch
    });
    held.nth(instance(e)).is_some()
        || m.as_slice().iter().any(|x| {
            let o = idx.entry(x.entry as usize);
            o.source == e.source
                && mate(o.ability)
                && grant_key(&o).is_none()
                && instance(&o) == instance(e)
        })
}

/// Whether `m` already holds (source, ability) in this phase. Two delayed
/// records of one source and routine are two abilities (CR 603.7), told apart
/// by their record row.
pub(super) fn batch_in_matches(idx: &TrigIndex<'_>, e: &TrigEntry, m: &Matches) -> bool {
    m.as_slice()
        .iter()
        .any(|x| same_ability(&idx.entry(x.entry as usize), e))
}

/// Whether the card `card` of a "a player discards (or mills) one or more cards" row
/// ([`this::PER_PLAYER`](gx_prog::spell::this::PER_PLAYER) on an `On::Discard` or `On::Mills` row) is of a player no
/// earlier match of the same ability, or its trigger pending for `batch`, is about (CR 603.2c): that player's discards trigger it too. A
/// card is discarded or milled by its owner (CR 701.9a, 701.17a, 400.3).
#[cold]
#[inline(never)]
pub(super) fn opens_new_discarder<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, e): (&TrigIndex<'_>, &TrigEntry),
    (card, batch, m): (u32, u16, &Matches),
) -> bool {
    if !per_player(prog, e.ability) {
        return false;
    }
    let r = g.regions();
    let of = |o: u32| {
        r.slots
            .get(usize::from(ObjRef::from_u32(o).slot))
            .map(|s| s.owner())
    };
    let who = of(card);
    let pends = r.pending.iter().enumerate().any(|(i, p)| {
        !is_free(r.pending_free, i)
            && (p.source, p.ability, p.batch) == (e.source, e.ability, batch)
            // Engine point (CR 603.2c): wrong, the trigger of one player is that of every player.
            && (of(p.subject) == who || gx_state::mutant::on("one-miller-pends-for-all"))
    });
    !pends
        && !(m.as_slice().iter())
            .any(|x| same_ability(&idx.entry(usize::from(x.entry)), e) && of(x.subject) == who)
}

/// Whether routine `ability` is that of a "a player discards (or mills) one or more cards" row.
fn per_player(prog: &dyn Program, ability: u16) -> bool {
    use gx_prog::spell::{On, this};
    let row = prog.trigger_by_routine(ability & !ABILITY_RECORD);
    let discards = |on| matches!(on, On::Discard | On::Mills);
    row.is_some_and(|t| discards(t.on) && t.this & this::PER_PLAYER != 0)
}

/// One entry's verdict in a matching phase.
pub(super) enum EntryMatch {
    None,
    Leader(u8),
    GroupMember(u8, u16),
    /// A later placement of counters on an object a counters row already
    /// matched in this batch: its count joins that match (CR 603.2c, 608.2h).
    Fold,
}

/// The event's other object of the triggered ability in stack slot `si` (such as the spell that a
/// creature became the target of), if its event has one (CR 603.2, 608.2h): the full reference, of
/// the object as it was at the event when it is gone since. The group's members are never it.
pub fn other_object<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<ObjRef> {
    // Engine point (CR 603.2, 608.2h): wrong, it is whatever is next on the stack by then.
    if gx_state::mutant::on("event-other-is-next-on-the-stack") {
        let r = g.regions();
        let stack = gx_state::zone::segment(r.order, r.zones, r.index, gx_state::zone::stack(r.n));
        let slot = *stack.iter().find(|&&s| usize::from(s) != si)?;
        let incarnation = r.slots.get(usize::from(slot))?.incarnation;
        return Some(ObjRef { slot, incarnation });
    }
    let at = {
        let r = g.regions();
        gx_state::event::emit::ability_other(r.slots, r.choices, si)?
    };
    crate::exec::Exec::group_member_at(g, at)
}

/// The `GET` properties that [`beside`] reads.
pub(crate) const BESIDE: [u8; 3] = {
    use gx_prog::filter::prop::{ACTIVATED_THIS_TURN, EVENT_OTHER, GIVEN_BY};
    [GIVEN_BY, EVENT_OTHER, ACTIVATED_THIS_TURN]
};

/// What the ability on the stack `on` names beside its event's members, as an operand: the `GET`
/// property `p` is its giver ([`giver`]), the event's other object ([`other_object`]), or how often
/// it was activated this turn.
pub(crate) fn beside<G: EmitStore + ?Sized>(g: &mut G, on: u32, p: u8) -> Option<u32> {
    if p == gx_prog::filter::prop::GIVEN_BY {
        return giver(g, on);
    }
    if p == gx_prog::filter::prop::ACTIVATED_THIS_TURN {
        return crate::control::activate::activated_this_turn(g, on);
    }
    let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(on))?;
    other_object(g, usize::from(si))
        .map(ObjRef::to_u32)
        // CR 614.6: the object that a text is about which is followed in place of its event.
        .or_else(|| crate::control::replace::replaced(g))
}

/// The object that gave the ability on the stack `on` to its source (CR 113.10, 201.5a): a full
/// reference, which may be gone (CR 400.7). An activated ability keeps it in choice word 0
/// (`control::activate::costs::grant`), a triggered one behind its event group. `None` for an
/// ability that names no giver.
fn giver<G: EmitStore + ?Sized>(g: &mut G, on: u32) -> Option<u32> {
    use gx_state::event::push_ability::ACTIVATED;
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(on))?;
    let s = r.slots.get(usize::from(si))?;
    if s.stack_source == 0 {
        return None;
    }
    if s.cast_flags & ACTIVATED == 0 {
        let at = gx_state::event::emit::ability_giver(r.slots, r.choices, usize::from(si))?;
        return crate::exec::Exec::group_member_at(g, at).map(ObjRef::to_u32);
    }
    let (first, _) = gx_state::event::emit::stack_word::run(s.choice_at)?;
    r.choices.get(first).copied().filter(|&v| v != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The other object goes after the members and never in place of one: with no room left the
    /// larger memory is asked for, and past the largest the group is the counted stall.
    #[test]
    fn the_other_object_goes_last_or_finds_no_room() {
        let spell: Member = (9, 1, false);
        let list: [Member; 3] = [(1, 0, false), (2, 0, false), NO_OTHER];
        assert_eq!(with_other(list, 2, NO_OTHER), Some((list, 2)));
        let [a, b, _] = list;
        assert_eq!(with_other(list, 2, spell), Some(([a, b, spell], 3)));
        assert_eq!(with_other([a, b, a], 3, spell), None);
    }
}
