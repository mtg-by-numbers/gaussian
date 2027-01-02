//! `gx-compile::routine::arith`: computed numbers (CR 107.1) as routine
//! operands.
//!
//! Each node leaves its number in a register of its own, its operands
//! computed first through `routine::amount`.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Mul(a, b)`, `Add(a, b)` | `MUL`, `ADD d, a, b` | 107.1 |
//! | `Sub(a, b)` | `SUB d, a, b`, `MAX d, d, #0` (a negative amount is 0) | 107.1b |
//! | `Div(a, b, r)` | `LOAD d, #0`, `EQ z, b, #0`, `JUMP_IF z, #end`, `DIV` or `DIV_UP d, a, b` (a divisor that is a nonzero constant needs no guard; a zero one gives 0) | 107.1a, 107.2 |
//! | `Most(p, s)`, `Sum(p, s)` | `LOAD acc, #0`, `FOR_EACH_OBJ o, #f, #end`, `GET v, o, #p`, `MAX` or `ADD acc, acc, v`, `NEXT` (no member: 0) | 208.1, 202.3 |
//! | `Least(p, s)` | the same loop from `LOAD acc, #32767` with `MIN` (no member: 32,767) | 208.1, 701.39a |
//! | `Distinct(s, p)` | `COUNT_DISTINCT d, #f, #p` over the set's filter (no owner, skip or comparison guard) | 208.1, 305.6, 205.2a, 105.2 |
//! | `Players(p)` | `LOAD acc, #0`, `FOR_EACH_SEAT s, #all or #opponents, #end`, `ADD acc, acc, #1`, `NEXT` | 102.1 |
//! | `Life(p)` | `GET v, seat, #LIFE` | 119.1 |
//! | `CommanderCasts(p)` | `GET v, seat, #CMDR_CASTS`: the times the seat cast a commander from the command zone, both commanders added | 903.8, 601.2i |
//! | `SpellsLastTurnMax` | `GET v, ctx.controller, #SPELLS_PREV_MAX`: the most spells one player cast in the turn before | 603.4, 601.2i |
//! | `PartySize(p)` | `GET v, seat, #PARTY`: the most creatures filling distinct roles among Cleric, Rogue, Warrior and Wizard, 0 to 4 | 700.8a, 700.8b, 700.8c |
//! | `LowestLife` | `GET acc, ctx.controller, #LIFE`, `FOR_EACH_SEAT s, #all, #end`, `GET v, s, #LIFE`, `MIN acc, acc, v`, `NEXT` (a seat that left is not visited) | 119.1, 800.4a |
//! | `Speed(p)` | `GET v, seat, #SPEED`: the seat's speed, 0 for a player who has none | 702.179f |
//! | `DungeonsCompleted(p)` | `GET v, seat, #DUNGEONS_DONE`: the dungeons the seat has completed | 309.7, 701.49c |
//! | `OpponentsWithMore(m)` | the opponents' loop of `routine::players::opponent_more`, adding 1 for each with more of `m` than the controller | 603.4 |
//! | `OpponentsWithFewer(m)` | the same loop with the comparison turned round: adding 1 for each with fewer | 603.4 |
//! | `Sum(p, Moved(k))` | the register effect `k`'s sacrifice read `p` into before its move (`routine::sacrifice`) | 608.2c, 608.2h |
//! | `Of(p, o)` | `GET v, o, #p`, through the target's copy register when the body reads its information (CR 608.2h) | 608.2h, 208.1, 202.3 |
//! | `Of(p, EventSubject)`, in a trigger body | `LOAD acc, #0`, `routine::evmember`'s loop around `GET acc, member, #p`; `acc` is allocated before the loop and kept after it (no member: 0) | 603.2, 608.2h, 208.1 |
//! | `Devotion(mask)` | `LOAD acc, #0`, `FOR_EACH_OBJ o, #f, #end` over the permanents you control, `GET v, o, #PIPS`, `ADD acc, acc, v`, `NEXT` (`GET`'s operand carries the colour mask above [`PIPS`]) | 700.5 |
//! | `Performed(CARRIED)` in a reflexive trigger's body (`reflexive::CARRIED`) | `ctx.event_n`, the amount the payment of any amount it follows paid, carried by `REFLEX` (`routine::pay_any`) | 603.12, 107.1c |
//! | `Performed(i)`, effect `i` a life loss or gain, a draw, or damage to players (the life it took) | the effect's own ops between a read of every seat's life total (a draw: the cards that its players drew this turn) before and after; the reader is the difference, never below 0 | 608.2c, 119.3, 121.1 |
//! | `Performed(i)`, effect `i` damage to an object target (the damage it marked) | the effect's own ops between `GET #DAMAGE` of the target before and after; the reader is the difference, never below 0 | 608.2c, 120.3e |
//! | `Performed(i)`, effect `i` a payment of any amount | the register holding the number the payer picked, 0 when nothing was paid (`routine::pay_any`) | 107.1b, 608.2c |
//! | `EventAmount` | `ctx.event_n`, the triggering event's amount (a damage group's sum) | 603.2, 120.3 |
//! | `CastSpellX` | `ctx.event_n` of a cast row marked `this::SPELL_X`, the X of the spell cast, or of a cycle row, the X of the cycling ability | 107.3e, 601.2b, 702.29c |
//! | `SubjectCountersLki(PlusOne)` | `ctx.event_n`, the +1/+1 counters the source had as its own leaves-the-battlefield event occurred (the pending row's amount) | 603.10a, 702.43a |
//! | `CountersOn(k, o)` | `routine::counters_on`: `COUNT_COUNTERS` of a lone target, or `ctx.event_n` for the source's own +1/+1 counters on its leave | 122.1, 603.10a |
//!
//! A set that skips the source ("other") adds `EQ k, o, ctx.self` and
//! `JUMP_IF k, #next` ahead of the `GET`. A routine past its register
//! budget refuses `compile:registers`.

use super::guards::ZoneSet;
use super::m1p::history;
use super::{
    Compiled, Text, amount as operand, emit_guards, eval_guards, event_group_filter_ref,
    filter_ref, owner_needs_live_guard, patch_guards, player, set_filter_owner, targets,
};
use crate::filter::Refusal;
use gx_ir::arith::Expr::{DealtBy, DealtTo, Earlier};
use gx_ir::arith::{DistinctProp, Expr, Round};
use gx_ir::effect::{Body, Counter, CounterAct, CounterHolder, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Measure;
use gx_ir::library::Library;
use gx_ir::players::Seats;
use gx_ir::value::Value;
use gx_prog::filter::{mana_spent as spent, prop, seats, values};
use gx_prog::spell::tally;
use gx_prog::spell::tally::THIS_COMBAT;

fn moved_fold(
    sum: bool,
    p: Prop,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let op = if sum { "ADD" } else { "MAX" };
    match super::results::any(s) {
        Some(r) if r.before => super::mill_this_way::read_before(
            super::mill_this_way::Fold::Of(op, p),
            r.k,
            r.filter_or_any(),
            c,
            t,
        ),
        Some(r) if r.filter.is_none() => moved_after(sum, op, p, r.k, c, t),
        // CR 608.2h: "the greatest power among creature cards exiled this way": each is read where it is,
        // and a card that was revealed is still in its library (CR 701.20b).
        Some(r)
            if r.filter.is_some_and(names_card_zone)
                || (t.effects.get(usize::from(r.k))).is_some_and(super::look_back::reveals) =>
        {
            super::mill_this_way::fold_where(op, p, (r.k, r.filter_or_any()), c, t)
        }
        _ if sum => super::target_sum::total(p, s, c, t),
        _ => fold("MAX", p, s, c, t),
    }
}

/// Whether `f` holds only for cards of a graveyard, exile or hand, or for the spells they became.
fn names_card_zone(f: &Filter) -> bool {
    match f {
        Filter::Zone(z) => matches!(z, Zone::Graveyard | Zone::Exile | Zone::Hand | Zone::Stack),
        Filter::AllOf(v) => v.iter().any(names_card_zone),
        _ => false,
    }
}

fn moved_after(
    sum: bool,
    op: &str,
    p: Prop,
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if sum && let Ok(reg) = super::results::moved_prop(k, p, t) {
        return Ok(reg);
    }
    if super::pick::folds(k, t) {
        return super::mill_this_way::fold(op, p, k, c, t);
    }
    if !sum {
        return Err("engine:moved fold".into());
    }
    match super::results::moved_prop(k, p, t) {
        Err(_) if t.this_way.lki_of(k) => super::mill_this_way::read_before(
            super::mill_this_way::Fold::Of("ADD", p),
            k,
            &Filter::Any,
            c,
            t,
        ),
        res => res,
    }
}

/// The counters of kind `k` (`None`: of every kind) on the objects of `s` together (CR 122.1).
fn counters_in(
    k: Option<Counter>,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let id = k.map_or(Ok(0), |k| super::counter::of(k, t.st))?;
    let read = |v: u8, o: u8| format!("COUNT_COUNTERS r{v}, r{o}, #{id}");
    fold_over(("ADD", "#0"), &read, s, c, t)
}

/// The unlocked doors of the objects of `s` together (CR 709.5, 709.5c).
fn doors_of(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let read = |v: u8, o: u8| format!("GET r{v}, r{o}, #{}", prop::DOORS);
    fold_over(("ADD", "#0"), &read, s, c, t)
}

/// How many different values of `p` the set `s` has (CR 107.3, 205.2a).
fn different(
    p: DistinctProp,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    match p {
        DistinctProp::CardTypeSets => Err("engine:different sets of card types".into()),
        _ => distinct(distinct_code(p), s, c, t),
    }
}

/// The most objects of `s` that have one value of `p`: one name, one creature type, one card type (CR 201.2, 205.3m, 205.2a).
fn largest_group(
    p: DistinctProp,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    match p {
        DistinctProp::Names => distinct(values::ONE_NAME, s, c, t),
        DistinctProp::CreatureTypes => distinct(values::ONE_CREATURE_TYPE, s, c, t),
        // Wrong compile (scenario mutant, CR 205.2a): the different types are counted.
        DistinctProp::CardTypes if crate::toggle::on("shared-type-counts-the-types") => {
            distinct(values::CARD_TYPES, s, c, t)
        }
        DistinctProp::CardTypes => distinct(values::ONE_CARD_TYPE, s, c, t),
        DistinctProp::CardTypeSets => distinct(values::ONE_TYPE_SET, s, c, t),
        _ => Err("engine:largest group of this property".into()),
    }
}

/// A number less another, never below 0 (CR 107.1b).
fn less(a: &Value, b: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = binary("SUB", a, b, c, t)?;
    t.lines.push(format!("MAX {d}, {d}, #0"));
    Ok(d)
}

/// What the source has for the property `p`, or had as it left (CR 608.2h).
fn own_prop(p: u8, t: &mut Text<'_>) -> Result<String, String> {
    let d = t.reg()?;
    t.lines.push(format!("GET r{d}, ctx.self, #{p}"));
    Ok(format!("r{d}"))
}

/// The operand that holds the number `x` (an immediate, or a register its
/// Records `Expr::CastSpellX` or `Expr::CastInstantsBefore` (`ctx.event_n`, CR 107.3e, 601.2i).
fn cast_before(x: &Expr, trigger: bool, c: &mut Compiled) -> Result<String, Refusal> {
    let Expr::CastInstantsBefore { all_players } = *x else {
        c.reads_cast_x = true;
        return Ok("ctx.event_n".into());
    };
    if !trigger {
        return Err("engine:cast-before outside a trigger".into());
    }
    if c.reads_cast_before.is_some_and(|was| was != all_players) {
        return Err("engine:two cast-before counts in one trigger".into());
    }
    c.reads_cast_before = Some(all_players);
    Ok("ctx.event_n".into())
}

/// ops in `t` compute, as `routine::amount` does for a count).
pub(super) fn amount(x: &Expr, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    match x {
        Expr::Mul(a, b) => binary("MUL", a, b, c, t),
        Expr::Add(a, b) => super::dice::add(a, b, c, t),
        Expr::Sub(a, b) => less(a, b, c, t),
        Expr::Div(a, b, r) => divide(a, b, *r, c, t),
        // CR 701.57a, 608.2h: the discovered card's mana value, kept when
        // the discover found it (`routine::m1p::reveal`).
        Expr::Sum(Prop::ManaValue, ObjSet::Found(0))
        | Expr::Most(Prop::ManaValue, ObjSet::Found(0)) => super::m1p::reveal::found(t),
        // CR 603.12, 608.2h: the number `REFLEX` took along ([`super::reflexive`]).
        Expr::Most(_, ObjSet::Moved(super::reflexive::CARRIED))
        | Expr::Sum(_, ObjSet::Moved(super::reflexive::CARRIED))
        | Expr::Distinct(ObjSet::Moved(super::reflexive::CARRIED), _) => Ok("ctx.event_n".into()),
        // CR 608.2c, 400.7j, 608.2h: total or greatest characteristic of moved cards.
        Expr::Most(p, s) | Expr::Sum(p, s) => moved_fold(matches!(x, Expr::Sum(..)), *p, s, c, t),
        Expr::Least(p, s) => least(*p, s, c, t),
        Expr::Players(p) => players(p, t),
        Expr::PlayersLost => Err("engine:players who lost outside a static".into()),
        Expr::Unspent(_) => Err("engine:unspent mana outside a static".into()),
        Expr::Life(p) => life(p, t),
        // CR 400.7j, 608.2h: the power (toughness, mana value) of the object
        // a cost moved is the number the activation leg wrote into X.
        // The second number of the same object is choice word 0 (CR 602.2b).
        // CR 608.2h: the tapped creature itself rides in choice word 0; its
        // power is read as it is now while it is on the battlefield, else the
        // number the payment wrote into X stands (a gone object tests 0).
        Expr::Of(p, ObjRef::Paid(_)) if !t.paid_object.is_empty() => paid_live(*p, c, t),
        Expr::Of(p, ObjRef::Paid(_)) if t.paid_second == Some(*p) => Ok("ctx.event_a".into()),
        Expr::Of(_, ObjRef::Paid(_)) => {
            c.x = true;
            Ok("ctx.x".into())
        }
        Expr::Of(p, o) => of(*p, *o, c, t),
        // CR 603.10a: the row counts what was attached as the creature dies (`layout::trigger`).
        Expr::EventAmount | Expr::WereAttached(_) => {
            c.reads_event_amount = true;
            Ok("ctx.event_n".into())
        }
        // CR 107.3e, 603.2: the row's mark makes the event's amount this X (`follow::cast_x`).
        Expr::CastSpellX | Expr::CastInstantsBefore { .. } => cast_before(x, t.trigger, c),
        // CR 903.4f: the corpus names an identity only as a life cost, which
        // the activation leg pays (`layout::parts::leg`), never as a routine's
        // amount.
        Expr::IdentityColours(_) => Err("compile:identity colours".into()),
        // CR 603.4: how many opponents have more than the controller.
        Expr::OpponentsWithMore(m) => super::players::opponent_more(m, true, false, c, t),
        Expr::PlayersWho(x) => super::players::who(x, true, c, t),
        Expr::OpponentsWithFewer(m) => super::players::opponent_more(m, true, true, c, t),
        Expr::StartingLife(p) => seat_read(p, prop::START_LIFE, t),
        // CR 500.4: a this-turn tally (the history lane; "attacked" is raid's).
        Expr::TurnHistory(p, h) => history::turn(p, *h, c, t),
        Expr::Watched { .. } | Expr::WatchedBy { .. } | Earlier(..) | Expr::AtTurnStart(..) => {
            history::of_watch(x, c, t)
        }
        DealtTo { .. } | DealtBy { .. } => history::of_watch(x, c, t),
        Expr::Performed(i) => performed(*i, t),
        Expr::Hurt(i, p) => hurt(*i, p.as_ref(), t),
        Expr::Excess(i, of) => super::excess::read((*i, *of), t),
        Expr::Devotion(mask) => devotion(*mask, c, t),
        Expr::ManaSymbols(mask, s) => mana_symbols(*mask, s, c, t),
        // CR 702.140c, 608.2h: how often the source has mutated, or had when it left.
        Expr::TimesMutated => own_prop(prop::TIMES_MUTATED, t),
        // CR 603.7h: the count the routine's prologue took as the ability resolved.
        Expr::TimesResolved => super::resolved::read(t),
        Expr::TimesActivated => super::resolved::activated(t),
        // CR 603.10a, 702.43a: the +1/+1 counters the dying source had, read
        // as its event occurs and carried in the pending trigger's amount
        // (`ctx.event_n`); `layout::trigger_row` accepts it only on the
        // source's own leaves-the-battlefield row ([`super::counters_lki`]).
        Expr::SubjectCountersLki(Counter::PlusOne) if t.trigger => {
            c.reads_counters_lki = true;
            Ok("ctx.event_n".into())
        }
        Expr::SubjectCountersLki(k) => Err(format!("engine:counters as it last existed {k:?}")),
        Expr::CountersOn(k, o) => super::counters_on::read(*k, *o, c, t),
        Expr::CountersIn(k, s) => counters_in(*k, s, c, t),
        Expr::DoorsOf(s) => doors_of(s, c, t),
        Expr::CrewedBy(o) => crewed_by(*o, c, t),
        Expr::Devoured(o) => devoured(*o, c, t),
        Expr::NameStickers(..) | Expr::StickerTotal(..) => super::sticker::number(x, t),
        Expr::ManaSpent(o, _) | Expr::ManaSpentFrom(o, _) => mana_spent(*o, x, c, t),
        Expr::ManaSpentColours(o) | Expr::ManaSpentMaxColour(o) => mana_spent(*o, x, c, t),
        Expr::PlayerCounters(k, p) => super::counter::read_player_counters(*k, p, t),
        Expr::Distinct(s, p) => different(*p, s, c, t),
        Expr::LargestGroup(s, p) => largest_group(*p, s, c, t),
        Expr::PartySize(p) | Expr::DungeonsCompleted(p) | Expr::Speed(p) => own_number(x, p, t),
        // CR 508.6, 500.4: the opponents the player attacked this turn.
        Expr::OpponentsAttacked(p) => history::opponents_attacked(p, 0, c, t),
        Expr::OpponentsAttackedThisCombat(p) => history::opponents_attacked(p, THIS_COMBAT, c, t),
        Expr::LowestLife => super::players::among(false, &Measure::Life, &PlayerSet::All, c, t),
        // CR 903.8, 601.2i: the casts of the player's commanders from the command zone.
        Expr::CommanderCasts(p) => seat_read(p, prop::CMDR_CASTS, t),
        Expr::CommanderCastsOf(o) => prop_of(*o, prop::CMDR_CASTS.into(), c, t),
        // CR 603.4, 601.2i: the most any one player cast last turn (the header byte).
        // CR 702.51c: only an entry's counter amount reads it (`crate::enter`).
        // CR 700.2: a spell that left the stack keeps no record of its modes (`value::count_prefix` reads them).
        Expr::ConvokeCount(_) | Expr::ModesChosen(_) => Err("engine:count of a cast".into()),
        Expr::RollDie(sides) => super::dice::roll(*sides, t),
        Expr::PickNumber(lo, hi) => super::choose_type::number(*lo, *hi, t),
        Expr::ChosenNumber | Expr::ChosenColour => super::choose_type::chosen(x, t),
        Expr::Secret(a) => super::secret::read(*a, t),
        Expr::SpellsLastTurnMax => seat_read(&PlayerRef::You, prop::SPELLS_PREV_MAX, t),
        Expr::Max(a, b) if let Some((a, b)) = apart(a, b) => difference(a, b, c, t),
        Expr::Max(a, b) => binary("MAX", a, b, c, t),
        Expr::Pow(a, b) => power(a, b, c, t),
        Expr::Min(a, b) => binary("MIN", a, b, c, t),
        Expr::AmongPlayers(greatest, m, who) => super::players::among(*greatest, m, who, c, t),
    }
}

/// The query code of the mana spent that `x` asks for (`gx_prog::filter::mana_spent`).
fn spent_code(x: &Expr, st: &crate::filter::Subtypes) -> Result<u8, Refusal> {
    Ok(match x {
        Expr::ManaSpent(_, mask) => *mask,
        Expr::ManaSpentFrom(_, f) => st.mana_source(f)?,
        Expr::ManaSpentColours(_) => spent::COLOURS,
        _ => spent::MAX_COLOUR,
    })
}

/// Mana spent to cast `o` (CR 601.2h, 207.2c, 105.4): `GET` of
/// `prop::MANA_SPENT` with the query code of `x` in its high byte. For `EventSubject` in a
/// trigger body, reads the one-member event group.
fn mana_spent(o: ObjRef, x: &Expr, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let arg = spent_code(x, t.st)?;
    prop_of(o, u16::from(prop::MANA_SPENT) | (u16::from(arg) << 8), c, t)
}

/// `Expr::CrewedBy` as an operand (CR 702.122b).
fn crewed_by(o: ObjRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    // Wrong compile (scenario mutant, CR 702.122b): one creature, however many crewed it.
    if crate::toggle::on("crewed-by-is-one") {
        return Ok("#1".into());
    }
    prop_of(o, prop::CREWED_BY.into(), c, t)
}

/// `Expr::Devoured` as an operand (CR 702.82b).
fn devoured(o: ObjRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    // Wrong compile (scenario mutant, CR 702.82b): one creature, however many it devoured.
    if crate::toggle::on("devoured-is-one") {
        return Ok("#1".into());
    }
    prop_of(o, prop::DEVOURED.into(), c, t)
}

/// `GET` of the property word `code` of the source, a target or the event's object.
pub(super) fn prop_of(
    o: ObjRef,
    code: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    match o {
        ObjRef::Source => {
            let d = t.reg()?;
            t.lines.push(format!("GET r{d}, ctx.self, #{code}"));
            Ok(format!("r{d}"))
        }
        ObjRef::Target(i) => {
            let src = format!("r{}", t.copy(i));
            let d = t.reg()?;
            t.lines.push(format!("GET r{d}, {src}, #{code}"));
            Ok(format!("r{d}"))
        }
        ObjRef::EventSubject if t.trigger => {
            let group = event_group_filter_ref(c);
            let acc = t.reg()?;
            let mark = t.next;
            let m = t.reg()?;
            t.lines.push(format!("LOAD r{acc}, #0"));
            let head = t.pc();
            t.lines.push(String::new());
            t.lines.push(format!("GET r{acc}, r{m}, #{code}"));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{m}, {group}, #{end}");
            }
            t.next = mark;
            Ok(format!("r{acc}"))
        }
        ObjRef::EventSubject => Err("engine:event subject outside a trigger".into()),
        _ => Err("engine:property of this object".into()),
    }
}

/// `Effect::BindValue`: computes `v` and binds its register to `id` for later
/// `Value::Bound` reads (CR 608.2h). Re-binding an existing `id` updates its
/// register in place rather than allocating a new register.
pub(super) fn bind(id: u8, v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (lines, free, peak) = (t.lines.len(), t.next, t.peak);
    let op = operand(v, c, t)?;
    if let Some(&(_, prev)) = t.bound_values.iter().rev().find(|b| b.0 == id) {
        // One sum, as the next vote for a word is, goes to its place without a register between.
        let sum = t.lines.get(lines..).and_then(|l| match l {
            [one] if op == format!("r{free}") => one.strip_prefix(&format!("ADD {op}, ")),
            _ => None,
        });
        if let Some(sum) = sum {
            t.lines[lines] = format!("ADD r{prev}, {sum}");
            (t.next, t.peak) = (free, peak);
            return Ok(());
        }
        t.lines.push(format!("ADD r{prev}, {op}, #0"));
        return Ok(());
    }
    let r = if let Some(reg) = op.strip_prefix('r').and_then(|s| s.parse::<u8>().ok()) {
        reg
    } else {
        let reg = t.reg()?;
        t.lines.push(format!("LOAD r{reg}, {op}"));
        reg
    };
    t.bound_values.push((id, r));
    Ok(())
}

/// One object's power, toughness or mana value, current or last known
/// (CR 608.2h, 208.1, 202.3).
fn of(p: Prop, o: ObjRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let src = match o {
        // CR 608.2h: the copy register holds the original reference, so a
        // read after the target moved is its last known information.
        ObjRef::Target(i) => format!("r{}", t.copy(i)),
        ObjRef::Source => "ctx.self".into(),
        ObjRef::AttachedToSource => return Err("compile:object property attached".into()),
        // The source's card is a filter atom, never a property read.
        ObjRef::SourceCard => return Err("compile:object property source card".into()),
        // Only a paid object's power is an operand: the leg writes it to X.
        ObjRef::Paid(_) => return Err("compile:paid object as an object (arith)".into()),
        ObjRef::AttachedToSourceLki => super::guards::host_lki(t)?,
        ObjRef::RingBearer => super::guards::ring_bearer(t)?,
        ObjRef::GrantingObject => return Err("engine:granting object as a property operand".into()),
        ObjRef::SourceOf(_) => {
            return Err("engine:source of an ability as a property operand".into());
        }
        ObjRef::EventOther => {
            // Wrong compile (CR 608.2h): the number is the source's own.
            if crate::toggle::on("moved-property-reads-source") {
                "ctx.self".into()
            } else {
                super::guards::event_other(t)?
            }
        }
        ObjRef::HostOfTarget(_) | ObjRef::HostOfSourceHost | ObjRef::HostOfBound(_) => {
            return Err("engine:host as a property operand".into());
        }
        // CR 400.7, 400.7j: the register the move of target `i` left holds the
        // object it made (`exec::moved`), not the pre-move copy register.
        ObjRef::TargetBecame(i) => {
            // Wrong compile (CR 608.2h, 400.7): the number is the spell's own.
            if crate::toggle::on("moved-property-reads-source") {
                "ctx.self".into()
            } else {
                format!("r{i}")
            }
        }
        ObjRef::SourceBecame => {
            return Err("engine:object after a move not built: number".into());
        }
        ObjRef::EventDestination => super::event_destination(t)?,
        // CR 603.2, 608.2h: the one member of the trigger's event group, read
        // in `evmember`'s loop into a register that outlives it.
        ObjRef::EventSubject => return of_subject(p, c, t),
        ObjRef::EventSpellSoleTarget => return Err("engine:event spell sole target".into()),
        ObjRef::Manifested(_) => return Err("engine:manifested object as a number".into()),
        ObjRef::Exiled(k) => {
            let src = t.exiled_operand(k)?;
            let code = prop_code(p);
            let d = t.reg()?;
            let mark = t.next;
            let z = t.reg()?;
            t.lines.push(format!("LOAD r{d}, #0"));
            t.lines.push(format!("EQ r{z}, {src}, #0"));
            let skip = t.pc();
            t.lines.push(String::new());
            t.lines.push(format!("GET r{d}, {src}, #{code}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(skip) {
                *l = format!("JUMP_IF r{z}, #{end}");
            }
            t.next = mark;
            return Ok(format!("r{d}"));
        }
        ObjRef::Returned(_) => return Err("engine:returned object as a number".into()),
        // Read as the sum over what the effect moved (`Expr::Sum`).
        ObjRef::Moved(_) => return Err("compile:moved object as a number".into()),
        // CR 608.2c: the register the body's pick left its permanent in.
        ObjRef::Picked(k) => t.picked_operand(k)?,
        // CR 608.2c: the object the enclosing loop is at.
        ObjRef::Bound(k) => super::each_object::unmoved(k, t)?,
    };
    let code = prop_code(p);
    let d = t.reg()?;
    t.lines.push(format!("GET r{d}, {src}, #{code}"));
    Ok(format!("r{d}"))
}

/// The `GET` property code of `p`.
pub(super) fn prop_code(p: Prop) -> u16 {
    u16::from(match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
        Prop::ColorCount => prop::COLOR_COUNT,
        Prop::StationPower => prop::STATION_POWER,
    })
}

/// A characteristic of the trigger's event object, as it is or as it last
/// existed (CR 603.2, 608.2h, 208.1): `GET` of the loop's member into a
/// register allocated before the loop, which the register release after the
/// loop keeps. A trigger whose group holds no member reads 0.
fn of_subject(p: Prop, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let acc = t.reg()?;
    let mark = t.next;
    t.lines.push(format!("LOAD r{acc}, #0"));
    let code = prop_code(p);
    super::evmember::each(c, t, |_, t, member| {
        t.lines.push(format!("GET r{acc}, {member}, #{code}"));
        Ok(())
    })?;
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// `name d, a, b` over two numbers.
pub(super) fn binary(
    name: &str,
    a: &Value,
    b: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let (a, b) = (operand(a, c, t)?, operand(b, c, t)?);
    let d = format!("r{}", t.reg()?);
    t.lines.push(format!("{name} {d}, {a}, {b}"));
    Ok(d)
}

/// The two numbers whose difference the larger of `x` and `y` is: each the other less the first.
fn apart<'a>(x: &'a Value, y: &'a Value) -> Option<(&'a Value, &'a Value)> {
    let (Value::Expr(x), Value::Expr(y)) = (x, y) else {
        return None;
    };
    match (&**x, &**y) {
        (Expr::Sub(a, b), Expr::Sub(c, d)) if a == d && b == c => Some((a, b)),
        _ => None,
    }
}

/// How far apart two numbers are, each read once; either may be below 0 (CR 107.1b, 107.1).
fn difference(a: &Value, b: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let (a, b) = (operand(a, c, t)?, operand(b, c, t)?);
    let (d, e) = (t.reg()?, t.reg()?);
    t.lines.push(format!("SUB r{d}, {a}, {b}"));
    // Wrong compile (scenario mutant): only the first may be the larger.
    if crate::toggle::on("difference-one-way") {
        return Ok(format!("r{d}"));
    }
    t.lines.push(format!("SUB r{e}, {b}, {a}"));
    t.lines.push(format!("MAX r{d}, r{d}, r{e}"));
    Ok(format!("r{d}"))
}

/// The most a power counts to: more than any number of objects or draws (`DRAW` stops at the
/// objects of the game), and a product with a 16-bit base still fits.
const POWER_MOST: u16 = 32_767;

/// `a` to the power `b`, no more than [`POWER_MOST`]: one `MUL` for each of the first 15 of `b`,
/// which take any base of 2 or more past it.
fn power(a: &Value, b: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let (a, b) = (operand(a, c, t)?, operand(b, c, t)?);
    let (acc, left, done) = (t.reg()?, t.reg()?, t.reg()?);
    // Wrong compile (scenario mutant): the first factor counts twice, so 2 to the 0 is 2.
    let one = 1 + u8::from(crate::toggle::on("power-starts-at-the-base"));
    t.lines.push(format!("LOAD r{acc}, #{one}"));
    t.lines.push(format!("MIN r{left}, {b}, #15"));
    let head = t.pc();
    t.lines.push(format!("LE r{done}, r{left}, #0"));
    let exit = super::flow::hole(t);
    t.lines.push(format!("MUL r{acc}, r{acc}, {a}"));
    t.lines.push(format!("MIN r{acc}, r{acc}, #{POWER_MOST}"));
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("JUMP #{head}"));
    let end = t.pc();
    super::flow::fill(t, exit, format!("JUMP_IF r{done}, #{end}"));
    Ok(format!("r{acc}"))
}

/// A division: 0 for a divisor of 0 (CR 107.2), never a stall.
fn divide(
    a: &Value,
    b: &Value,
    r: Round,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let name = match r {
        Round::Down => "DIV",
        Round::Up => "DIV_UP",
    };
    let (a, b) = (operand(a, c, t)?, operand(b, c, t)?);
    let d = format!("r{}", t.reg()?);
    t.lines.push(format!("LOAD {d}, #0"));
    match b.strip_prefix('#').and_then(|n| n.parse::<u16>().ok()) {
        Some(0) => {}
        Some(_) => t.lines.push(format!("{name} {d}, {a}, {b}")),
        None => {
            let z = format!("r{}", t.reg()?);
            t.lines.push(format!("EQ {z}, {b}, #0"));
            let end = t.pc() + 2;
            t.lines.push(format!("JUMP_IF {z}, #{end}"));
            t.lines.push(format!("{name} {d}, {a}, {b}"));
        }
    }
    Ok(d)
}

/// The least of a characteristic over permanents on the battlefield (CR 701.39a); another set
/// refuses by name.
fn least(p: Prop, s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    if let ObjSet::Moved(k) = s
        && super::pick::folds(*k, t)
    {
        let least = !crate::toggle::on("least-read-as-greatest");
        return super::mill_this_way::fold(if least { "MIN" } else { "MAX" }, p, *k, c, t);
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        ..
    } = s
    else {
        return Err("engine:least of this set".into());
    };
    // Wrong compile (scenario mutant): the greatest is read.
    let least = !crate::toggle::on("least-read-as-greatest");
    fold(if least { "MIN" } else { "MAX" }, p, s, c, t)
}

/// Where a fold with `MIN` starts: above every power, toughness and mana value.
const ABOVE_ALL: u16 = i16::MAX as u16;

/// The greatest (`MAX`), the least (`MIN`) or the total (`ADD`) of a characteristic over a set.
pub(super) fn fold(
    name: &str,
    p: Prop,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let code = prop_code(p);
    let from = if name == "MIN" { ABOVE_ALL } else { 0 };
    let read = |v: u8, o: u8| format!("GET r{v}, r{o}, #{code}");
    fold_over((name, &format!("#{from}")), &read, s, c, t)
}

/// The greatest power or toughness over `s` with its sign (CR 107.1b, 208.1): the fold starts below
/// every size, and 0 stands for a set with no member (CR 107.2).
pub(crate) fn greatest(
    p: Prop,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let read = |v: u8, o: u8| format!("GET r{v}, r{o}, #{}", prop_code(p));
    let low = t.reg()?;
    t.lines.push(format!("LOAD r{low}, #0"));
    t.lines.push(format!("SUB r{low}, r{low}, #{ABOVE_ALL}"));
    let best = fold_over(("MAX", &format!("r{low}")), &read, s, c, t)?;
    t.lines.push(format!("EQ r{low}, {best}, r{low}"));
    let end = t.pc() + 2;
    t.lines.push(format!("JUMP_IF_NOT r{low}, #{end}"));
    t.lines.push(format!("LOAD {best}, #0"));
    Ok(best)
}

/// The number `v` that the characteristic `p` of an object is compared with. The [`greatest`] power or
/// toughness is taken as it is, below 0 too: CR 107.1b makes only an amount 0.
pub(super) fn compared(
    p: Prop,
    v: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if let Value::Expr(e) = v
        && let Expr::Most(q @ (Prop::Power | Prop::Toughness), s) = &**e
        && p == *q
        && arms(s).iter().all(|s| matches!(s, ObjSet::Zone { .. }))
        && !crate::toggle::on("greatest-power-counts-from-zero")
    {
        return greatest(p, s, c, t);
    }
    super::amount(v, c, t)
}

/// The sets `s` is made of: the arms of a union, which have no object in common, else itself.
fn arms(s: &ObjSet) -> &[ObjSet] {
    match s {
        ObjSet::Union(v) => v,
        s => std::slice::from_ref(s),
    }
}

/// `name` over the objects of `s`, starting at `from`, of the number that the line `read` makes
/// for the value register and the member's.
fn fold_over(
    (name, from): (&str, &str),
    read: &dyn Fn(u8, u8) -> String,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let sets = arms(s)
        .iter()
        .map(set_filter_owner)
        .collect::<Result<Vec<_>, _>>()?;
    // CR 608.2h: of what was attached to a source that left is kept which objects they were, and no number of
    // one that moved since.
    let worn = |f: &Filter| *f == Filter::AttachedTo(ObjRef::Source);
    if sets.iter().any(|z| crate::count::reads(&z.filter, &worn)) {
        return Err("engine:number of what was attached to a gone object".into());
    }
    // The result register comes first: the loop's own registers (the member,
    // its property, the guards' scratch) are dead once the loop ends, so the
    // next allocation reuses them and only the result stays taken.
    let acc = t.reg()?;
    let mark = t.next;
    // Scenario mutant: the loop's registers start at the result's own.
    if crate::toggle::on("fold-result-register-reused") {
        t.next = acc;
    }
    let mut first = Some(format!("LOAD r{acc}, {from}"));
    for zs in &sets {
        each_of(zs, first.take(), c, t, |o, v, lines| {
            lines.push(read(v, o));
            lines.push(format!("{name} r{acc}, r{acc}, r{v}"));
        })?;
        t.next = mark;
    }
    Ok(format!("r{acc}"))
}

/// Runs the lines of `each` for every member of `zs`, whatever guards the set needs: they get
/// the member's register and a scratch one. `first` is a line before the loop. The loop's
/// registers are free again only when the caller says so.
fn each_of(
    zs: &ZoneSet,
    first: Option<String>,
    c: &mut Compiled,
    t: &mut Text<'_>,
    each: impl FnOnce(u8, u8, &mut Vec<String>),
) -> Result<(), Refusal> {
    let owner_guard = zs
        .owner
        .as_ref()
        .is_some_and(|(who, _)| owner_needs_live_guard(who));
    let owner = match &zs.owner {
        Some((who, want_eq)) => Some((player(who, t)?, *want_eq)),
        None => None,
    };
    let eval = eval_guards(&zs.guards, c, t)?;
    let f = if zs.event_group {
        event_group_filter_ref(c)
    } else {
        filter_ref(c, &zs.filter, t)?
    };
    let (o, v) = (t.reg()?, t.reg()?);
    t.lines.extend(first);
    let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
        t.lines.push(format!("LOAD r{o}, #0"));
        t.lines.push(format!("EQ r{o}, {who}, {who}"));
        let at = t.pc();
        t.lines.push(String::new());
        Some(at)
    } else {
        None
    };
    let head = t.pc();
    t.lines.push(String::new());
    let skips = emit_guards(o, &zs.excluded, owner, &eval, t)?;
    each(o, v, &mut t.lines);
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
    }
    if let Some(at) = dead_skip
        && let Some(l) = t.lines.get_mut(at)
    {
        *l = format!("JUMP_IF_NOT r{o}, #{end}");
    }
    patch_guards(&skips, next, t);
    Ok(())
}

/// `COUNT_DISTINCT`'s code of a property.
pub(crate) fn distinct_code(p: DistinctProp) -> u8 {
    match p {
        DistinctProp::Powers => values::POWERS,
        DistinctProp::BasicLandTypes => values::LAND_TYPES,
        DistinctProp::CardTypes => values::CARD_TYPES,
        DistinctProp::PermanentTypes => values::PERMANENT_TYPES,
        DistinctProp::Colours => values::COLOURS,
        DistinctProp::Names => values::NAMES,
        DistinctProp::ManaValues => values::MANA_VALUES,
        DistinctProp::CreatureTypes => values::CREATURE_TYPES,
        DistinctProp::ColourPairs => values::COLOUR_PAIRS,
        DistinctProp::CounterKinds => values::COUNTER_KINDS,
        DistinctProp::PlaneswalkerTypes => values::PLANESWALKER_TYPES,
        DistinctProp::DoorNames => values::DOOR_NAMES,
        // Asked of a largest group only.
        DistinctProp::CardTypeSets => values::ONE_TYPE_SET,
    }
}

/// What `code` (a `values` code) asks of a set: its different values, or its largest group with
/// one in common (CR 208.1, 305.6, 205.2a, 105.2, 201.2): one `COUNT_DISTINCT` over its
/// filter. The set a move left (CR 608.2c) is counted in its register, and one that needs a loop
/// guard (an owner, an excluded object, a dynamic comparison) is collected into a register
/// first.
fn distinct(code: u8, s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    if let ObjSet::Moved(k) = s {
        let reg = super::results::moved_reg(*k, t)?;
        return distinct_in(values::over(code, reg), &Filter::Any, c, t);
    }
    let mut sets = arms(s)
        .iter()
        .map(set_filter_owner)
        .collect::<Result<Vec<_>, _>>()?;
    // CR 608.2h: a card of the event's group may have left the zone it was put into.
    if sets.iter().any(|zs| zs.event_group) {
        return Err("engine:distinct values of the event's group".into());
    }
    if let [zs] = &sets[..]
        && zs.owner.is_none()
        && zs.guards.is_empty()
    {
        match zs.excluded[..] {
            [] => return distinct_in(code.into(), &zs.filter, c, t),
            // "Other" permanents: the source alone may be left out, by the op's own flag.
            [ObjRef::Source] => {
                return distinct_in((code | values::OTHER).into(), &zs.filter, c, t);
            }
            _ => {}
        }
    }
    let reg = super::sacrifice::free_set(t, "distinct values")?;
    let mark = t.next;
    let mut first = Some(format!("SET_OP s{reg}, s{reg}, #0"));
    for zs in &mut sets {
        // Wrong compile (scenario mutant): every player's objects are collected.
        if crate::toggle::on("distinct-set-ignores-whose") {
            (zs.owner, zs.guards) = (None, Vec::new());
        }
        each_of(zs, first.take(), c, t, |o, _, lines| {
            lines.push(format!("SET_ADD s{reg}, r{o}, #0"));
        })?;
        t.next = mark;
    }
    distinct_in(values::over(code, reg), &Filter::Any, c, t)
}

/// One `COUNT_DISTINCT` with index word `index` over `f`.
fn distinct_in(
    index: u16,
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let f = filter_ref(c, f, t)?;
    let d = t.reg()?;
    t.lines.push(format!("COUNT_DISTINCT r{d}, {f}, #{index}"));
    Ok(format!("r{d}"))
}

/// The number of seats in a set: one per seat the loop visits.
fn players(p: &PlayerSet, t: &mut Text<'_>) -> Result<String, Refusal> {
    let code = match p {
        PlayerSet::All => seats::ALL,
        PlayerSet::Opponents(PlayerRef::You) => seats::OPPONENTS,
        _ => return Err("engine:count of these players".into()),
    };
    let (acc, s) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ADD r{acc}, r{acc}, #1"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    }
    Ok(format!("r{acc}"))
}

/// A seat's life total (CR 119.1).
fn life(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    seat_read(p, prop::LIFE, t)
}

/// The number `x` that the engine keeps for the player `p`; a player who has no speed has 0
/// (CR 700.8a, 309.7, 702.179f).
fn own_number(x: &Expr, p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    let of = match x {
        // Wrong compile (scenario mutant, CR 702.179d): a speed never goes above its first.
        Expr::Speed(_) if crate::toggle::on("speed-is-always-one") => return Ok("#1".into()),
        Expr::Speed(_) => prop::SPEED,
        Expr::PartySize(_) => prop::PARTY,
        _ => prop::DUNGEONS_DONE,
    };
    seat_read(p, of, t)
}

/// `GET` of seat property `code` for the seat `p` names: a life total (CR
/// 119.1) or the size of a party (CR 700.8).
fn seat_read(p: &PlayerRef, code: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let seat = player(p, t)?;
    let v = t.reg()?;
    t.lines.push(format!("GET r{v}, {seat}, #{code}"));
    Ok(format!("r{v}"))
}

/// `GET`'s property code for the mana symbols of the colours in the mask held
/// in the operand's high byte (CR 700.5).
pub(crate) const PIPS: u16 = prop::PIPS as u16;

/// The mana symbols of the colours of `mask` in the mana cost of the event's object, as it is or
/// last was (CR 202.1, 608.2h); of any other set, refused.
fn mana_symbols(
    mask: u8,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if *s != ObjSet::EventGroup {
        return Err("engine:mana symbols".into());
    }
    prop_of(ObjRef::EventSubject, PIPS | u16::from(mask) << 8, c, t)
}

/// Devotion to the colours of `mask` (WUBRG bits 0 to 4; CR 700.5): the sum of
/// those colours' mana symbols over the permanents the controller controls.
fn devotion(mask: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let yours = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Controller(Relation::You)]),
    };
    let f = filter_ref(c, &set_filter_owner(&yours)?.filter, t)?;
    let (acc, o, v) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("GET r{v}, r{o}, #{}", PIPS | u16::from(mask) << 8));
    t.lines.push(format!("ADD r{acc}, r{acc}, r{v}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
    }
    Ok(format!("r{acc}"))
}

/// The effects whose amount a later `Expr::Performed(i)` reads, and where each
/// difference is held (CR 608.2c).
#[derive(Default)]
pub(super) struct Performed {
    /// Bit `i` set: a later instruction reads effect `i`'s amount.
    reads: u8,
    /// Bit `i` set: a step in effect `i` reads the amount of an earlier step of its own arm.
    inner: u8,
    /// The register holding the difference of each effect compiled so far.
    done: Vec<(usize, u8)>,
    /// The effect being compiled is a damage step whose rows say what it dealt ([`dealt`]).
    rows: bool,
    /// Where the lines after such a step begin: its frame holds what it dealt until the next one.
    hurt: Vec<(usize, usize)>,
    /// The reads are of a mode's own effects, by their place in the mode (CR 700.2a).
    mode: bool,
}

impl Performed {
    /// The reads of `b`'s effects.
    pub(super) fn new(b: &Body) -> Performed {
        let (mut reads, mut inner) = (0, 0);
        for (i, e) in b.effects.iter().enumerate() {
            let own = u32::try_from(i).ok().and_then(|i| 1u8.checked_shl(i));
            let of = targets::performed_mask(core::slice::from_ref(e));
            reads |= of & !own.unwrap_or(0);
            inner |= of & own.unwrap_or(0);
        }
        Performed {
            reads,
            inner,
            done: Vec::new(),
            rows: false,
            hurt: Vec::new(),
            mode: false,
        }
    }

    /// The reads of the mode `b`, whose effects are counted from its own first one (CR 608.2c,
    /// 700.2a), beside the amounts `outer` holds.
    pub(super) fn of_mode(b: &Body, outer: &Performed) -> Performed {
        Performed {
            done: outer.done.clone(),
            mode: true,
            ..Performed::new(b)
        }
    }

    /// Whether effect `i` of the list compiled is counted from the mode's own first one.
    pub(super) fn is_mode(&self) -> bool {
        self.mode
    }

    /// The step of `list`, an arm of effect `at`, whose amount a later step of it reads: the
    /// one before it that can be measured. A payment of any amount records its own.
    pub(super) fn arm(&self, list: &[Effect], at: usize) -> Result<Option<usize>, Refusal> {
        let bit = u32::try_from(at).ok().and_then(|i| 1u8.checked_shl(i));
        let bit = bit.unwrap_or(0) & self.inner;
        if bit == 0 {
            return Ok(None);
        }
        let reads = |e: &Effect| targets::performed_mask(core::slice::from_ref(e)) & bit != 0;
        let pays = |e: &Effect| pays_any(e);
        let one = super::affected::arm_step(list, reads, |e| pays(e) || measured(e))?;
        Ok(one.filter(|&i| !pays(&list[i])))
    }

    /// Drops the amount of the arm just compiled: another arm of the same effect has its own.
    pub(super) fn close_arm(&mut self) {
        self.done.pop();
    }

    /// Effect `i`'s amount is in register `r`: a payment of any amount holds
    /// its own (`routine::pay_any`), so nothing is measured.
    pub(super) fn record(&mut self, i: usize, r: u8) {
        self.done.push((i, r));
    }

    /// Whether a later step reads the amount of effect `i`.
    pub(super) fn wants(&self, i: usize) -> bool {
        i < 8 && self.reads & (1 << i) != 0
    }

    /// Whether a register `is` answers for holds a measured effect's amount.
    pub(super) fn holds(&self, is: impl Fn(u8) -> bool) -> bool {
        self.done.iter().any(|d| is(d.1))
    }

    /// One past the highest scalar register holding a measured effect's difference.
    pub(super) fn live_floor(&self) -> u8 {
        self.done.iter().map(|&(_, r)| r + 1).max().unwrap_or(0)
    }
}

/// Whether `e` keeps the number itself: a payment of any amount what it paid, a removal of as many
/// counters as chosen how many those were (CR 107.1b, 608.2c).
fn pays_any(e: &Effect) -> bool {
    match e {
        Effect::Pay(x) | Effect::PayMust(x) => super::pay_any::is(x),
        Effect::PickedCounters(x) => x.to.is_none(),
        _ => false,
    }
}

/// Whether the amount of step `e` can be read before and after it.
fn measured(e: &Effect) -> bool {
    counted(e).is_some() || measure(e).is_ok()
}

/// What effect `e` changes and which way: the sum of every seat's life total
/// (a life loss lowers it, a gain raises it) or the cards drawn this turn (a
/// draw raises it); `true` when it rises.
fn measure(e: &Effect) -> Result<bool, Refusal> {
    match e {
        Effect::LoseLife(..) | Effect::ExchangeLife(_, gx_ir::effect::LifeFor::Life(_)) => {
            Ok(false)
        }
        Effect::GainLife(..) | Effect::Draw(..) => Ok(true),
        // CR 120.3a: damage to a player lowers their life (marked damage on an
        // object is no life, so any other recipient refuses).
        Effect::Damage { to, .. } | Effect::DamageFrom { to, .. }
            if matches!(to, Recipient::Players(_)) =>
        {
            Ok(false)
        }
        Effect::Unpreventable(inner) => measure(inner),
        // A condition or a loop around one such effect: the sums show what it did.
        _ => within(e).map_or(Err("compile:performed amount".into()), measure),
    }
}

/// The one effect a condition or a loop over players holds.
fn within(e: &Effect) -> Option<&Effect> {
    match e {
        Effect::If { then: list, .. } => <&[Effect; 1]>::try_from(&list[..]).ok().map(|[x]| x),
        Effect::ForEachPlayer(x) => <&[Effect; 1]>::try_from(&x.body[..]).ok().map(|[x]| x),
        _ => None,
    }
}

/// What holds the counters an effect changes.
#[derive(Clone, Copy)]
enum Holder<'a> {
    One(ObjRef),
    /// The permanents together: a set may hold other objects after the effect than before it.
    Permanents,
    /// The objects picked before, which stay the same while their counters change.
    Picked(&'a ObjSet),
    /// One player (CR 122.1f).
    Player(PlayerRef),
}

/// The one object whose counters effect `e` changes, of which kind (`None`: every kind), and
/// whether it gains them. "Removed this way" is then the fall in what it holds, "put this way"
/// the rise, so an object that left, held fewer than asked or can have none counts what really
/// came off or on (CR 608.2c, 122.1). Counters are moved by a removal and a put together
/// (CR 122.5), so the fall is what moved. Of a set of permanents that gains some it is the rise in
/// what all permanents hold.
fn counted(e: &Effect) -> Option<(Holder<'_>, Option<Counter>, bool)> {
    let (on, k, up) = match e {
        Effect::AddCounters {
            on:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    ..
                },
            counter,
            ..
        } => return Some((Holder::Permanents, Some(*counter), true)),
        Effect::RemoveCounters(ObjSet::One(o), k, _) => (*o, Some(*k), false),
        Effect::RemoveCounters(s @ ObjSet::Moved(_), k, _) => {
            return Some((Holder::Picked(s), Some(*k), false));
        }
        Effect::LosePlayerCounters(PlayerSet::One(p), k) => {
            let k = (*k != Counter::EachKind).then_some(*k);
            return Some((Holder::Player(*p), k, false));
        }
        Effect::CountersWhole(ObjSet::One(o), Counter::EachKind, true) => (*o, None, false),
        // CR 122.1: whatever kind was picked, the total changes by that one counter.
        Effect::PickedCounter(x) => match x.on {
            // The counter goes on another object than the one it is picked from.
            _ if matches!(x.act, CounterAct::Missing(_)) => return None,
            CounterHolder::Object(o) => (o, None, x.act == CounterAct::Another),
            CounterHolder::Player(_) => return None,
        },
        Effect::MoveCounters { from, counter, .. } => (*from, Some(*counter), false),
        Effect::AddCounters {
            on: ObjSet::One(o),
            counter,
            ..
        } => (*o, Some(*counter), true),
        _ => return None,
    };
    Some((Holder::One(on), k, up))
}

/// One read of the counters on `on` into `acc`, added when `plus`, else taken
/// away. `regs` are the member's register (of all permanents) and the value register.
fn held(
    on: Holder<'_>,
    k: Option<Counter>,
    plus: bool,
    (acc, o, v): (u8, u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let op = if plus { "ADD" } else { "SUB" };
    let id = k.map_or(Ok(0), |k| match on {
        Holder::Player(_) => super::counter::seat_of(k),
        _ => super::counter::of(k, t.st),
    })?;
    let read = |on: String, lines: &mut Vec<String>| {
        lines.push(format!("COUNT_COUNTERS r{v}, {on}, #{id}"));
        lines.push(format!("{op} r{acc}, r{acc}, r{v}"));
    };
    match on {
        Holder::One(one) => {
            let one = super::guards::resolve_obj(one, t)?;
            read(one, &mut t.lines);
        }
        Holder::Player(p) => {
            let seat = super::player(&p, t)?;
            read(seat, &mut t.lines);
        }
        Holder::Picked(s) => {
            super::each_obj::each_obj_ops(s, (true, false, false), t, c, |o, lines| {
                // Scoped wrong compile (CR 608.2c): every object picked is one counter removed.
                if !crate::toggle::on("removed-counters-are-the-picks") {
                    read(o.to_owned(), lines);
                } else if plus {
                    lines.push(format!("ADD r{acc}, r{acc}, #1"));
                }
            })?;
        }
        Holder::Permanents => {
            let f = filter_ref(c, &Filter::Permanent, t)?;
            let head = t.pc();
            t.lines.push(String::new());
            read(format!("r{o}"), &mut t.lines);
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            super::flow::fill(t, head, format!("FOR_EACH_OBJ r{o}, {f}, #{end}"));
        }
    }
    Ok(())
}

/// Who draws in effect `e`, a draw or a condition or loop around one; a loop's own player stands for
/// the seats it visits.
fn drawers(e: &Effect) -> Option<PlayerSet> {
    match e {
        Effect::Draw(who, _) => Some(*who),
        Effect::ForEachPlayer(x) => match drawers(within(e)?)? {
            PlayerSet::One(PlayerRef::Bound(b)) if b == x.binding => Some(match x.seats {
                Seats::Opponents | Seats::OpponentsFromYou => PlayerSet::Opponents(PlayerRef::You),
                Seats::All | Seats::AllFromYou | Seats::Voters => PlayerSet::All,
            }),
            who => Some(who),
        },
        _ => drawers(within(e)?),
    }
}

/// Reads the cards `who` drew this turn into `acc`, by `op`: theirs alone, since a replacement may
/// have another player draw instead (CR 614.6).
fn draws(
    who: &PlayerSet,
    op: &str,
    (acc, s, v): (u8, u8, u8),
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant, CR 614.6): whoever drew.
    let anyone = crate::toggle::on("drawn-this-way-by-anyone");
    let (seat, id) = match who {
        PlayerSet::One(PlayerRef::You) => ("ctx.controller".to_owned(), tally::DRAWS),
        PlayerSet::Opponents(PlayerRef::You) if !anyone => {
            let head = t.pc();
            t.lines.push(String::new());
            t.lines
                .push(format!("GET_TALLY r{v}, r{s}, #{}", tally::DRAWS));
            t.lines.push(format!("{op} r{acc}, r{acc}, r{v}"));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_SEAT r{s}, #{}, #{end}", seats::OPPONENTS);
            }
            return Ok(());
        }
        PlayerSet::One(p) if !anyone => (super::player(p, t)?, tally::DRAWS),
        who if anyone || *who == PlayerSet::All => (
            "ctx.controller".to_owned(),
            tally::DRAWS | tally::EVERY_SEAT,
        ),
        // Every opponent but one, the opponents of somebody else, and any other part of the players.
        _ => return Err("engine:cards drawn this way by some players".into()),
    };
    t.lines.push(format!("GET_TALLY r{v}, {seat}, #{id}"));
    t.lines.push(format!("{op} r{acc}, r{acc}, r{v}"));
    Ok(())
}

/// Emits one read of the quantity effect `e` changes into `acc`, signed: the
/// sum of every seat's life total (a draw: [`draws`]) is added
/// when `plus`, else taken away. `regs` are the seat and value registers.
fn sum(e: &Effect, plus: bool, (acc, s, v): (u8, u8, u8), t: &mut Text<'_>) -> Result<(), Refusal> {
    let op = if plus { "ADD" } else { "SUB" };
    // CR 121.6, 702.52a: a card put into a hand in place of a draw was not drawn, and one drawn
    // may have left the hand again: the draws of the turn are read, not the hands.
    if let Some(who) = drawers(e) {
        return draws(&who, op, (acc, s, v), t);
    }
    if let Effect::ExchangeLife(p, gx_ir::effect::LifeFor::Life(_)) = e
        && !crate::toggle::on("exchange-life-measures-all-seats")
    {
        let seat = super::player(p, t)?;
        t.lines.push(format!("GET r{v}, {seat}, #{}", prop::LIFE));
        t.lines.push(format!("{op} r{acc}, r{acc}, r{v}"));
        return Ok(());
    }
    if let Some(one) = within(e) {
        return sum(one, plus, (acc, s, v), t);
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("GET r{v}, r{s}, #{}", prop::LIFE));
    t.lines.push(format!("{op} r{acc}, r{acc}, r{v}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{s}, #{}, #{end}", seats::ALL);
    }
    Ok(())
}

/// Opens effect `i`'s measure when a later instruction reads its amount: the
/// registers and the first read. `None` when none does.
pub(super) fn performed_before(
    e: &Effect,
    i: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(u8, u8, u8)>, Refusal> {
    t.performed.rows = false;
    if !t.performed.wants(i) {
        return Ok(None);
    }
    // CR 107.1b, 608.2c, 701.25a: it keeps the number it paid, or how many cards stayed on top.
    let surveils = matches!(e, Effect::Library(l) if matches!(**l, Library::Surveil(..)));
    if pays_any(e) || surveils {
        return Ok(None);
    }
    // CR 120.3, 608.2c: what a damage step dealt is what its rows say, whatever came of it.
    if super::flow::deals(e) {
        t.performed.rows = true;
        return Ok(None);
    }
    performed_open(e, c, t).map(Some)
}

/// Whether the damage step compiled now is read for what it dealt; asked once.
pub(super) fn asked(t: &mut Text<'_>) -> bool {
    core::mem::take(&mut t.performed.rows)
}

/// Keeps what the damage step just compiled dealt in all (CR 120.8, 608.2c), once its rows are there.
pub(super) fn dealt(t: &mut Text<'_>) -> Result<(), Refusal> {
    let (i, r) = (t.this_way.at, t.reg()?);
    t.lines
        .push(format!("GET r{r}, ctx.controller, #{}", prop::DEALT));
    t.performed.done.push((i, r));
    t.performed.hurt.push((i, t.lines.len()));
    Ok(())
}

/// `Expr::Hurt(i, p)`: read of the frame, so before another damage step.
fn hurt(i: u8, p: Option<&PlayerRef>, t: &mut Text<'_>) -> Result<String, Refusal> {
    let of = |h: &&(usize, usize)| h.0 == usize::from(i);
    let since = (t.performed.hurt.iter().rfind(of)).map(|h| h.1);
    let later = since.and_then(|n| t.lines.get(n..));
    let again = |l: &String| l.starts_with("COLLECT_NEXT ");
    if later.is_none_or(|l| l.iter().any(again)) {
        return Err("compile:players dealt damage".into());
    }
    let (who, code) = match p {
        Some(p) => (super::value::player(p, t)?, 1),
        None => ("ctx.controller".to_owned(), 2),
    };
    let r = t.reg()?;
    let word = u16::from(prop::DEALT) | code << 8;
    t.lines.push(format!("GET r{r}, {who}, #{word}"));
    Ok(format!("r{r}"))
}

/// The registers and the first read of the measure of effect `e`.
pub(super) fn performed_open(
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u8, u8, u8), Refusal> {
    let held_on = counted(e);
    let rises = held_on.is_none() && measure(e)?;
    let regs = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{}, #0", regs.0));
    match held_on {
        // The counters before a removal, to take those left from; before a put, to take from those after.
        // Test-only wrong compile (CR 608.2c): those that were there before a put are counted too.
        Some((_, _, true)) if crate::toggle::on("placed-counts-what-was-there") => {}
        Some((o, k, up)) => held(o, k, !up, regs, c, t)?,
        None => sum(e, !rises, regs, t)?,
    }
    Ok(regs)
}

/// Closes effect `i`'s measure: the second read, and the difference (never
/// below 0) in the register a later `Expr::Performed(i)` names.
pub(super) fn performed_after(
    e: &Effect,
    i: usize,
    regs: (u8, u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match counted(e) {
        Some((o, k, up)) => held(o, k, up, regs, c, t)?,
        None => sum(e, measure(e)?, regs, t)?,
    }
    t.lines.push(format!("MAX r{0}, r{0}, #0", regs.0));
    t.performed.done.push((i, regs.0));
    Ok(())
}

/// `Expr::Performed(i)`: the register holding what effect `i` did.
fn performed(i: u8, t: &Text<'_>) -> Result<String, Refusal> {
    // CR 107.1b, 603.12: a reflexive trigger's row reads the amount the
    // payment it follows paid, which `REFLEX` carried as `ctx.event_n`
    // (`reflexive::check` lets only that read through).
    if i == super::reflexive::CARRIED {
        return Ok("ctx.event_n".into());
    }
    t.performed
        .done
        .iter()
        .rfind(|d| d.0 == usize::from(i))
        .map(|d| format!("r{}", d.1))
        .ok_or_else(|| "compile:performed amount".into())
}

/// `GET` of the paid object's `p` while it is where it was paid, else the
/// number recorded at payment: `TEST rT, #battlefield, ctx.event_a`;
/// `JUMP_IF_NOT rT, #rec`; `GET rD, ctx.event_a, #p`; `JUMP #end`;
/// `rec: LOAD rD, ctx.x` (CR 608.2h, 400.7j).
fn paid_live(p: Prop, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    if p == Prop::StationPower && crate::toggle::on("station-paid-number-only") {
        c.x = true;
        let d = t.reg()?;
        t.lines.push(format!("LOAD r{d}, ctx.x"));
        return Ok(format!("r{d}"));
    }
    let there = t.paid_object.iter().copied().map(Filter::Zone).collect();
    let f = filter_ref(c, &Filter::AnyOf(there), t)?;
    let (live, d) = (t.reg()?, t.reg()?);
    c.x = true;
    t.lines.push(format!("TEST r{live}, {f}, ctx.event_a"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("GET r{d}, ctx.event_a, #{}", prop_code(p)));
    let jump = t.pc();
    t.lines.push(String::new());
    let rec = t.pc();
    t.lines.push(format!("LOAD r{d}, ctx.x"));
    let end = t.pc();
    super::flow::fill(t, skip, format!("JUMP_IF_NOT r{live}, #{rec}"));
    super::flow::fill(t, jump, format!("JUMP #{end}"));
    Ok(format!("r{d}"))
}
