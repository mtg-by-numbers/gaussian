//! `gx-compile::layout::trigger`: one triggered ability's row ([`trigger_row`])
//! and its event table.
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::{PlayerDeed, StickerKind, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef};
use gx_prog::spell::{On, seat, this};

use super::parts::{
    self, lost_seat_of, player_event_seat_of, seat_of, step_id, step_seat_of, this_of, zone_change,
};
use super::{
    MAX_TARGETS, TriggerRow, atkwith, blocked, counters, library, manatrig, nth, pending,
    statetrig, targeting, upto,
};
use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine;

/// Compiles one triggered ability (CR 603.1): event, relations, filter and
/// routine. A trigger on a permanent being tapped for mana is a triggered
/// mana ability (CR 605.1b) that the engine runs at once, with no stack
/// (605.4a), so it is refused when it could not be one: with a target, with
/// an intervening "if", or with a routine that adds no mana; any other
/// trigger whose routine adds mana is an ordinary triggered ability (CR
/// 605.5). Stray event-group reads are refused.
pub fn trigger_row(ev: &TriggerEvent, body: &Body, st: &Subtypes) -> Result<TriggerRow, Refusal> {
    trigger_row_with(ev, body, st, (false, None))
}

/// [`trigger_row`] for the ability at index `once` of its face: its body may be
/// "you may do it, but only once each turn" (`Effect::MayOnceEachTurn`, CR
/// 603.2h), whose mark the index picks (`marks::link::ONCE_TAKEN`). The row
/// then tests `cond::ONCE_NOT_TAKEN` when the event occurs.
pub fn trigger_row_at(
    ev: &TriggerEvent,
    body: &Body,
    st: &Subtypes,
    once: u8,
) -> Result<TriggerRow, Refusal> {
    trigger_row_with(ev, body, st, (false, Some(once)))
}

/// Whether the body is "you may do it, but only once each turn": the whole
/// body of the trigger, with no other step (CR 603.2h) but its condition.
fn once_body(body: &Body) -> Result<bool, Refusal> {
    use gx_ir::effect::Effect;
    let any = crate::walk::all(&body.effects)
        .iter()
        .any(|e| matches!(e, Effect::MayOnceEachTurn(_)));
    match (any, body.effects.as_slice()) {
        (false, _) => Ok(false),
        (
            true,
            [Effect::MayOnceEachTurn(_)] | [Effect::Intervening(_), Effect::MayOnceEachTurn(_)],
        ) => Ok(true),
        _ => Err("engine:once each turn beside other steps".into()),
    }
}

/// What a card revealed from an opening hand does must be over at once, with no question and no
/// event of its own that could wait (CR 103.6b): delayed triggers only.
fn opening_body(ev: &TriggerEvent, body: &Body) -> Result<(), Refusal> {
    use gx_ir::effect::Effect;
    let later = |e: &Effect| matches!(e, Effect::DelayedTrigger(_));
    match ev {
        TriggerEvent::OpeningHand { .. } if !body.effects.iter().all(later) => {
            Err("engine:opening hand body".into())
        }
        _ => Ok(()),
    }
}

/// The trigger's routine: a held delayed trigger's, one whose whole body is
/// limited to once each turn under mark `once_ix` (CR 603.2h), or a plain one.
fn routine_of(
    ev: &TriggerEvent,
    body: &Body,
    st: &Subtypes,
    (held, once_ix): (bool, Option<u8>),
) -> Result<routine::Compiled, Refusal> {
    let became = routine::became_in(ev);
    match once_ix {
        _ if held => routine::compile_trigger_held(body, st, became),
        Some(ix) => routine::follow::with_source_live(ev, || {
            routine::compile_trigger_once(body, st, became, ix)
        }),
        None if is_own_cast(ev) => routine::follow::with_source_live(ev, || {
            routine::copy_spell::own_cast(|| routine::compile_trigger(body, st, became))
        }),
        None => {
            routine::follow::with_source_live(ev, || routine::compile_trigger(body, st, became))
        }
    }
}

/// Whether `ev` is the cast of the ability's own spell (CR 702.40a).
fn is_own_cast(ev: &TriggerEvent) -> bool {
    use gx_ir::filter::{Filter, ObjRef};
    let own = Filter::SameObject(ObjRef::Source);
    matches!(ev, TriggerEvent::Cast { spells, .. } if *spells == own)
}

/// The row's condition and its members: `row`, and for a body limited to once each turn under
/// mark `once_ix` also the test that it was not taken this turn. The action is
/// limited, not the trigger (CR 603.2h).
fn once_cond(row: nth::Row, once_ix: Option<u8>) -> Result<nth::Row, Refusal> {
    let Some(ix) = once_ix else {
        return Ok(row);
    };
    let left = gx_prog::spell::Cond {
        kind: gx_prog::spell::cond::ONCE_NOT_TAKEN,
        value: i16::from(ix),
        ..gx_prog::spell::Cond::NONE
    };
    nth::both(left, row.0)
}

/// CR 508.1: the source's own attack counts its declared attacks.
fn own_attack(ev: &TriggerEvent) -> bool {
    matches!(
        ev,
        TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source))
    )
}

/// What the compiled routine `c` of `body` may do in a row of event `ev`; the row counts a `batch`, or
/// an `nth` time.
fn check_routine(
    (ev, body): (&TriggerEvent, &Body),
    c: &mut routine::Compiled,
    targets: usize,
    (batch, nth, for_mana): (bool, Option<u8>, bool),
) -> Result<(), Refusal> {
    let grouped = batch || nth.is_some();
    if usize::from(c.targets) > targets {
        return Err("compile:target register".into());
    }
    manatrig::row_shape((c, ev), targets, for_mana)?;
    routine::counters_lki(ev, grouped, c)?;
    // CR 603.10a: the row of a death keeps one number, its counters or what was attached.
    if c.reads_counters_lki && routine::targets::were_attached(body)?.is_some() {
        return Err("engine:two numbers of a death".into());
    }
    routine::cast_x(ev, body, c)?;
    routine::group_pick(ev, c)?;
    // CR 608.2h: a source that left keeps whether it was equipped, but only so many of what was on it, and
    // nothing of a token that is gone too: a count of them could end the game.
    let holds = |of: fn(&gx_prog::filter::Filter) -> bool| super::reads::in_words(&c.words, of);
    if holds(|f| f.reads_worn()) && holds(|f| f.reads_attached()) {
        return Err("engine:attachment state of a source beside what is attached to it".into());
    }
    Ok(())
}

/// Refuses a test of the event group that the row could not ask once of them all: of an ability that
/// triggers for each (CR 603.2c), or beside an event's own test, asked for each of them (CR 603.4).
fn group_tests(
    batch: bool,
    cond: &gx_prog::spell::Cond,
    members: &[gx_prog::spell::Cond; 2],
) -> Result<(), Refusal> {
    let group = |c: &gx_prog::spell::Cond| c.filter.is_event_group();
    if !batch && std::iter::once(cond).chain(members).any(group) {
        return Err("engine:event group test without a batch".into());
    }
    if group(&members[0]) != group(&members[1]) {
        return Err("engine:event group test beside another".into());
    }
    Ok(())
}

/// `this` bits for `On::Cast` event amounts (`SPELL_X` or `INSTANT_SORCERY_BEFORE`).
fn cast_amount_bits(on: On, this: u8, c: &routine::Compiled) -> Result<u8, Refusal> {
    let Some(all_players) = c.reads_cast_before else {
        return Ok(u8::from(c.reads_cast_x) * this::SPELL_X);
    };
    if on != On::Cast
        || c.reads_cast_x
        || this & this::SPELL_SOURCE != 0
        || this & this::RELATION_MASK == this::SOURCE
    {
        return Err("engine:cast-before on non-cast trigger".into());
    }
    Ok(this::INSTANT_SORCERY_BEFORE | if !all_players { this::SPELL_X } else { 0 })
}

pub(super) fn trigger_row_with(
    ev: &TriggerEvent,
    body: &Body,
    st: &Subtypes,
    (held, once_ix): (bool, Option<u8>),
) -> Result<TriggerRow, Refusal> {
    let ((row, in_place), limited) = (routine::reflexive::take_in_row(), once_body(body)?);
    opening_body(ev, body)?;
    if limited && (held || once_ix.is_none_or(|i| i >= gx_prog::spell::cond::ONCE_TAKEN_N)) {
        return Err("engine:once each turn outside a face's trigger".into());
    }
    let which = nth::Which::of(ev);
    let (ev, batch, nth, once) = peel_event(ev)?;
    let (ev, pair_other) = blocked::peel(ev);
    crate::discard::unbatched(ev, nth.is_some())?;
    let body = &*statetrig::body((ev, batch || once || nth.is_some()), body, st)?;
    let counters = counters::marks(ev, batch, nth, st)?;
    // CR 106.12a, 605.1b: a "tapped for mana" row is a triggered mana ability.
    let for_mana = manatrig::marks(ev, batch, nth)?;
    let (on, seat, objects) = event_parts(ev, batch, st)?;
    let seat = parts::player_row(&on, blocked::once(ev, pair_other, seat))?;
    refuse_shapes(ev, body)?;
    let (modes, mode_targets, (mode_pick, mut mode_when)) =
        parts::trigger_modes(body, body.targets.len(), st)?;
    let (targets, extra_up_to) = parts::trigger_targets(&body.targets, modes > 0, st)?;
    manatrig::target_x(ev, &targets)?;
    let (mut this, rest) = this_of(objects);
    let filter = subject_filter(cast_from(rest, on, body), on, ev, st)?;
    let many = batch || once || limited || nth.is_some();
    let other = other_object((ev, body), on == On::Die && !many, held, st)?;
    let once_ix = once_ix.filter(|_| limited);
    let mut c = routine_of(ev, body, st, (held, once_ix))?;
    parts::mode_watch(body, mode_when.as_mut(), &mut c.watches, st)?;
    check_routine((ev, body), &mut c, targets.len(), (batch, nth, for_mana))?;
    let reads = reflex_marks((ev, body, &targets), (&on, batch, held, row))?;
    check_event_reads(ev, &c, (&on, seat), (batch, held || row, in_place))?;
    // The group of a held delayed trigger is its held members (`gx-core::trigger::held`), no batch.
    let group = (c.reads_group || reads) && !held && !row;
    let (on, counters) = counters::grouped(ev, on, (group, counters), st)?;
    this |= event_bits(ev, batch, counters::limit(ev, nth, once), group, st);
    // CR 107.3e, 601.2i: the row's amount is the X of the spell cast or instants/sorceries before it.
    this |= cast_amount_bits(on, this, &c)? | atkwith::named(ev, &c, &targets);
    let count = ((nth, once, counters, own_attack(ev)), (which, batch));
    let row = nth::cond((on, ev), count, body, (st, &mut c))?;
    let ((got, members), marks) = atkwith::cond(ev, row, this, st)?;
    let (got, members) = blocked::pair_row(ev, pair_other, (members, (got, marks)), st)?;
    let (cond, once) = targeting::cond((ev, body), got, st)?;
    let (cond, members) = once_cond((library::entered((ev, this), cond)?, members), once_ix)?;
    let mut this = manatrig::finish(this | once | body_bits(ev, body), cond, (for_mana, ev))?;
    group_tests(batch, &cond, &members)?;
    // CR 605.1b: a "sacrifice" row that could be a mana ability is marked as one.
    this |= manatrig::sacrifice_bit(ev, (batch, nth, held), &c, (this, cond, targets.len()));
    let (mut tally, divide) = (Box::new(c.tally), trigger_divide(body, modes, this)?);
    tally_rows(on, std::iter::once(&cond).chain(&members), &mut tally);
    Ok(TriggerRow {
        tally,
        on,
        seat,
        this,
        filter,
        ops: c.ops,
        adds: c.adds,
        words: c.words,
        regs: c.regs.max(targets.len() as u8).max(1),
        picks: upto::picks(body, &targets, (modes, true))?,
        targets,
        cond,
        members,
        batch,
        modes,
        mode_targets,
        mode_pick,
        mode_when,
        up_to: upto::mask(&body.targets) | extra_up_to,
        mode_history: routine::m1p::fight::mode_history(body)?,
        created: crate::replace::finish_ability(c.created, for_mana)?,
        created_filters: c.created_filters,
        created_bodies: c.created_bodies,
        other,
        permits: c.permits,
        copy_excepts: c.copy_excepts,
        copy_names: c.copy_names,
        watches: c.watches,
        count_read: c.count_read,
        divide,
        totals: upto::totals(body)?,
        cant_be_countered: body.cant_be_countered,
        run_word: routine::ability_run_index(body)?,
        ..TriggerRow::default()
    })
}

/// `rest` of the spells a cast row names, without the zone they are cast from if the condition of its `body`
/// asks for the same one (CR 601.2a, 603.4): the event's object does not say it, and the count of the turn's
/// casts reads it from the whole filter ([`nth::cond`]).
fn cast_from(rest: Filter, on: On, body: &Body) -> Filter {
    use gx_ir::{effect::Effect, filter::Relation, flow::Cond};
    let asked = |own: Cond| {
        let is = |e: &Effect| matches!(e, Effect::Intervening(Cond::OnEvent(c)) if **c == own);
        body.effects.iter().any(is)
    };
    match rest {
        Filter::CastFrom(z) if on == On::Cast && asked(Cond::SpellCastFrom(z)) => Filter::Any,
        Filter::Not(x) if on == On::Cast => match &*x {
            Filter::AllOf(v)
                if matches!(v.as_slice(), [Filter::CastFrom(z), Filter::Owner(Relation::You)]
                    if asked(Cond::Not(Box::new(Cond::SpellCastFromCaster(*z))))) =>
            {
                Filter::Any
            }
            _ => Filter::Not(x),
        },
        f => f,
    }
}

/// The row's filter over the event's object, `rest` of the objects the event names.
fn subject_filter(
    rest: Filter,
    on: On,
    ev: &TriggerEvent,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    let rest = library::from_zone(ev, rest);
    let filter = filter::compile_with(&rest, Site::TriggerSubject, st, filter::fills::TRIGGER)?;
    subject_state(&filter, on, ev)?;
    Ok(filter)
}

/// The filter over the event's other object (side table `TRIGGER_OTHER`; CR 603.2): the
/// spell or ability a permanent becomes the target of, or what an object becomes attached to or does something to. A delayed trigger has no row there.
/// Of a death heard once for each creature (`death`): what was attached to it, when the body reads how
/// many there were, counted as it dies (CR 603.10a).
fn other_object(
    (ev, body): (&TriggerEvent, &Body),
    death: bool,
    held: bool,
    st: &Subtypes,
) -> Result<Option<gx_prog::filter::Filter>, Refusal> {
    match routine::targets::were_attached(body)? {
        Some(f) if death && !held => return filter::compile(&f, Site::Other, st).map(Some),
        Some(_) => return Err("engine:what was attached outside a death".into()),
        None => {}
    }
    match ev {
        TriggerEvent::BecomesTarget {
            of: Filter::Any, ..
        }
        | TriggerEvent::PlayerBecomesTarget {
            of: Filter::Any, ..
        } => Ok(None),
        TriggerEvent::BecomesTarget { .. }
        | TriggerEvent::PlayerBecomesTarget { .. }
        | TriggerEvent::BecomesAttached { .. }
        | TriggerEvent::ActsOn { .. }
            if held =>
        {
            Err("engine:event's other object in a delayed trigger".into())
        }
        TriggerEvent::BecomesTarget { of, .. } | TriggerEvent::PlayerBecomesTarget { of, .. } => {
            filter::compile(of, Site::Other, st).map(Some)
        }
        TriggerEvent::BecomesAttached { hosts: of, .. }
        | TriggerEvent::ActsOn { others: of, .. } => filter::compile(of, Site::Other, st).map(Some),
        _ => Ok(None),
    }
}

/// The amount `body` divides among a triggered ability's targets, a constant or the number its
/// run word reads (CR 603.3d, 601.2d); refuses a modal trigger, or one
/// whose `choices` run already carries an event group.
fn trigger_divide(body: &Body, modes: u8, this: u8) -> Result<u16, Refusal> {
    let divide = upto::divide(body)?;
    if divide != 0 && (modes > 0 || this & this::GROUP != 0) {
        return Err("compile:divided total".into());
    }
    Ok(divide)
}

/// The bodies a trigger row cannot hold: more targets than the engine's and a count of targets read from an announced X (CR 603.3d: a trigger's
/// X is its event's or source's, not announced). A count X bounds neither way, or one of exactly a
/// number read from the game, is a run word's one place ([`upto::counts`] checks it). Nor one that
/// gives control of the spell cast.
fn refuse_shapes(ev: &TriggerEvent, body: &Body) -> Result<(), Refusal> {
    crate::effects::spell_control::of_event(ev, body)?;
    if body.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    let read = body.read.is_some();
    if body.counts.iter().any(|c| c.max_x || c.min_x && !read) {
        return Err("engine:trigger target count X".into());
    }
    // The number read says whether fewer may be chosen (`CountRead::exact`).
    let mut open = body.clone();
    open.counts.iter_mut().for_each(|c| c.min_x = false);
    upto::counts(&open)?;
    Ok(())
}

/// A trigger event without its wrappers: the batch, "the Nth time this turn" and
/// "only once each turn" layers, as `(inner event, batch, nth, once)`.
fn peel_event(ev: &TriggerEvent) -> Result<(&TriggerEvent, bool, Option<u8>, bool), Refusal> {
    use TriggerEvent as T;
    let mut batch = matches!(ev, T::Batch(_));
    let ev = if let T::Batch(inner) = ev {
        inner.as_ref()
    } else {
        ev
    };
    // CR 603.2: "the Nth time this turn" is the inner event's row plus a
    // trigger-time count of the seat's this-turn tally; CR 603.2h: "only
    // once each turn" is the inner row with the once-each-turn mark.
    let (ev, nth, once) = match ev {
        T::NthEachTurn(inner, n) | T::FromNthEachTurn(inner, n) | T::NthOfTurn(inner, n) => {
            (inner.as_ref(), Some(*n), false)
        }
        T::OnceEachTurn(inner) => (inner.as_ref(), Some(1), true),
        other => (other, None, false),
    };
    let ev = if !batch && let T::Batch(inner) = ev {
        batch = true;
        inner.as_ref()
    } else {
        ev
    };
    Ok((ev, batch, nth, once))
}

/// What the objects that `ev` hears of must pass, whatever its row is (CR 603.2).
pub(crate) fn heard<'a>(ev: &'a TriggerEvent, st: &Subtypes) -> Option<&'a Filter> {
    let (ev, batch, ..) = peel_event(ev).ok()?;
    event_parts(ev, batch, st).ok().map(|(.., f)| f)
}

/// Whether a row on `on` marks a group (CR 603.12, 603.2): `REFLEX` carries the
/// first trigger's one event object, which that row marks as its group when its
/// reflexive trigger reads it; the reflexive row itself (`row`) marks none.
/// Refuses a read of an event with no single object. A target filter that totals over the group (CR 603.2c) or
/// reads its object marks the
/// row too, for the stack object carries the group that is read from: it
/// needs a batch of objects, and a held or reflexive row has none.
fn reflex_marks(
    (ev, body, targets): (&TriggerEvent, &Body, &[gx_prog::spell::Target]),
    (on, batch, held, row): (&On, bool, bool, bool),
) -> Result<bool, Refusal> {
    let reads = routine::reflexive::reads_event_group(&body.effects);
    if reads && !(routine::carries_group(on) && !batch && dmgtrig_groups(ev, batch)) {
        return Err("engine:event group without a batch of objects".into());
    }
    let sum = targets
        .iter()
        .any(|t| t.filter.reads_group_sum() || t.filter.reads_event_object());
    if sum
        && body.carries == gx_ir::effect::Carries::Nothing
        && (held || row || !(routine::carries_group(on) && dmgtrig_groups(ev, batch)))
    {
        return Err("engine:event group without a batch of objects".into());
    }
    // CR 603.7: a held row's stack object keeps no amount for a target to read; a reflexive one
    // keeps the amount it was put with (CR 603.12).
    if held && targets.iter().any(|t| t.filter.reads_event_amount()) {
        return Err("engine:filter number".into());
    }
    Ok(reads || sum)
}

/// Whether a damage row reads a group of one object; a batch of damage or damage
/// grouped by its sources has none built. True for every other event.
fn dmgtrig_groups(ev: &TriggerEvent, batch: bool) -> bool {
    !matches!(ev, TriggerEvent::Damage(x) if batch || !crate::dmgtrig::groups(x))
}

/// The refusals for a routine that reads the event's group or subject, given
/// the row's `(on, seat)`.
fn check_event_reads(
    ev: &TriggerEvent,
    c: &routine::Compiled,
    (on, seat): (&On, u8),
    (batch, held, in_place): (bool, bool, bool),
) -> Result<(), Refusal> {
    let damage_groups = dmgtrig_groups(ev, batch);
    // CR 303.4, 603.2: a step row about the enchanted object's controller names
    // that object, "that creature" (`gx-core::trigger::subject::step_host`).
    let host_step = seat == seat::HOST_CONTROLLER && !batch;
    if c.reads_group && !((routine::carries_group(on) && damage_groups) || host_step || held) {
        return Err("engine:event group without a batch of objects".into());
    }
    // Every event kind a trigger row listens for names a player (its seat, or
    // the controller of the object it is about, CR 603.2, 603.10a); a batch
    // row does not: one row fires once for the whole batch (CR 603.2c).
    // An attack row's batch is one declaration by one player (CR 508.1, 508.3a):
    // the attacker's controller rides in the first member's subject
    // (`gx-core::trigger::player::subject_byte`), so "that player" is that seat.
    let one_declarer = matches!(
        ev,
        TriggerEvent::AttacksDefender { .. } | TriggerEvent::AttacksEnchanted { .. }
    );
    if c.reads_event_subject && batch && !one_declarer {
        return Err("engine:event subject on a batch trigger".into());
    }
    // CR 614.6: the text in place of an object's event names that object.
    let names = in_place || !(batch || held) && names_another(ev);
    if gx_prog::spell::names_other(&c.ops) && !names {
        return Err("engine:event's other object of this trigger".into());
    }
    Ok(())
}

/// Whether each event of `ev` has one object beside the one the row is about (CR 603.2): the same events as
/// `gx-core::trigger::group::event_other`'s.
fn names_another(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::Damage(d) => d.per == gx_ir::dmgtrig::Per::SourceRecipient,
        TriggerEvent::BecomesTarget { .. }
        | TriggerEvent::PlayerBecomesTarget { .. }
        | TriggerEvent::Activated { .. }
        | TriggerEvent::BecomesAttached { .. }
        | TriggerEvent::BecomesUnattached(_)
        | TriggerEvent::ActsOn { .. }
        | TriggerEvent::Exploits(_) => true,
        _ => false,
    }
}

/// The `this` bits of an event row: batch, group read, and the event kind's own (CR 603.2).
fn event_bits(ev: &TriggerEvent, batch: bool, nth: Option<u8>, group: bool, st: &Subtypes) -> u8 {
    let flags = (u8::from(batch) * this::BATCH) | (u8::from(group) * this::GROUP);
    flags
        | match ev {
            TriggerEvent::ZoneChange {
                from: Some(_),
                to: gx_ir::filter::Zone::Battlefield,
                ..
            } => this::FROM_ZONE,
            _ if library::excepts(ev) || library::entered_froms(ev) => this::FROM_ZONE,
            TriggerEvent::CastGiven { .. } => this::SPELL_SOURCE,
            TriggerEvent::Damage(x) => crate::dmgtrig::this_bits(x),
            TriggerEvent::Discarded { .. } | TriggerEvent::Mills { .. } => {
                crate::discard::this_bits(ev)
            }
            TriggerEvent::CountersPut { .. } | TriggerEvent::EachCounterPut { .. } => {
                counters::put_bits(ev, batch || group, nth, st)
            }
            TriggerEvent::LastCounterRemoved { .. } => counters::last_bits(nth),
            // Checked by `event_parts`, which refuses a kind with no code.
            TriggerEvent::CountersRemoved { counter, each, .. } => {
                counters::removal_bits(*counter, *each, nth).unwrap_or(0)
            }
            _ => 0,
        }
}

/// Extra `this` bits determined from the trigger body (`gives_cascade` and `haunt_resolve`).
fn body_bits(ev: &TriggerEvent, body: &Body) -> u8 {
    gives_cascade(ev, body) | haunt_resolve(ev, body)
}

/// The mark of a Haunt instant/sorcery resolution trigger (CR 702.55a): a
/// `ZoneChange { from: Some(Stack), to: Graveyard }` whose body creates a
/// `Waits::Haunt` delayed trigger.
fn haunt_resolve(ev: &TriggerEvent, body: &Body) -> u8 {
    let stack_to_gy = matches!(
        ev,
        TriggerEvent::ZoneChange {
            from: Some(gx_ir::filter::Zone::Stack),
            to: gx_ir::filter::Zone::Graveyard,
            ..
        }
    );
    let is_haunt = body.effects.iter().any(|e| {
        matches!(
            e,
            Effect::DelayedTrigger(d) if d.waits == Some(gx_ir::ability::Waits::Haunt)
        )
    });
    u8::from(stack_to_gy && is_haunt) * this::HAUNT_RESOLVE
}

/// The mark of a row that gives cascade to the spells it hears (CR 702.85a): only cascade, of the
/// abilities given to a spell as it is cast, reveals until a card that it may cast.
fn gives_cascade(ev: &TriggerEvent, body: &Body) -> u8 {
    use gx_ir::library::Library;
    let casts = |e: &Effect| {
        matches!(e, Effect::Library(l)
            if matches!(**l, Library::RevealUntilRest { cast_free: Some(_), .. }))
    };
    // A cascade that the spell itself has under a condition (CR 113.6): its face does not say it.
    let asks = |e: &Effect| matches!(e, Effect::Intervening(gx_ir::flow::Cond::OnEvent(_)));
    let gives = match ev {
        TriggerEvent::CastGiven { .. } => true,
        TriggerEvent::Cast { spells, .. } => {
            *spells == Filter::SameObject(ObjRef::Source) && body.effects.first().is_some_and(asks)
        }
        _ => false,
    };
    let gives = gives && body.effects.iter().any(casts);
    u8::from(gives) * this::GIVES_CASCADE
}

/// "Any object", the filter of a row about no object.
static ANY: Filter = Filter::Any;
/// "This object" (CR 109.2), the filter of a row about its own source.
static ME: Filter = Filter::SameObject(gx_ir::filter::ObjRef::Source);

/// The row of a block event: `Blocks`, with the seat bits of [`block_seat`].
fn block_row<'a>(ev: &TriggerEvent, f: &'a Filter) -> (On, u8, &'a Filter) {
    // Wrong compile (rule-wide `BlocksReadAsAttacks`, CR 509.3a): heard on attacks instead.
    let on = if crate::toggle::on("blocks-read-as-attacks") {
        On::Attacks
    } else {
        On::Blocks
    };
    (on, block_seat(ev), f)
}

/// The seat bits of a block row: "becomes blocked by" reads the attacker (CR 509.3d);
/// a body naming the attacker reads it as the subject (CR 509.3a).
fn block_seat(ev: &TriggerEvent) -> u8 {
    if matches!(ev, TriggerEvent::BecomesBlockedBy(_)) {
        seat::ATTACKER_SIDE
    } else if matches!(ev, TriggerEvent::BlocksAttacker(_)) {
        seat::ATTACKER_SUBJECT
    } else {
        seat::ANY
    }
}

/// The row of a permanent that phases (CR 603.10b, 702.26a) or becomes tapped or untapped (CR 701.26).
fn turned(ev: &TriggerEvent) -> On {
    match ev {
        TriggerEvent::PhasesOut(_) => On::PhasesOut,
        TriggerEvent::PhasesIn(_) => On::PhasesIn,
        TriggerEvent::BecomesTapped(_) => On::Tapped,
        _ => On::Untapped,
    }
}

/// The row's event, seat relation and object filter for one trigger event
/// (CR 603.2), batch and per-turn wrappers already taken off; `batch`: there was a batch.
pub(super) fn event_parts<'a>(
    ev: &'a TriggerEvent,
    batch: bool,
    st: &Subtypes,
) -> Result<(On, u8, &'a Filter), Refusal> {
    use TriggerEvent as T;
    Ok(match ev {
        T::ZoneChange { from, to, objects } => {
            (zone_change(*from, *to, objects)?, seat::ANY, objects)
        }
        T::Leaves(f) => (On::Leave, seat::ANY, f),
        T::LeavesAlive(f) => (On::LeaveAlive, seat::ANY, f),
        T::Step { step, players } => (On::Step(step_id(*step)), step_seat_of(players)?, &ANY),
        // CR 506.5: the plain attack row; `atkwith::cond` adds the alone test.
        T::Attacks(f) | T::AttacksAlone(f, _) => (On::Attacks, seat::ANY, f),
        T::Blocks(f) | T::BecomesBlockedBy(f) | T::BlocksAttacker(f) => block_row(ev, f),
        // CR 509.3c: the declaration's `Act` per attacker; `blocked::cond`.
        T::BecomesBlocked(f) => (On::BlockersDeclared, seat::ANY, f),
        // CR 508.3f, 509.3g: the declaration's row for an attacker with no blocker.
        T::AttacksUnblocked(f) => (unblocked(), seat::ANY, f),
        T::CastTargeting { .. } | T::CastTargetingOnly { .. } => targeting::parts(ev)?,
        T::TurnedFaceUp(_) | T::TurnsFaceUp { .. } | T::BecomesPlotted(_) => targeting::parts(ev)?,
        // CR 603.10b, 702.26a, 702.26c: the phasing permanent is the event's subject.
        T::BecomesTapped(f) | T::BecomesUntapped(f) | T::PhasesOut(f) | T::PhasesIn(f) => {
            (turned(ev), seat::ANY, f)
        }
        T::Taps { players, objects } => (On::Tapped, seat_of(players)?, objects),
        T::Cast { players, spells } | T::CastGiven { players, spells } => {
            (On::Cast, seat_of(players)?, spells)
        }
        // CR 707.10: the copy's controller, tested on the copy on the stack.
        T::Copies { players, spells } => (On::CopiesSpell, seat_of(players)?, spells),
        // CR 701.6a, 603.10e: the spell's caster, tested as it was on the stack.
        T::Countered { players, spells } => (On::Countered, seat_of(players)?, spells),
        T::Draws(p) => (On::Draw, player_event_seat_of(p)?, &ANY),
        T::GainsLife(p) => (On::GainLife, player_event_seat_of(p)?, &ANY),
        T::LosesLife(p) => (On::LoseLife, player_event_seat_of(p)?, &ANY),
        // CR 603.9, 603.10f: the loser's seat is the row's seat relation.
        T::PlayerLoses(p) => (On::PlayerLoses, lost_seat_of(p)?, &ANY),
        T::BecomesAttached { .. } | T::BecomesUnattached(_) | T::ActsOn { .. } => pair_parts(ev)?,
        T::BecomesRenowned(_) | T::Evolves(_) | T::BecomesMonstrous(_) => became(ev)?,
        T::Visited(_) | T::Stickered { .. } | T::Mutates(_) | T::BecomesSaddled(_) => became(ev)?,
        T::Connives(_) | T::ExertedAsAttacks | T::Exerts { .. } | T::Fights(_) => act_parts(ev)?,
        T::Crewed(_) | T::Scries(_) | T::Surveils(_) | T::Explores(_) | T::Exploits(_) => {
            keyword_parts(ev)?
        }
        // CR 701.21a, 603.10a: the sacrificer is the object's controller, as it
        // last existed.
        T::Sacrifices { players, objects } => (On::Sacrifice, seat_of(players)?, objects),
        // CR 305.1: the player is the seat of the land's move.
        T::PlaysLand { .. } => plays_land(ev)?,
        T::CreatesToken { players, objects } => (On::CreatesToken, seat_of(players)?, objects),
        // CR 603.10a, 404.1: the graveyard's owner is the row's seat relation;
        // the card is tested as it was in the graveyard.
        T::LeavesGraveyard { players, objects } => (On::LeaveGraveyard, seat_of(players)?, objects),
        T::BecomesTarget { .. } | T::PlayerBecomesTarget { .. } | T::Activated { .. } => {
            targeting::parts(ev)?
        }
        // CR 700.14: the spender is the `Act` row's seat; no object.
        T::Expends { players, n } => (On::Expend(*n), seat_of(players)?, &ANY),
        T::CommitsCrime(_) | T::Does(..) | T::FacesDilemma(_) | T::GetsEnergy(_) => {
            player_parts(ev)?
        }
        T::Room { .. } | T::OpeningHand { .. } => (inert(ev), seat::ANY, &ANY),
        T::Damage(x) => crate::dmgtrig::row(x)?,
        // CR 701.9a, 702.29c, 701.17a: who discards or mills is the row's seat relation.
        T::Discards(_) | T::Discarded { .. } | T::Mills { .. } => crate::discard::row(ev, seat_of)?,
        // CR 603.2, 122.1, 122.6: put, or the last or any of a kind removed.
        T::CountersPut { .. }
        | T::EachCounterPut { .. }
        | T::NthCounterPut { .. }
        | T::LastCounterRemoved { .. }
        | T::CountersRemoved { .. } => counters::parts(ev, batch, st)?,
        // CR 717.2a: the level is the row's `trigger_min` (`class::compile_class` checks it).
        T::ClassLevel { objects, .. } => (On::ClassLevel, seat::ANY, objects),
        // CR 732.1: any seat's game changes it; the row reads no object.
        T::DayNightChanges => (On::DayNightChanges, seat::ANY, &ANY),
        T::ControlChange { from, to, objects } => control_parts(from, to, objects)?,
        // CR 603.8: no event; `statetrig::row` makes the row's condition.
        T::State(_) => (On::State, seat::ANY, &ANY),
        // CR 106.12a, 605.1b: an `On::Tapped` carrier read as a mana
        // ability's tap by `this::FOR_MANA`; the seat is who must tap it.
        T::TappedForMana { by, objects, .. } => (On::Tapped, seat_of(by)?, objects),
        T::Batch(_) | T::PairOther(..) | T::OnceEachTurn(..) | T::OnceEver(..) => {
            return Err(no_row(ev));
        }
        T::NthEachTurn(..) | T::FromNthEachTurn(..) | T::NthOfTurn(..) => {
            return Err("engine:nested nth".into());
        }
        // CR 715.2b: a chapter ability is about its own Saga.
        T::Chapter(_) => (On::Chapter, seat::ANY, &ME),
        // CR 701.27f: "whenever this transforms" is about the transformed object.
        T::Transforms(f) => (On::Transforms, seat::ANY, f),
        // CR 709.5h: the door is the half that holds the ability; the engine
        // pends the half's row when its door opens (`gx-core::trigger::door`).
        T::UnlocksThisDoor => (On::Unlock, seat::ANY, &ME),
        // CR 709.5i: only the Room's own "fully unlock this Room" is pended; one
        // that hears another Room becoming fully unlocked is not built.
        T::FullyUnlocks(Filter::SameObject(gx_ir::filter::ObjRef::Source)) => {
            (On::FullyUnlock, seat::ANY, &ME)
        }
        // CR 709.5i: another Room becoming fully unlocked is the `Act` the engine
        // observes (`gx-core::trigger::door`); the filter names the Room.
        T::FullyUnlocks(f) => (On::FullyUnlock, seat::ANY, f),
        T::AttacksDefender { .. }
        | T::AttacksPlayer { .. }
        | T::AttacksEachDefender { .. }
        | T::AttacksEnchantedPlayer { .. }
        | T::AttacksEnchanted { .. }
        | T::AttacksWith { .. }
        | T::AttacksWhole { .. }
        | T::AttacksTogether { .. } => attack_parts(ev)?,
    })
}

/// The row of what a player does: the player is the event's seat, and it names no object (CR 603.2).
fn player_parts(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    let (on, p) = match ev {
        // CR 700.13: the criminal.
        TriggerEvent::CommitsCrime(p) => (On::CommitsCrime, p),
        TriggerEvent::Does(deed, p) => (deed_on(*deed), p),
        // CR 700.17: the chooser.
        TriggerEvent::FacesDilemma(p) => (On::Dilemma, p),
        // CR 107.14: the seat that gets the energy.
        TriggerEvent::GetsEnergy(p) => (On::GetsEnergy, p),
        _ => unreachable!(),
    };
    Ok((on, seat_of(p)?, &ANY))
}

/// The row of what one permanent becomes or does, the event's subject (CR 701.37a, 702.112b, 702.100b).
fn became(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    use gx_prog::spell::{acts_on, designated};
    let (on, f) = match ev {
        TriggerEvent::BecomesRenowned(f) => (On::Designated(designated::RENOWNED), f),
        TriggerEvent::BecomesSaddled(f) => (On::Designated(designated::SADDLED), f),
        TriggerEvent::Evolves(f) => (On::ObjectActs(acts_on::EVOLVED), f),
        // CR 702.159a: its visit ability, or one that hears a visit.
        TriggerEvent::Visited(f) => (On::ObjectActs(acts_on::VISITED), f),
        // CR 123.3: one act of any sticker, and one of its kind.
        TriggerEvent::Stickered { kind, on } => {
            let act = match kind {
                None => acts_on::STICKERED,
                Some(StickerKind::Name) => acts_on::NAME_STICKERED,
                Some(StickerKind::Art) => acts_on::ART_STICKERED,
                Some(StickerKind::Ability) => acts_on::ABILITY_STICKERED,
            };
            (On::ObjectActs(act), on)
        }
        TriggerEvent::BecomesMonstrous(f) => (On::BecomesMonstrous, f),
        // CR 702.140d: about the creature a spell merged with.
        TriggerEvent::Mutates(f) => (On::Mutates, f),
        _ => unreachable!(),
    };
    Ok((on, seat::ANY, f))
}

/// The row of an event between two objects, about the first (CR 701.3a, 701.3d, 702.122b).
fn pair_parts(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    let (on, objects) = match ev {
        TriggerEvent::BecomesAttached { objects, .. } => (On::Attached, objects),
        TriggerEvent::BecomesUnattached(f) => (On::Unattached, f),
        TriggerEvent::ActsOn { deed, objects, .. } => (acts_on(*deed), objects),
        _ => unreachable!(),
    };
    Ok((on, seat::ANY, objects))
}

/// The event of an attacker with no blocker, or, wrong by its toggle, of an attacker.
fn unblocked() -> On {
    if crate::toggle::on("attacks-unblocked-as-attack") {
        return On::Attacks;
    }
    On::Unblocked
}

/// The row of a land that `players` play out of `from`: the player is the seat of the land's move (CR 305.1).
fn plays_land(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    use gx_ir::ability::PlayedFrom as F;
    use gx_prog::static_cond::zone_bit;
    let TriggerEvent::PlaysLand {
        players,
        objects,
        from,
    } = ev
    else {
        unreachable!()
    };
    let on = match from {
        F::Anywhere => On::PlaysLand,
        F::Exile => On::PlaysLandFrom(zone_bit::EXILE),
        F::NotHand => On::PlaysLandFrom(zone_bit::ALL),
    };
    Ok((on, seat_of(players)?, objects))
}

/// The event of a player's deed (CR 603.2).
fn deed_on(deed: PlayerDeed) -> On {
    match deed {
        PlayerDeed::RingTempts => On::RingTempts,
        PlayerDeed::Proliferates => On::Proliferates,
        PlayerDeed::ManifestsDread => On::ManifestDread,
        PlayerDeed::CompletesDungeon => On::CompletesDungeon,
        PlayerDeed::Shuffles => On::Shuffles,
        PlayerDeed::WinsFlip => On::WinsFlip,
        PlayerDeed::RollsADie => On::RollsDie,
        PlayerDeed::BecomesMonarch => On::Designated(gx_prog::spell::designated::MONARCH),
        _ => crate::routine::acts::kind_of(deed).map_or(On::Room, On::Acts),
    }
}

/// The kind of an inert row: no event is heard for it.
fn inert(ev: &TriggerEvent) -> On {
    match ev {
        // CR 103.6: the engine offers it as the mulligans end.
        TriggerEvent::OpeningHand { reveal } => On::OpeningHand(u8::from(*reveal)),
        // CR 309.4: the engine pends a room's ability itself.
        _ => On::Room,
    }
}

/// The refusal of an event that is no row of its own: a wrapper inside another, or one the layout
/// lanes build (seam 12-04, SEAM-LAY-1).
fn no_row(ev: &TriggerEvent) -> Refusal {
    match ev {
        TriggerEvent::Batch(_) | TriggerEvent::PairOther(..) => {
            "engine:nested batch trigger".into()
        }
        TriggerEvent::OnceEachTurn(..) => "engine:nested once each turn".into(),
        // The card's own trigger takes it off its event (`abilities`): a given or delayed one has no such limit.
        TriggerEvent::OnceEver(..) => "engine:triggers only once, not printed".into(),
        _ => pending::trigger(ev),
    }
}

/// The tallies the conditions `rows` of a trigger read, and those its event needs.
/// CR 700.14, 700.17: an expend trigger needs the mana tally counted, to its
/// threshold; a dilemma trigger needs the dilemmas counted.
fn tally_rows<'a>(
    on: On,
    rows: impl Iterator<Item = &'a gx_prog::spell::Cond>,
    tally: &mut gx_prog::spell::tally::Clamp,
) {
    rows.for_each(|c| tally.row(c));
    match on {
        On::Expend(n) => tally.compares(gx_prog::spell::tally::CAST_MANA, i32::from(n)),
        // CR 700.17: the dilemma is counted and heard only when the tally is read.
        On::Dilemma if !crate::toggle::on("dilemma-cap-forgotten") => {
            tally.compares(gx_prog::spell::tally::DILEMMAS, 0)
        }
        _ => {}
    }
}

/// The row of an attack trigger with a player condition (CR 508.3a, 508.1b).
fn attack_parts(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    use TriggerEvent as T;
    Ok(match ev {
        // CR 508.3a: the defender bits say whom the creature must attack;
        // `gx-core::trigger::attack` tests them against the event's target.
        T::AttacksDefender { attackers, walkers } => (
            On::Attacks,
            seat::DEFENDER | if *walkers { seat::WALKERS } else { 0 },
            attackers,
        ),
        // CR 508.1a, 508.3a: the attacker's controller is the attacking
        // player; `atkwith::cond` counts the declaration.
        // CR 508.3b: no seat relation; the attackers' own filter says whose
        // creatures count, and `atkwith::cond` counts them per player.
        T::AttacksPlayer { attackers, .. } => (On::Attacks, seat::ANY, attackers),
        // CR 508.3a, 508.3b: the defender bits say whose seat or planeswalker
        // the row hears; `atkwith::cond` counts the attackers of that defender.
        T::AttacksEachDefender {
            attackers,
            players,
            walkers,
            ..
        } => (
            On::Attacks,
            super::atkwith::defenders(players)? | if *walkers { seat::WALKERS } else { 0 },
            attackers,
        ),
        // CR 508.3b, 303.4, 701.3a: only the seat the source is attached to is
        // the defender; `gx-core::trigger::attack` reads the attachment.
        // CR 508.3a, 303.4, 701.3a: one row per attacking creature, heard when
        // its defender is the seat the source is attached to.
        T::AttacksEnchanted { attackers } => (On::Attacks, seat::ENCHANTED_DEFENDER, attackers),
        T::AttacksEnchantedPlayer { attackers, .. } => {
            (On::Attacks, seat::ENCHANTED_DEFENDER, attackers)
        }
        T::AttacksWith {
            players, attackers, ..
        } => (
            On::Attacks,
            if crate::toggle::on("attacks-with-ignores-player") {
                seat::ANY
            } else {
                seat_of(players)?
            },
            attackers,
        ),
        // The source's own attack; `atkwith::cond` counts the declaration.
        T::AttacksTogether { this, .. } => (On::Attacks, seat::ANY, this),
        T::AttacksWhole { attackers, .. } => (On::Attacks, seat::ANY, attackers),
        _ => unreachable!(),
    })
}

/// The event of a creature's `deed` to another object.
fn acts_on(deed: gx_ir::ability::ObjectDeed) -> On {
    use gx_ir::ability::ObjectDeed as D;
    use gx_prog::spell::acts_on as id;
    On::ObjectActs(match deed {
        D::Crews => id::CREWS,
        D::Saddles => id::SADDLES,
        D::Enlists => id::ENLISTS,
        D::RevealsDrawn => id::REVEALS_DRAWN,
        D::LendsPlay => id::PERMISSION_USED,
    })
}

/// The row of an `Act`-event trigger: the conniving permanent is the event's
/// subject (CR 701.50f); exert (CR 701.43, 701.43d) and its linked trigger
/// (CR 607.2h).
fn act_parts(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    match ev {
        TriggerEvent::Connives(f) => Ok((On::Connives, seat::ANY, f)),
        // CR 701.14a: the fighting creature is the event's subject.
        TriggerEvent::Fights(f) => Ok((On::Fights, seat::ANY, f)),
        TriggerEvent::ExertedAsAttacks => Ok((On::ExertAttack, seat::ANY, &ME)),
        TriggerEvent::Exerts { players, objects } => Ok((On::Exerts, seat_of(players)?, objects)),
        _ => unreachable!(),
    }
}

/// The row of a keyword action's `Act` trigger: the crewed Vehicle is the
/// event's subject (CR 702.122e); the scrying or surveiling player is the row's
/// seat, with no object, heard even when the library was empty (CR 701.22d,
/// 701.25d); the exploring permanent is the event's subject, also when it could
/// reveal nothing or has left (CR 701.44b, 701.44c).
fn keyword_parts(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    match ev {
        TriggerEvent::Crewed(f) => Ok((On::Crewed, seat::ANY, f)),
        TriggerEvent::Scries(p) => Ok((On::Scries, seat_of(p)?, &ANY)),
        TriggerEvent::Surveils(p) => Ok((On::Surveils, seat_of(p)?, &ANY)),
        TriggerEvent::Explores(f) => Ok((On::Explores, seat::ANY, f)),
        // CR 702.110b: the creature with exploit is the event's subject.
        TriggerEvent::Exploits(f) => Ok((On::Exploits, seat::ANY, f)),
        _ => unreachable!(),
    }
}

/// CR 603.10d: `On::ControlChange` row with packed `from`/`to` seat relations.
fn control_parts<'a>(
    from: &gx_ir::filter::PlayerSet,
    to: &gx_ir::filter::PlayerSet,
    objects: &'a Filter,
) -> Result<(On, u8, &'a Filter), Refusal> {
    let s = seat::control(seat_of(from)?, seat_of(to)?);
    Ok((On::ControlChange, s, objects))
}

/// CR 603.10a, 700.9, 122.1: a damage row reads its subject as it is or by last
/// known information, which keeps neither its counters nor the attachment chain
/// of a departed one: opening the trigger site to both must not let the row
/// answer no. A row on the recipient, and a combat-damage row on its source, read both live.
///
/// No row's subject is tested against the colours of a set of permanents (CR 105.2): the
/// engine does not read the set there, so the test would never hold.
fn worn_subject(filter: &gx_prog::filter::Filter, ev: &TriggerEvent) -> Result<(), Refusal> {
    if filter.common_colour_set().is_some() {
        return Err("engine:shared colour of a trigger subject".into());
    }
    let TriggerEvent::Damage(x) = ev else {
        return Ok(());
    };
    if filter.reads_worn() && !live_subject(x) {
        return Err("engine:attachment state of a gone object".into());
    }
    if filter.reads_family() || filter.reads_abilities_now() {
        return Err("engine:keyword family of a gone object".into());
    }
    if filter.reads_base_size() && !live_subject(x) {
        return Err("engine:base size of a gone object".into());
    }
    // "Modified" counts counters as part of the attachment test (CR 700.9).
    if filter.reads_counters() && !live_subject(x) {
        return Err("engine:counter filter site".into());
    }
    Ok(())
}

/// What the filter over the row's subject may ask of it beside its characteristics (CR 603.10a, 702.33d).
fn subject_state(
    filter: &gx_prog::filter::Filter,
    on: On,
    ev: &TriggerEvent,
) -> Result<(), Refusal> {
    worn_subject(filter, ev)?;
    goaded_subject(filter, on, ev)?;
    // CR 603.10a, 608.2h: an object that is gone keeps no chain of what effects gave it, neither its
    // abilities nor a base size: only a row whose event leaves its subject where it is may ask.
    let stays =
        matches!(on, On::Enter | On::Attacks | On::Cast) || matches!(ev, TriggerEvent::Damage(_));
    if (filter.reads_abilities_now() || filter.reads_base_size()) && !stays {
        return Err("engine:given abilities or base size of a trigger subject".into());
    }
    // CR 201.2a, 205.3m: read where the event's object still is one of the game, and is seen.
    let compares = filter.reads_source_ref() || filter.shared_sets().next().is_some();
    if compares && !matches!(on, On::Enter | On::Cast | On::PlaysLand) {
        return Err("engine:trigger subject shares with".into());
    }
    // CR 508.4: a creature joins the attack one row after it entered; any other way to ask it is refused.
    if on == On::Enter && library::asks_attacking(filter) {
        return Err("engine:attacking as it enters".into());
    }
    // CR 506.5, 603.10a: asked of an object that leaves, while all of the event's are in combat.
    if filter.reads_alone() && !matches!(on, On::Die | On::Leave) {
        return Err(filter::ALONE_SITE.into());
    }
    if filter.reads_paid_option() && on != On::Cast {
        return Err(filter::KICKED_SITE.into());
    }
    // CR 603.2, 601.2i: the targets of the spell itself, chosen as it is cast.
    if filter.reads_targets_of_stack() && on != On::Cast {
        return Err(filter::TARGETS_SITE.into());
    }
    Ok(())
}

/// CR 701.15b, 603.10a: "is goaded" is worked out for a creature on the battlefield, so
/// only an attacker and the source of combat damage are asked. Last known information
/// does not keep it: a row about an object that may have left refuses.
fn goaded_subject(
    filter: &gx_prog::filter::Filter,
    on: On,
    ev: &TriggerEvent,
) -> Result<(), Refusal> {
    let live = on == On::Attacks || matches!(ev, TriggerEvent::Damage(x) if live_source(x));
    if filter.reads_goaded() && !live {
        return Err("engine:goaded state of a gone object".into());
    }
    Ok(())
}

/// CR 506.4, 510.1, 510.2, 704.3: combat damage is dealt by a creature on the
/// battlefield and in combat, and the row is matched as the batch is dealt, before
/// state-based actions remove anything; a row that tests the source reads its
/// attachments and counters live. Damage that is not combat damage, and a row
/// that tests the recipient, are not read that way.
fn live_source(x: &gx_ir::dmgtrig::DamageEvent) -> bool {
    x.kind == gx_ir::dmgtrig::DamageKind::Combat
        && x.subject == gx_ir::dmgtrig::Subject::Source
        && crate::dmgtrig::row(x)
            .is_ok_and(|(_, seat, _)| seat & crate::dmgtrig::bits::ON_RECIPIENT == 0)
}

/// CR 120.1, 603.2, 704.3: damage is dealt to an object that is still on the
/// battlefield, and the row is matched as the batch is dealt, before state-based
/// actions: a row that tests the recipient reads it live, whatever dealt the damage.
fn live_subject(x: &gx_ir::dmgtrig::DamageEvent) -> bool {
    let on_recipient = crate::dmgtrig::row(x)
        .is_ok_and(|(_, seat, _)| seat & crate::dmgtrig::bits::ON_RECIPIENT != 0);
    on_recipient || live_source(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_ir::dmgtrig::{DamageEvent, DamageKind, Per, Recipients, Subject};
    use gx_ir::filter::CardType;

    fn damage() -> TriggerEvent {
        TriggerEvent::Damage(Box::new(DamageEvent {
            sources: Filter::Any,
            recipients: Recipients::Either,
            kind: DamageKind::Combat,
            subject: Subject::Source,
            per: Per::SourceRecipient,
        }))
    }

    /// A damage row's subject may be a departed object read by last-known
    /// information, which keeps neither counters nor attachments: a filter that
    /// reads either refuses by name (CR 603.10a, 122.1, 700.9), a plain one does not.
    #[test]
    fn a_damage_row_refuses_counters_and_attachment_state() {
        let st = Subtypes::default();
        let site = |f: &Filter| {
            filter::compile_with(f, Site::TriggerSubject, &st, filter::fills::TRIGGER)
                .expect("the trigger site opens both")
        };
        let creature = Filter::Type(CardType::Creature);
        let counted = Filter::Counters {
            kind: gx_ir::effect::Counter::Wish,
            cmp: gx_ir::value::Cmp::Ge,
            value: gx_ir::value::Value::Fixed(1),
        };
        let worn = Filter::AllOf(vec![creature.clone(), Filter::Modified]);
        assert_eq!(worn_subject(&site(&creature), &damage()), Ok(()));
        // Combat damage tested on its source: read live (CR 510.2, 704.3).
        assert_eq!(worn_subject(&site(&worn), &damage()), Ok(()));
        // CR 105.2: the colours of a set of permanents are read for no trigger row.
        let shared = Filter::SharesColourAmong(gx_ir::filter::ColourAmong::YourCreatures);
        assert_eq!(
            worn_subject(&site(&shared), &damage()),
            Err("engine:shared colour of a trigger subject".to_owned())
        );
        let refused = Err("engine:attachment state of a gone object".to_owned());
        let mut noncombat = damage();
        if let TriggerEvent::Damage(n) = &mut noncombat {
            n.kind = DamageKind::Any;
        }
        assert_eq!(worn_subject(&site(&worn), &noncombat), refused);
        let mut on_recipient = damage();
        if let TriggerEvent::Damage(r) = &mut on_recipient {
            r.recipients = Recipients::Objects(creature.clone());
        }
        // The damaged object is there as the damage is dealt (CR 120.1, 704.3).
        assert_eq!(worn_subject(&site(&worn), &on_recipient), Ok(()));
        // Counters of a combat damage source are read live too (CR 122.1).
        assert_eq!(worn_subject(&site(&counted), &damage()), Ok(()));
        assert_eq!(
            worn_subject(&site(&counted), &noncombat),
            Err("engine:counter filter site".to_owned())
        );
        assert_eq!(worn_subject(&site(&counted), &on_recipient), Ok(()));
        let dies = TriggerEvent::Leaves(Filter::Any);
        assert_eq!(worn_subject(&site(&worn), &dies), Ok(()));
        // CR 208.4b: the base size is asked of an object that is still there.
        let two = Filter::BaseSize(gx_ir::filter::Prop::Power, gx_ir::value::Cmp::Eq, Some(2));
        assert_eq!(worn_subject(&site(&two), &damage()), Ok(()));
        let gone = Err("engine:base size of a gone object".to_owned());
        assert_eq!(worn_subject(&site(&two), &noncombat), gone);
        let refused = |on, ev: &TriggerEvent| subject_state(&site(&two), on, ev).is_err();
        assert!(refused(On::Die, &dies));
        assert!(!refused(On::Attacks, &TriggerEvent::Attacks(Filter::Any)));
    }
}
