//! `gx-compile::layout::abilities`: compiles a face's activated and keyword ability rows and expands
//! its keyword, activated, triggered and static abilities into the [`Row`].

use super::*;

/// What keeps `effects` from being a mana ability's, if anything: a choice
/// made on resolution (CR 605.3b).
fn mana_blocker(effects: &[gx_ir::effect::Effect]) -> Option<&'static str> {
    if has_mana_choice(effects) {
        return Some("engine:may in a mana ability");
    }
    use gx_ir::effect::Effect;
    // "Each player adds" is the controller's own mana first, which a payment reads (`routine::mana::each_player`).
    let shared = |e: &&Effect| matches!(e, Effect::ForEachPlayer(x) if crate::routine::mana::for_each(x).is_some());
    let why = |e: &Effect| match e {
        // The mana potential reads no other mana a loop over the players adds, so the controller's own share of
        // it would not be offered for all it pays for (CR 106.4, 605.3a).
        Effect::AddManaFor(..) => Some("compile:mana for another player in a mana ability"),
        Effect::AddManaPersists(..) => Some("compile:mana persists in a mana ability"),
        _ => None,
    };
    let read = effects.iter().filter(|e| !shared(e));
    read.flat_map(|e| crate::walk::all(std::slice::from_ref(e)))
        .find_map(why)
}

fn has_mana_choice(effects: &[gx_ir::effect::Effect]) -> bool {
    crate::walk::all(effects).iter().any(|e| {
        matches!(
            e,
            gx_ir::effect::Effect::May(_)
                | gx_ir::effect::Effect::MayBy(..)
                | gx_ir::effect::Effect::MayOnceEachTurn(_)
                | gx_ir::effect::Effect::ChooseOne(_)
                | gx_ir::effect::Effect::MayElse(_)
                | gx_ir::effect::Effect::MayCast(_)
                | gx_ir::effect::Effect::MayByElse(..)
                | gx_ir::effect::Effect::ChooseAmong(_)
                | gx_ir::effect::Effect::ChooseSubset(_)
                | gx_ir::effect::Effect::ChooseAmongBy(..)
                | gx_ir::effect::Effect::ChooseCreatureType(_)
                | gx_ir::effect::Effect::ChooseCardName(..)
                | gx_ir::effect::Effect::Secret(_)
        )
    })
}

/// The use limits of an activated ability (CR 602.5b): once each turn and once
/// ever join `legs`, beside a most uses each turn its condition made. The
/// `once-per-turn-dropped` wrong compile drops every one of them, a most uses
/// that is a count (`spell_legs::MAX_PER_COUNT`) included, as the scenario
/// language's `OncePerTurnDropped` drops its limit words
/// (`gx-scenario::run::engine::program::words::cost_legs`).
fn use_limits(limits: &gx_ir::ability::Limits, legs: &mut Vec<spell::Leg>) {
    if crate::toggle::on("once-per-turn-dropped") {
        legs.retain(|l| l.kind != gx_prog::spell_legs::MAX_PER_TURN);
        return;
    }
    let once = |kind| spell::Leg {
        kind,
        n: 1,
        filter: gx_prog::filter::Filter::ANY,
    };
    if limits.once_each_turn {
        legs.push(once(spell::leg::ONCE_PER_TURN));
    }
    if limits.once {
        legs.push(once(gx_prog::spell_legs::ONCE_EVER));
    }
}

/// An ability whose text asks how often it was activated this turn (CR 602.2) counts its uses as
/// they are paid. One that is limited to a number each turn keeps another record: refused.
fn count_uses(
    ops: &[gx_prog::op::d02_ir_program_filters::Op],
    legs: &mut Vec<spell::Leg>,
) -> Result<(), Refusal> {
    use gx_prog::spell_legs::{COUNT_ONLY, MAX_PER_COUNT, MAX_PER_TURN};
    if !gx_prog::spell::names_activations(ops) {
        return Ok(());
    }
    if legs.iter().any(|l| l.kind == MAX_PER_TURN) {
        return Err("engine:activations of a limited ability".into());
    }
    legs.push(spell::Leg {
        kind: MAX_PER_TURN,
        n: MAX_PER_COUNT | COUNT_ONLY,
        filter: gx_prog::filter::Filter::ANY,
    });
    Ok(())
}

pub(crate) fn ability_row(
    cost: &gx_ir::cost::Cost,
    limits: &gx_ir::ability::Limits,
    body: &Body,
    st: &Subtypes,
    identity: u8,
) -> Result<AbilityRow, Refusal> {
    let (mut p, mut tap): (Pips, bool) = ([0; 8], false);
    let zero = CostPart::Mana(gx_ir::cost::ManaCost::default());
    let mut legs = Vec::new();
    for part in &cost.parts {
        match part {
            CostPart::Mana(m) | CostPart::Helped { mana: m, .. } => {
                for (d, s) in p.iter_mut().zip(pips(m)) {
                    *d = d.saturating_add(s);
                }
                parts::announced(m, &mut legs);
                legs.extend(parts::ability_helpers(part)?);
            }
            CostPart::Tap => tap = true,
            CostPart::ManaChange { .. } | CostPart::LeastX(_) | CostPart::XOf(_) => {}
            other => legs.push(parts::leg_among(other, &cost.parts, st)?),
        }
    }
    parts::x_of(cost, &mut legs)?;
    if let Some(cond) = &limits.cond {
        parts::condition(cond, body, &mut legs, st)?;
    }
    use_limits(limits, &mut legs);
    parts::least_x(&cost.parts, &mut legs)?;
    // CR 400.7j: "the sacrificed creature's power" is the leg's own X.
    let paid = paid::mark(cost, body, &mut legs, st)?;
    // CR 601.2h: pay what needs the source before the leg that removes it.
    parts::self_leaving_last(&mut legs);
    if body.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    let (modes, mode_targets, targets, extra_up_to) =
        parts::ability_modal_targets(body, &legs, st)?;
    let picks = super::upto::picks(body, &targets, (modes, false))?;
    let mut c = routine::compile_activated(body, cost, st)?;
    // CR 602.5b, 500.4: the leg of a count of one kind of event reads the ability's watch.
    if let Some(cond) = &limits.cond {
        parts::act_mode::name_watches(cond, &mut legs, &mut c.watches, st)?;
    }
    if usize::from(c.targets) > targets.len() {
        return Err("compile:target register".into());
    }
    if c.x && !paid && !legs.iter().any(parts::has_x) {
        return Err("engine:activated X".into());
    }
    if c.reads_group {
        return Err("engine:event group outside batch trigger".into());
    }
    let library = c.library || crate::toggle::on("mana-ability-on-stack");
    // CR 605.1a: a loyalty ability is never a mana ability, whatever it adds.
    let loyalty = parts::loyalty(cost);
    let mana = spell::mana_bit(!targets.is_empty(), !c.adds.is_empty(), loyalty, library);
    let c = paid::object_read(c, !mana && paid, (&mut legs, cost, body, st))?;
    count_uses(&c.ops, &mut legs)?;
    legs.extend(parts::mana_changes(cost, &c.numbers)?);
    parts::check_mana_limits(&legs, mana, limits)?;
    // A mana ability resolves in its activation, where no choice is posed
    // (`exec::choice::flow_activate`); anything else is not one (CR 605.1a).
    if let (true, Some(why)) = (mana, mana_blocker(&body.effects)) {
        return Err(why.into());
    }
    parts::check_announced(&legs, mana, paid)?;
    parts::check_untap(&legs, tap, mana)?;
    parts::check_counter_pick(&legs, mana)?;
    parts::check_group(&legs, mana)?;
    // A mana ability runs in `Activate` with no set tail (CR 605.3a, 605.3b; D6).
    if mana && c.regs >> 4 != 0 {
        return Err("engine:set in a mana ability".into());
    }
    parts::check_mana_counts(mana, &c)?;
    let mut tally = c.tally;
    compared(&legs, &mut tally);
    Ok(AbilityRow {
        cost: p,
        tap,
        mana,
        ops: c.ops,
        adds: c.adds,
        words: c.words,
        regs: c.regs.max(targets.len() as u8).max(1),
        targets,
        sorcery: limits.sorcery,
        any_player: limits.any_player,
        zero_mana: cost.parts.contains(&zero),
        sort: limits.sort.map_or(0, super::targeting::ability_sort),
        counts: upto::ability_counts(body, &legs)?,
        run_word: crate::routine::ability_run_index(body)?,
        picks,
        totals: upto::totals(body)?,
        count_read: c.count_read,
        divide: upto::divide(body)?,
        legs,
        identity,
        up_to: upto::mask(&body.targets) | extra_up_to,
        modes,
        mode_targets,
        mode_history: routine::m1p::fight::mode_history(body)?,
        tally: Box::new(tally),
        created: crate::replace::finish_ability(c.created, mana)?,
        created_filters: c.created_filters,
        created_bodies: c.created_bodies,
        permits: c.permits,
        copy_excepts: c.copy_excepts,
        copy_names: c.copy_names,
        watches: c.watches,
        ..AbilityRow::default()
    })
}

/// CR 602.5b, 500.4: an activation condition that compares a this-turn tally with a constant reads it like
/// a row does (CR 104.4b, 733.4).
fn compared(legs: &[spell::Leg], tally: &mut gx_prog::spell::tally::Clamp) {
    for l in legs {
        for (id, _, n) in gx_prog::spell::tally::asked(l) {
            tally.compares(id, i32::from(n));
        }
    }
}

/// Row-aligned token and effect tables for `row.triggers`.
struct TrigTables {
    tok: std::vec::IntoIter<Vec<crate::tokens::Face>>,
    eff: std::vec::IntoIter<crate::effects::Table>,
    tt: Vec<Vec<crate::tokens::Face>>,
    et: Vec<crate::effects::Table>,
    /// The last "only once each turn" action's ability: its face index, its
    /// mark index and its body, so the next ability that is the same body
    /// right after it (one event of an "or" trigger, CR 603.2c) shares the
    /// limit (CR 603.2h).
    last_once: Option<(usize, u8, Body)>,
    /// The last trigger with a once-each-turn limit on its event: its face
    /// index and body, so the next one that is the same body right after it
    /// (one event of an "or" trigger) has the same limit (CR 603.2h).
    last_limit: Option<(usize, Body)>,
}

impl TrigTables {
    fn take(row: &mut Row) -> Self {
        Self {
            tok: core::mem::take(&mut row.tokens.triggers).into_iter(),
            eff: core::mem::take(&mut row.effects.triggers).into_iter(),
            tt: Vec::new(),
            et: Vec::new(),
            last_once: None,
            last_limit: None,
        }
    }
    fn pad(&mut self, len: usize) {
        self.tt.resize(len, Vec::new());
        self.et.resize(len, crate::effects::Table::new());
    }
    fn push_triggered(
        &mut self,
        event: &gx_ir::ability::TriggerEvent,
        body: &Body,
        st: &Subtypes,
        (row, idx): (&mut Row, usize),
    ) -> Result<(), Refusal> {
        paid::none(body)?;
        // CR 603.2h: the row keeps the limit, and is the inner event's in all else.
        let (event, ever) = match event {
            gx_ir::ability::TriggerEvent::OnceEver(inner) => (inner.as_ref(), true),
            other => (other, false),
        };
        if row.triggers.len() == usize::from(spell::MAX_TRIGGERS) {
            return Err("engine:triggers per face".into());
        }
        row.enter.echo |= crate::enter::is_echo(body);
        let limited = crate::walk::all(&body.effects)
            .iter()
            .any(|e| matches!(e, gx_ir::effect::Effect::MayOnceEachTurn(_)));
        if limited {
            let ix = match &self.last_once {
                Some((at, ix, b)) if *at + 1 == idx && b == body => *ix,
                _ => u8::try_from(idx).unwrap_or(u8::MAX),
            };
            self.last_once = Some((idx, ix, body.clone()));
            row.triggers.push(trigger_row_at(event, body, st, ix)?);
        } else {
            row.triggers.push(trigger_row(event, body, st)?);
        }
        let limit = matches!(event, gx_ir::ability::TriggerEvent::OnceEachTurn(_))
            || matches!(event, gx_ir::ability::TriggerEvent::Batch(i) if matches!(**i, gx_ir::ability::TriggerEvent::OnceEachTurn(_)));
        let same = matches!(&self.last_limit, Some((at, b)) if *at + 1 == idx && b == body);
        if let Some(t) = row.triggers.last_mut() {
            t.once_with_prev = limit && same;
            // CR 603.8, 605.4a: a state trigger and one that runs at once are not matched as other events are.
            if ever && (t.on == spell::On::State || t.this & spell::this::FOR_MANA != 0) {
                return Err("engine:triggers only once, no event of its own".into());
            }
            t.once_ever = ever;
        }
        self.last_limit = limit.then(|| (idx, body.clone()));
        self.take_next();
        chapter::note(event, row);
        Ok(())
    }
    /// The token and effect tables of the trigger row just pushed: the next of each, for every
    /// kind of ability whose body `tokens::rows` and `effects::rows` read as a trigger's.
    fn take_next(&mut self) {
        self.tt.push(self.tok.next().unwrap_or_default());
        self.et.push(self.eff.next().unwrap_or_default());
    }
    fn finish(self, row: &mut Row) {
        (row.tokens.triggers, row.effects.triggers) = (self.tt, self.et);
    }
}

/// Whether `b` is the row for "no type to produce" (CR 106.7) and the face has
/// no room for it: it is the row a face does without, and never takes the place
/// of another's. `(idx, rows)` is the ability being compiled and the rows so far.
fn no_room_for_twin(c: &Card, (idx, rows): (usize, usize), b: &Body, st: &Subtypes) -> bool {
    super::split::is_none(b) && rows + 1 + rows_after(c, idx, st) > MAX_ABILITIES
}

/// The rows the abilities of `c` after the one at `idx` can take, counted
/// high: two for a keyword or scoped one, a split ability's own for an
/// activated one.
fn rows_after(c: &Card, idx: usize, st: &Subtypes) -> usize {
    c.abilities
        .iter()
        .skip(idx + 1)
        .map(|a| match a {
            Ability::Activated { cost, limits, body } => several(cost, limits, body, st)
                .ok()
                .flatten()
                .map_or(1, |v| v.len()),
            Ability::Keyword(_) | Ability::Scoped(_) => 2,
            _ => 0,
        })
        .sum()
}

/// An entry modifier (CR 614.1c): what the face enters with, and what it makes of others as they enter.
fn entry(
    x: &gx_ir::enter::Entry,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<granted::Granted>,
) -> Result<(), Refusal> {
    crate::enter::row_with_filters(x, st, &mut row.enter, &mut row.repl_filters)?;
    paid::mark_entry(row, x)?;
    let to = (&mut row.effects.spell, &mut row.repl_filters);
    row.enter.others_become(x, st, to)?;
    let to = (&mut row.effects.spell, &mut *granted);
    row.enter.enters_with(x, st, to)?;
    if let Some(c) = &x.copy {
        let given = &c.except.add_abilities;
        row.enter.copy_given = crate::effects::copy_ops(given, st, granted)?;
        // CR 603.12: a row of its own that only the entry puts.
        if let Some(body) = &c.then {
            let k = crate::routine::reflexive::row(body, None, st, granted)?;
            row.enter.copy_then = Some(crate::statics::Op::GrantTrigger(k));
        }
    }
    Ok(())
}

/// The static `s` of a face as its layer part and what else it says: "gets +0/+2 and can't be the target of
/// spells" is a layer part and a rule (CR 115.1, 613.1); the events that can't happen are rows of the face
/// (CR 614.17).
fn layer_static(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<granted::Granted>,
) -> Result<(), Refusal> {
    if s.changes.iter().any(crate::player_rule::is_guard) {
        let half = |of: bool| {
            let mut s = s.clone();
            s.changes.retain(|c| crate::player_rule::is_guard(c) == of);
            s
        };
        static_row(&half(false), st, row, granted)?;
        return crate::player_rule::seat_static(&half(true), st, row);
    }
    let mut pf = crate::replace::ProgFilters::with_conds(
        st,
        &mut row.repl_filters,
        &mut row.repl_conds,
        &mut row.repl_bodies,
    );
    if let Some(s) = crate::replace::cant::object_events(s, &mut pf, &mut row.repl)? {
        static_row(&s, st, row, granted)?;
    }
    Ok(())
}

/// Compiles a face's keyword, activated, triggered and static abilities
/// into `row` and returns its spell body. The token and effect tables stay
/// row-aligned with `row.abilities`: a row a keyword adds (equip, fortify)
/// has empty tables, and each row of a split ability has the ability's own.
pub(super) fn abilities<'a>(
    c: &'a Card,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<granted::Granted>,
    on_ability: &mut impl FnMut(usize, usize, usize, usize, &Row),
) -> Result<Option<&'a Body>, Refusal> {
    let mut tok = core::mem::take(&mut row.tokens.abilities).into_iter();
    let mut eff = core::mem::take(&mut row.effects.abilities).into_iter();
    let mut trig = TrigTables::take(row);
    let (mut ta, mut ea) = (Vec::new(), Vec::new());
    let mut spell_body = None;
    for (idx, a) in c.abilities.iter().enumerate() {
        let (s0, t0, a0) = (row.statics.len(), row.triggers.len(), row.abilities.len());
        // CR 603.11: the links this ability reads or writes are its paragraph's.
        let _para = crate::routine::linked::paragraph(c, idx, st);
        row.keywords |= super::ability_bit(a);
        match a {
            Ability::Keyword(k) => {
                crate::cycling::unearth::keyword(k, c, row, st, (&mut ta, &mut ea))?;
                ta.resize(row.abilities.len(), Vec::new());
                ea.resize(row.abilities.len(), Vec::new());
                trig.pad(row.triggers.len());
            }
            Ability::Spell(b) => {
                spell_body = Some(b);
            }
            Ability::Activated { cost, limits, body } => {
                // A choice of mana types is one ability per type (106.1),
                // but only a mana ability may be split: anywhere else the
                // choice is made at resolution (CR 605.1a, 608.2d). A cost paid one
                // way of several is one ability per way (601.2b, 602.2b).
                let split = several(cost, limits, body, st)?;
                let (t, e) = (
                    tok.next().unwrap_or_default(),
                    eff.next().unwrap_or_default(),
                );
                let shared_once = split.is_some().then_some(0x8000u16 | (idx as u16));
                let whole = split.is_none().then(|| (cost.clone(), body.clone(), 0));
                let parts = split.iter().flatten().cloned();
                for (cost, b, id) in parts.chain(whole) {
                    let (cost, b) = (&cost, &b);
                    // The twin for no colour is never left out: a card with no room for it
                    // is refused (`ability count`), not played with the activation barred.
                    if split.is_some()
                        && id != gx_prog::spell::IDENTITY_NONE
                        && no_room_for_twin(c, (idx, row.abilities.len()), b, st)
                    {
                        continue;
                    }
                    if row.abilities.len() == MAX_ABILITIES {
                        return Err("engine:ability count".into());
                    }
                    let mut r = ability_row(cost, limits, b, st, id)?;
                    parts::act_mode::power_up_of(&r, c.cost.as_ref())?;
                    r.mana_with_prev = r.mana && row.abilities.len() > a0;
                    if let Some(key) = shared_once {
                        super::split::share(&mut r, key)?;
                    }
                    row.abilities.push(r);
                    ta.push(t.clone());
                    ea.push(e.clone());
                }
            }
            Ability::Triggered { event, body } => {
                trig.push_triggered(event, body, st, (row, idx))?;
                link_exert(event, row)?;
            }
            Ability::Static(s) if let Some([theirs, any]) = crate::player_rule::whole(s) => {
                layer_static(&theirs, st, row, granted)?;
                crate::player_rule::seat_static(&any, st, row)?;
            }
            Ability::Static(s)
                if matches!(s.scope, gx_ir::statics::Scope::Players(_))
                    || crate::player_rule::of_the_seat(s) =>
            {
                crate::player_rule::seat_static(s, st, row)?;
            }
            // CR 604.3: the face's own colours (`compile_rows`), no layer part.
            Ability::Static(s) if super::colours::card_colours(s).is_some() => {}
            // CR 604.3, 205.3m: the face's own creature-type CDA.
            Ability::Static(s) if crate::cda::own_creature_types(s).is_some() => {
                own_creature_types_static(s, st, row)?;
            }
            // CR 113.10, 614.1c: a granted riot, unleash or read ahead is an
            // entry grant of this face, not a layer part.
            Ability::Static(s) => layer_static(s, st, row, granted)?,
            Ability::Enter(x) => entry(x, st, row, granted)?,
            Ability::Anchored { word, ability } => anchored(*word, ability, st, row, &mut trig)?,
            Ability::CostMod(x) => crate::costred::of_face(x, st, row)?,
            Ability::Casting(x) => crate::casting::of_face(x, c.cost.as_ref(), st, row)?,
            // CR 113.6b, 604.2, 903.6: a static of a graveyard, or a cost change of the command zone.
            Ability::Scoped(x) if matches!(x.ability, Ability::Static(_) | Ability::CostMod(_)) => {
                crate::cycling::scoped_static(x, st, row, granted)?;
            }
            // CR 113.6b, 614.1c: an entry grant that works from its owner's graveyard.
            Ability::Scoped(x) if matches!(x.ability, Ability::Enter(_)) => {
                crate::cycling::scoped_enter(x, st, row)?;
            }
            Ability::Scoped(x) => {
                let (t, e) = crate::cycling::row(x, st, row, granted)?;
                ta.push(t);
                ea.push(e);
            }
            // CR 204.2: read for the face's colours above; no row of its own.
            Ability::Prototype { .. } | Ability::ColourIndicator(_) => {}
            // CR 903.3a: read by the deck check (`identity::deck_facts`) only.
            Ability::CanBeCommander | Ability::DeckCopies(_) => {}
            Ability::Replacement(r) => repl_row(r, st, row, granted)?,
            Ability::CantBeCountered(k) => super::reads::uncounterable(row, k.as_deref(), st)?,
            Ability::TriggersAgain(x) => super::again::row(x, st, &mut row.again)?,
            // CR 723.3a: the entry row carries it (`gx_prog::enter::Entry::prepared`).
            Ability::EntersPrepared => row.enter.prepared = true,
            a @ Ability::CounterBand(_) => return Err(pending::ability(a)),
        }
        on_ability(idx, s0, t0, a0, row);
    }
    row.tokens.abilities = ta;
    row.effects.abilities = ea;
    trig.finish(row);
    one_this_ability(row)?;
    Ok(spell_body)
}

/// "It has this ability" names one row (CR 707.9a): an ability that takes several rows is refused.
fn one_this_ability(row: &Row) -> Result<(), Refusal> {
    let this = |l: &[gx_prog::copy::CopyExcept]| {
        l.iter()
            .any(|x| x.given.contains(&gx_prog::copy::Given::This))
    };
    let triggers = row.triggers.iter().filter(|t| this(&t.copy_excepts));
    let n = triggers.count()
        + row
            .abilities
            .iter()
            .filter(|a| this(&a.copy_excepts))
            .count();
    if n > 1 || this(&row.copy_excepts) {
        return Err("engine:copy exception this ability".into());
    }
    Ok(())
}

/// Compiles an ability anchored to a word onto `row`: its trigger with the word's own
/// trigger-time condition (CR 607.2m, `crate::anchor`).
fn anchored(
    word: u8,
    ability: &Ability,
    st: &Subtypes,
    row: &mut Row,
    trig: &mut TrigTables,
) -> Result<(), Refusal> {
    crate::anchor::row(word, ability, st, row)?;
    // The word's row that makes other abilities trigger again (CR 603.2d) has no body.
    if matches!(ability, Ability::Triggered { .. }) {
        trig.take_next();
        trig.pad(row.triggers.len());
    }
    Ok(())
}

/// Compiles a replacement or prevention ability onto `row` (CR 614.1, 615.1).
fn repl_row(
    r: &gx_ir::ability::Repl,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<granted::Granted>,
) -> Result<(), Refusal> {
    use gx_ir::ability::Repl;
    if let Repl::CantCast { who, spells } = r {
        return crate::player_rule::ban((*who, spells), None, st, row);
    }
    if let Repl::When { cond, repl } = r
        && let Repl::CantCast { who, spells } = &**repl
    {
        return crate::player_rule::ban((*who, spells), Some(cond), st, row);
    }
    if let Repl::SkipStep { who, step } = r {
        return crate::player_rule::skip_step((*who, *step), None, st, row);
    }
    if let Repl::When { cond, repl } = r
        && let Repl::SkipStep { who, step } = &**repl
    {
        return crate::player_rule::skip_step((*who, *step), Some(cond), st, row);
    }
    // CR 614.11: what is done in place of a draw is a row of the face that no event triggers.
    let run = crate::replace::drawn::routine_row(r, st, granted).transpose()?;
    let mut pf = crate::replace::ProgFilters::with_conds(
        st,
        &mut row.repl_filters,
        &mut row.repl_conds,
        &mut row.repl_bodies,
    );
    pf.run = run;
    let from = row.repl.len();
    crate::replace::row(r, &mut row.repl, &mut pf)?;
    if crate::replace::body::links_itself(r) {
        return Ok(());
    }
    crate::replace::body::link(row.repl.get_mut(from..).unwrap_or_default(), &mut pf)
}

/// Links a face's `ExertedAsAttacks` trigger index onto its preceding
/// `Kind::MayExert` combat check (CR 701.43d, 607.2h).
fn link_exert(event: &gx_ir::ability::TriggerEvent, row: &mut Row) -> Result<(), Refusal> {
    if matches!(event, gx_ir::ability::TriggerEvent::ExertedAsAttacks) {
        let slot =
            u8::try_from(row.triggers.len()).map_err(|_| "engine:triggers per face".to_owned())?;
        if let Some(c) = row
            .combat
            .iter_mut()
            .rev()
            .find(|c| c.kind == gx_prog::combat::Kind::MayExert && c.pips[0] == 0)
        {
            c.pips[0] = slot;
        }
    }
    Ok(())
}

/// A static ability's row; a static that gives its objects an "as it enters"
/// choice is an entry grant of the face instead (CR 113.10, 614.1c), and one that gives
/// them a cost change for spells that target them is a cost row (CR 113.10, 601.2f).
fn static_row(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<super::granted::Granted>,
) -> Result<(), Refusal> {
    let to = (&mut row.enter, &mut row.combat);
    if let Some(r) = crate::enter::choice_grant(s, st, to, &mut row.repl_filters) {
        return r;
    }
    if let Some(g) = crate::costred::granted(s) {
        return crate::costred::granted_row(g, st, &mut row.cost_mods);
    }
    if let Some(r) = crate::mech::dredge::grant(s, row) {
        return r;
    }
    let rest = crate::combat::gated::checks(s, st, row)?;
    let s = match &rest {
        Some(rest) if rest.changes.is_empty() => return Ok(()),
        rest => rest.as_ref().unwrap_or(s),
    };
    if row.statics.len() == crate::statics::MAX_STATICS {
        return Err("engine:static count".into());
    }
    let held = granted.len();
    let mut r = crate::statics::row_with(s, st, &mut row.combat, granted)?;
    // Scoped wrong compile (CR 113.6): a static that grants an ability
    // works from its owner's graveyard, not the battlefield.
    r.yard |= granted.len() != held && crate::toggle::on("granting-static-works-from-yard");
    crate::routine::linked::remap_static(&mut r);
    row.ascend |= r.ascend;
    row.statics.push(r);
    Ok(())
}

/// Compiles a creature-type characteristic-defining ability of the face itself
/// (CR 604.3, 205.3m, 613.1d): every creature type sets the face's changeling
/// bit; an added list adds its layer-4 CDA row (for merged permanents, CR
/// 702.140e; `face_subtypes` carries it in every zone).
fn own_creature_types_static(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    row: &mut Row,
) -> Result<(), Refusal> {
    if crate::toggle::on("card-own-creature-types-dropped") {
        return Ok(());
    }
    match crate::cda::own_creature_types(s) {
        Some(crate::cda::OwnCreatureTypes::All) => {
            row.keywords |= gx_prog::op::d02_ir_program_filters::signature_keywords::CHANGELING;
        }
        Some(crate::cda::OwnCreatureTypes::Added(names)) => {
            if row.statics.len() == crate::statics::MAX_STATICS {
                return Err("engine:static count".into());
            }
            row.statics
                .push(crate::cda::own_creature_types_row(names, st)?);
        }
        None => {}
    }
    Ok(())
}
