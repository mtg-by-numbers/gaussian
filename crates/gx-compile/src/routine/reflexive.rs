//! `gx-compile::routine::reflexive`: the controller's reflexive trigger after
//! an instruction (CR 603.12): "you may sacrifice another creature. When you
//! do, destroy target creature an opponent controls".
//!
//! The trigger's targets and effects compile as one of the card's trigger
//! rows that is not printed (`layout::granted`, as a delayed trigger's,
//! `routine::delayed_trigger`), and the routine's effect table names it by a
//! `GrantTrigger` part ([`crate::effects::table_with`]), numbered with its
//! `ADD_EFFECT`, `DELAY` and `REFLEX` parts. `REFLEX #(PART | part)`
//! (`gx_prog::delayed::PART`) puts that row's trigger for the controller at
//! once; it goes on the stack the next time a player would receive priority
//! and takes its targets then (CR 603.12, 603.3d). The row's event is never
//! read.
//!
//! The trigger is put only when the instruction right before it was
//! performed:
//!
//! | Instruction | Ops after it | CR |
//! |---|---|---|
//! | a payment (`Pay`, `PayMust`) | the guard on the payment's result register; `REFLEX` | 118.12 |
//! | your choice sacrifice (`Sacrifice { players: One(You), set: Zone, one: true }`) | `COUNT_SET rD, sN, #0` over the set its `MOVE_SET` moved; the guard on `rD`; `REFLEX` | 701.21a |
//! | "sacrifice this" (`Sacrifice { players: One(You), set: One(Source), one: false }`) | the source goes into a set that `MOVE_SET` moves ([`sacrifice::one_counted`]); `COUNT_SET rD, sN, #0`; the guard; `REFLEX` | 701.21a, 614.1a |
//! | `Move(set, Exile \| Hand \| Graveyard \| LibraryTop \| LibraryBottom)` | the set's members into `sN`; `MOVE_SET sN`; `COUNT_SET rD, sN, #0` (a member a replacement sent elsewhere is dropped); the guard; `REFLEX` | 400.3, 614.1a |
//! | `Mill(One(p), n)` | `TAKE_TOP sN, seat, n`; `COUNT_SET rD, sN, #0` (a card a replacement sends elsewhere was milled too); `MOVE_SET sN`, the graveyard in library order, cause mill ([`mill_this_way::emit`]); the whole number ([`whole`]); the guard; `REFLEX` | 701.17a to 701.17c |
//! | `Discard(Cards { players: One(You) })` | `COUNT` of the cards in every hand before and after the discard; `SUB`, `MAX rD, rD, #0` (the cards that left); the whole number ([`whole`]); the guard; `REFLEX` | 701.9a |
//!
//! | a sacrifice or discard of one object of yours whose power, toughness or mana value the trigger reads (`Sum(p, Moved(CARRIED))`) | `GET` of it out of the set before its `MOVE_SET` ([`super::results::carry`]); `REFLEX` with the number as its amount | 603.12, 608.2h |
//! | `Draw(One(p), n)` | the player's draws of the turn before and after; `SUB`; the whole number ([`whole`]); the guard; `REFLEX` | 121.2, 121.6 |
//! | `CreateTokens(k)` | `COLLECT_NEXT s0` ahead of the creation ops; `SET_OP s0, s0, #0x80` (the tokens made as the creation before it says); `COUNT_SET rD, s0, #0`; the guard; `REFLEX` | 111.1, 614.6 |
//! | `CreateTokens(k)` of one token | the same, and `FOR_EACH_IN` over `s0`: one `REFLEX` for each; "that token" is the one alone | 111.1, 603.12a, 614.6 |
//! | `Library(Surveil \| Scry(You, Fixed(n)))` | the `SURVEIL` or `SCRY`; `LOAD rD, #1`, or `#0` for `n <= 0` (done even with an empty library); the guard; `REFLEX` | 701.22b, 701.22d, 701.25c, 701.25d |
//! | `Library(Shuffle(One(You)))` | `SHUFFLE ctx.controller`; `LOAD rD, #1`; the guard; `REFLEX` | 701.24a |
//! | `KeywordAct(Connive(o, Fixed(n)))` | the connive; `LOAD rD, #1` (a permanent connives even if some of it was impossible); the guard; `REFLEX` | 701.50f |
//! | `AddMana` / `AddManaMore` / `AddManaCounted` | `POOL_COUNT` before and after; `SUB`, `MAX rD, rD, #0`; the guard; `REFLEX` | 106.3 |
//! | `Damage { to: Players(One(p)), .. }` | `GET LIFE` before and after; `SUB`, `MAX rD, rD, #0`; the guard; `REFLEX` | 120.3a |
//! | `PickedCounter` that removes from an object | as `RemoveCounters` of one, the counts being of every kind (kind 0) | 122.1, 608.2d |
//! | `RemoveCounters(One(o), k, n)` | `COUNT_COUNTERS` before and after; `SUB`; the whole number ([`whole`]); the guard; `REFLEX` | 122.1, 608.2d |
//! | `AddCounters { on: One(Source), .. }` | `COUNT_COUNTERS` before and after; `SUB`; `LE #1`; the guard; `REFLEX` | 122.1, 603.12 |
//! | a die roll ([`super::dice`]) | `ROLL rD`; the guard on `rD`; `REFLEX` with the result as its amount | 706.4, 603.12 |
//! | `Attach { to }` | `COUNT` of what is attached to `to` before and after; `SUB`; the guard; `REFLEX` | 701.3a, 701.3b |
//! | `Tap(One(o))` | `TEST` untapped before, `TAP`, `TEST` tapped after, `MUL`; the guard; `REFLEX` | 701.26a |
//! | `May` of `ChooseAct { You, Tap, n > 1 }` or `ChooseCards { You, your graveyard, Exile, n > 1, not "up to" }` | the optional payment it stands for ([`chosen_payment`]): `TapUntapped { n }` or `Move { n, Exile }`, then as a payment; offered only if it can be paid in full, so N or nothing | 118.12, 608.2d |
//! | `May` of `ChooseMove { You }`, `ChooseAct { You, Move, n: 1 }` or `ChooseCards { You, n: 1 }` | the pick list of at most one (`flow::try_may_pick`); `COUNT_SET` of the moved set; the guard; `REFLEX` | 608.2d |
//!
//! A step that a reflexive trigger follows compiles through [`step`], which
//! leaves the register that says it was done in `Text::done`. Every other kind
//! stays refused (`engine:reflexive after <kind>`).
//!
//! The guard is `JUMP_IF rK, #reflex`, `JUMP #end`, so a dead register puts
//! nothing. "Sacrifice this" is not read: its controller test still holds
//! once the source has left the battlefield, so it does not say whether the
//! sacrifice was done.
//!
//! A body that reads the first trigger's event group ("put a counter on that
//! creature", `ObjSet::EventGroup`, `ObjRef::EventSubject`) compiles when the first trigger's event is
//! a single event that names an object: `REFLEX` carries that object into the
//! trigger as its one-member group ([`reads_event_group`]; the row that owns
//! the routine refuses a batch or an event without an object).
//!
//! A body about the objects the instruction before it moved or made (`Body::carries`) compiles after
//! every instruction that leaves its set (`super::results`): `COUNT_SET rD, sN, #0`; the guard;
//! `REFLEX #(PART | part), #(N + 1)`. The live objects of that set go along as the trigger's event
//! group, and with none of them there is no trigger (CR 603.12, 608.2c), but after an amass (CR 701.47b).
//!
//! Refused: a trigger after any instruction but the one right before it
//! (`compile:reflexive index`), after another kind of instruction
//! (`engine:reflexive after <kind>`), or whose body reads a value bound outside
//! it (`compile:reflexive reads outer`: its own routine has none).

use super::mill_this_way;
use super::reflexive_counter::{added, of_those, removed_counters, whole};
use super::sacrifice::{free_set, one_counted, record_this_way};
use super::{Compiled, Text, targets};
use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::Granted;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::arith::{Expr, History};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::discard::Discard;
use gx_ir::effect::{
    Body, Carries, ChooseAct, ChooseActKind, CounterAct, CounterHolder, Destination, Effect,
    KeywordAct, PickedCounter, Recipient,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::Library;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::delayed::PART;
use gx_prog::filter::prop;

/// The `Expr::Performed` index a reflexive trigger's body reads for what the
/// instruction it follows performed ("that much"); `gx-front`
/// `lower::lanes::m1_t12` writes it. No effect list is that long, so it never
/// names an effect of the body itself. As the instruction a trigger follows it is none: the trigger
/// is put wherever its effect is reached (CR 603.12a).
pub const CARRIED: u8 = u8::MAX;

/// Whether `v` is a number of the set at [`CARRIED`], the cards the instruction before the trigger
/// moved: the greatest of a property, how many different ones, or how many pass a filter.
pub(super) fn of_the_moved(v: &Value) -> bool {
    match v {
        Value::Count(s) => matches!(**s, ObjSet::MovedWhere(CARRIED, _)),
        Value::Expr(e) => matches!(
            **e,
            Expr::Most(_, ObjSet::Moved(CARRIED)) | Expr::Distinct(ObjSet::Moved(CARRIED), _)
        ),
        _ => false,
    }
}

/// `v` ([`of_the_moved`]) of the set of effect `at`.
fn of_effect(mut v: Value, at: u8) -> Value {
    match &mut v {
        Value::Count(s) => {
            if let ObjSet::MovedWhere(k, _) = &mut **s {
                *k = at;
            }
        }
        Value::Expr(e) => {
            if let Expr::Most(_, ObjSet::Moved(k)) | Expr::Distinct(ObjSet::Moved(k), _) = &mut **e
            {
                *k = at;
            }
        }
        _ => {}
    }
    v
}

thread_local! {
    /// Set while [`row`] compiles a reflexive trigger's row: its body may read
    /// the first trigger's event group, which `REFLEX` carries (CR 603.12).
    static IN_ROW: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
    /// Set while that row is the text followed in place of an object's event, which names the object
    /// (CR 614.6).
    static NAMES_REPLACED: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

/// Runs `f`, which compiles the row ([`row`]) of a text in place of an event of an object.
pub(crate) fn in_place<T>(f: impl FnOnce() -> T) -> T {
    let was = NAMES_REPLACED.with(|c| c.replace(true));
    let r = f();
    NAMES_REPLACED.with(|c| c.set(was));
    r
}

/// Whether the trigger row about to compile is a reflexive trigger's row
/// ([`row`]), and whether it is one of [`in_place`]. Clears the marks, so a row compiled inside that
/// one (the trigger a token it creates grants, CR 111.1, 603.2) is an ordinary row again.
/// Taken before the row's body compiles.
pub(crate) fn take_in_row() -> (bool, bool) {
    let replaced = NAMES_REPLACED.with(|c| c.replace(false));
    (IN_ROW.with(|c| c.replace(false)), replaced)
}

/// Whether a reflexive trigger in `list` (nested lists included) reads the
/// group of the event that triggered the routine, or the one object in it (CR 603.12, 603.2); the
/// routine's own row must then carry that group.
pub(crate) fn reads_event_group(list: &[Effect]) -> bool {
    crate::walk::all(list)
        .into_iter()
        .any(|e| matches!(e, Effect::Reflexive { body, .. } if body.carries == Carries::Nothing && reads_event(body)))
}

/// Whether the body of a reflexive trigger reads the first trigger's event: its group, or the one object in it.
fn reads_event(b: &Body) -> bool {
    targets::reads_event_group(b) || targets::reads_event_object(b)
}

/// Refuses `list` (and every list nested in it) when a reflexive trigger in
/// it is not one this module compiles: it follows the instruction it names,
/// that instruction says whether it was performed, and its body is its own.
pub(super) fn check(list: &[Effect]) -> Result<(), Refusal> {
    let found = crate::walk::all(list)
        .into_iter()
        .filter(|e| matches!(e, Effect::Reflexive { .. }))
        .count();
    if checked(list)? != found {
        return Err("compile:reflexive index".into());
    }
    Ok(())
}

/// The reflexive trigger `e` is, or puts under a condition of its own ("when you discard a
/// nonland card this way", CR 603.12): the index it follows and its body.
pub(super) fn trigger(e: &Effect) -> Option<(u8, &Body)> {
    match e {
        Effect::Reflexive { after, body } => Some((*after, body)),
        Effect::If {
            then, otherwise, ..
        } if otherwise.is_empty() => match then.as_slice() {
            [Effect::Reflexive { after, body }] => Some((*after, body)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `body`, a reflexive trigger after instruction `before`, reads only what the trigger
/// takes along (CR 603.12, 608.2h).
fn reads_only_what_goes_along(body: &Body, before: &Effect) -> Result<(), Refusal> {
    // CR 107.1c, 603.12: "that much" is the amount the payment of
    // any amount the trigger follows paid ([`CARRIED`]); no other
    // instruction hands its amount over.
    let any = matches!(before, Effect::Pay(x) | Effect::PayMust(x) if super::pay_any::is(x))
        || matches!(before, Effect::Discard(x) if picked(x))
        || chosen_any(before)
        || matches!(
            before,
            Effect::SacrificeAny {
                players: PlayerSet::One(PlayerRef::You),
                ..
            }
        )
        || super::dice::is(before)
        || super::sticker::is(before);
    if targets::reads_carried(body) && !any {
        return Err("compile:reflexive reads outer".into());
    }
    if targets::carried_prop(body)?.is_some() && !moves_one(before) {
        return Err("engine:reflexive number of several".into());
    }
    if targets::carried_number(body)?.is_some() && !discards(before) {
        return Err("engine:reflexive number of several".into());
    }
    // The first trigger's event group is carried by `REFLEX`; the
    // row that owns this routine checks its event has one.
    if targets::reads_outer(body) {
        return Err("compile:reflexive reads outer".into());
    }
    // The stack object keeps the shares where it would keep the group.
    if body.divided.is_some() && reads_event(body) {
        return Err("engine:reflexive shares beside an event's object".into());
    }
    Ok(())
}

/// Checks the reflexive triggers of `list` and its nested lists, as
/// [`crate::walk::all`] visits them; returns how many it checked.
fn checked(list: &[Effect]) -> Result<usize, Refusal> {
    let mut n = 0;
    for (j, e) in list.iter().enumerate() {
        n += match e {
            // CR 603.12a: it waits for the condition around it, and only the object of the first trigger's
            // event goes along with it, as with any other ([`reads_event_group`]).
            Effect::Reflexive {
                after: CARRIED,
                body,
            } => {
                if targets::carried_prop(body)?.is_some()
                    || targets::carried_number(body)?.is_some()
                    || targets::reads_outer(body)
                {
                    return Err("compile:reflexive reads outer".into());
                }
                1
            }
            _ if let Some((after, body)) = trigger(e).filter(|x| x.0 != CARRIED) => {
                let before = j.checked_sub(1).and_then(|i| list.get(i));
                let before = before
                    .filter(|_| usize::from(after) + 1 == j)
                    .ok_or("compile:reflexive index")?;
                if body.carries != Carries::Done {
                    performed(before)?;
                }
                reads_only_what_goes_along(body, before)?;
                1
            }
            Effect::If {
                then, otherwise, ..
            } => checked(otherwise)? + checked(then)?,
            // "Any number" may be none, and the trigger comes for none too (CR 107.1c). A no beside
            // it would be a second way to choose none, without the trigger.
            Effect::May(steps) if taps_any(steps) => {
                return Err("compile:reflexive after an optional tap of any number".into());
            }
            Effect::May(steps)
            | Effect::MayBy(_, steps)
            | Effect::MayOnceEachTurn(steps)
            | Effect::GainControlThen(_, _, steps) => checked(steps)?,
            Effect::ChooseOne(arms)
            | Effect::MayElse(arms)
            | Effect::MayCast(arms)
            | Effect::MayByElse(_, arms) => checked(&arms[0])? + checked(&arms[1])?,
            Effect::ChooseAmong(lists)
            | Effect::ChooseSubset(lists)
            | Effect::ChooseAmongBy(_, lists) => {
                lists.iter().map(|l| checked(l)).sum::<Result<_, _>>()?
            }
            Effect::ForEachPlayer(x) => checked(&x.body)?,
            Effect::ForEachObject(x) => checked(&x.body)?,
            Effect::Modal(m) => m
                .modes
                .iter()
                .map(|(_, l)| checked(l))
                .sum::<Result<_, _>>()?,
            Effect::ModalPick(p) => p
                .modal
                .modes
                .iter()
                .map(|(_, l)| checked(l))
                .sum::<Result<_, _>>()?,
            Effect::ModalWeighted(p) => p
                .pick
                .modal
                .modes
                .iter()
                .map(|(_, l)| checked(l))
                .sum::<Result<_, _>>()?,
            _ => 0,
        };
    }
    Ok(n)
}

/// Whether `steps` start with a tap of any number of things.
fn taps_any(steps: &[Effect]) -> bool {
    matches!(steps, [Effect::Tap(ObjSet::ChosenUpTo(x)), _, ..] if x.n == u8::MAX)
}

/// The optional payment a choice of several of your own things stands for when
/// "when you do" follows it (CR 118.12, 603.12, 608.2d): N untapped permanents
/// tapped or N cards of your graveyard exiled, N or nothing, never fewer.
pub(super) fn chosen_payment(e: &Effect) -> Option<Pay> {
    let part = match e {
        Effect::ChooseAct(x)
            if x.player == PlayerRef::You
                && x.n > 1
                && x.act == ChooseActKind::Tap
                && matches!(
                    x.set,
                    ObjSet::Zone {
                        zone: Zone::Battlefield,
                        players: None,
                        ..
                    }
                ) =>
        {
            // Test-only wrong compile: one fewer than the text asks (CR 608.2d).
            let count = x.n - u8::from(crate::toggle::on("tap-fewer-than-asked"));
            CostPart::TapUntapped {
                count,
                set: x.set.clone(),
            }
        }
        Effect::ChooseCards(x)
            if x.player == PlayerRef::You
                && x.n > 1
                && !x.upto
                && x.to == Some(Destination::Exile)
                && matches!(
                    x.set,
                    ObjSet::Zone {
                        zone: Zone::Graveyard,
                        players: Some(PlayerSet::One(PlayerRef::You)),
                        ..
                    }
                ) =>
        {
            CostPart::Move {
                set: x.set.clone(),
                count: x.n,
                to: Destination::Exile,
            }
        }
        _ => return None,
    };
    // Test-only wrong compile: the trigger comes with nothing paid (CR 118.12).
    let parts = if crate::toggle::on("when-you-do-without-the-tap") {
        vec![]
    } else {
        vec![part]
    };
    Some(Pay {
        cost: Cost { parts },
    })
}

/// The steps "you may <choice of N>. When you do, ..." compiles as: the
/// payment `pay`, then the trigger `refl`.
pub(super) fn folded(pay: Pay, refl: &Effect) -> Vec<Effect> {
    // Test-only wrong compile: the trigger is put at once and the payment is
    // made as it resolves, after its target was chosen (CR 603.12, 603.3d).
    if let (true, Effect::Reflexive { after, body }) =
        (crate::toggle::on("when-you-do-target-too-early"), refl)
    {
        let mut body = body.clone();
        body.effects.insert(0, Effect::Pay(Box::new(pay)));
        let free = Effect::Pay(Box::new(Pay {
            cost: Cost::default(),
        }));
        return vec![
            free,
            Effect::Reflexive {
                after: *after,
                body,
            },
        ];
    }
    vec![Effect::Pay(Box::new(pay)), refl.clone()]
}

/// Whether instruction `e` moves one object of yours, or none: a permanent you choose to
/// sacrifice or a card you choose to discard. A trigger after it takes along the power,
/// toughness or mana value that object had (CR 603.12, 608.2h).
fn moves_one(e: &Effect) -> bool {
    match e {
        Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::Zone { .. },
            one: true,
        } => true,
        Effect::Discard(x) => matches!(
            **x,
            Discard::Cards {
                players: PlayerSet::One(PlayerRef::You),
                count: Value::Fixed(1),
                random: false,
            } | Discard::Picked {
                player: PlayerRef::You,
                n: 1,
                ..
            }
        ),
        _ => false,
    }
}

/// Whether `e` is a discard of so many cards you choose: they are left in a set (CR 701.9a).
fn discards(e: &Effect) -> bool {
    matches!(e, Effect::Discard(x) if matches!(
        **x,
        Discard::Cards {
            players: PlayerSet::One(PlayerRef::You),
            count: Value::Fixed(_),
            random: false,
        }
    ))
}

/// Whether `e` taps the untapped permanents or moves the objects its player chooses, any number
/// of them (CR 608.2d): the picks say whether it was done and how many it was done to.
fn chosen_any(e: &Effect) -> bool {
    match e {
        Effect::Tap(ObjSet::ChosenUpTo(x)) => {
            matches!(&x.set, ObjSet::Zone { filter, .. } if untapped(filter))
        }
        Effect::Move(ObjSet::ChosenUpTo(_) | ObjSet::Moved(gx_ir::effect::KEPT..), d) => {
            move_code(*d).is_some()
        }
        _ => false,
    }
}

/// Whether `f` holds only for untapped permanents.
fn untapped(f: &Filter) -> bool {
    match f {
        Filter::Not(g) => **g == Filter::Tapped,
        Filter::AllOf(v) => v.iter().any(untapped),
        _ => false,
    }
}

/// Whether the discard `x` is of cards picked as it is made ([`Discard::Picked`]).
const fn picked(x: &Discard) -> bool {
    matches!(x, Discard::Picked { .. })
}

/// Whether instruction `e` is a token creation or mana addition whose performance is tracked.
const fn performed_creation_or_mana(e: &Effect) -> bool {
    matches!(
        e,
        Effect::CreateTokens(_)
            | Effect::TokensEnter(_)
            | Effect::AddMana(_)
            | Effect::AddManaMore(_)
            | Effect::AddManaMarked(..)
            | Effect::AddManaCounted { .. }
            | Effect::AddManaCountedEach { .. }
            | Effect::AddManaDifferent(_)
            | Effect::AddManaEachColour(_)
            | Effect::AddManaDifferentMore(_)
    )
}

/// Whether `x` moves the one permanent you pick to a zone a "when you do" can follow (CR 608.2d).
pub(super) fn moves_picked(x: &ChooseAct) -> bool {
    let there = matches!(x.act, ChooseActKind::Move(d) if move_code(d).is_some());
    there && x.n == 1 && x.player == PlayerRef::You
}

/// Refuses instruction `e` when its performance is not one this module reads.
fn performed(e: &Effect) -> Result<(), Refusal> {
    let chosen = chosen_payment(e).is_some() || chosen_any(e);
    let one = performed_on_one(e) || performed_creation_or_mana(e);
    if one || chosen || super::dice::is(e) || super::sticker::is(e) || attaches_each(e).is_some() {
        return Ok(());
    }
    match e {
        Effect::ChooseMove {
            player: PlayerRef::You,
            ..
        } => Ok(()),
        Effect::ChooseAct(x) if moves_picked(x) => Ok(()),
        Effect::ChooseCards(x) if x.player == PlayerRef::You && x.n == 1 && x.to.is_some() => {
            Ok(())
        }
        Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::Zone { .. },
            one: true,
        }
        | Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::One(ObjRef::Source | ObjRef::GrantingObject),
            one: false,
        }
        | Effect::SacrificeAny {
            players: PlayerSet::One(PlayerRef::You),
            ..
        }
        | Effect::Pay(_)
        | Effect::PayMust(_)
        | Effect::PayPerCounter(..)
        | Effect::Mill(PlayerSet::One(_), _)
        | Effect::Draw(PlayerSet::One(_), _)
        | Effect::Damage {
            to: Recipient::Players(PlayerSet::One(_)),
            ..
        } => Ok(()),
        Effect::Move(_, d) if move_code(*d).is_some() => Ok(()),
        // CR 701.50f: it connives even if some or all of its steps were impossible.
        Effect::KeywordAct(x) if matches!(**x, KeywordAct::Connive(_, Value::Fixed(_))) => Ok(()),
        Effect::Library(x)
            if matches!(
                **x,
                Library::Surveil(PlayerRef::You, Value::Fixed(_))
                    | Library::Scry(PlayerRef::You, Value::Fixed(_))
                    | Library::Shuffle(PlayerSet::One(PlayerRef::You))
            ) =>
        {
            Ok(())
        }
        Effect::Discard(x)
            if matches!(
                **x,
                Discard::Cards {
                    players: PlayerSet::One(PlayerRef::You),
                    random: false,
                    ..
                } | Discard::Picked {
                    player: PlayerRef::You,
                    ..
                }
            ) =>
        {
            Ok(())
        }
        _ => {
            let d = format!("{e:?}");
            let kind = d.split([' ', '(', '{']).next().unwrap_or("");
            Err(format!("engine:reflexive after {kind}"))
        }
    }
}

/// What `e` attaches each of a set to, one after the other (CR 701.3a): "attach any number of target
/// Equipment you control to target creature".
fn attaches_each(e: &Effect) -> Option<ObjRef> {
    match e {
        Effect::ForEachObject(x) => match x.body.as_slice() {
            [
                Effect::Attach {
                    to: to @ (ObjRef::Source | ObjRef::Target(_)),
                    ..
                },
            ] => Some(*to),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `e` acts on one permanent where it is, in a way a line can measure (CR 122.1, 701.3a, 701.26a).
fn performed_on_one(e: &Effect) -> bool {
    matches!(
        e,
        Effect::RemoveCounters(ObjSet::One(ObjRef::Source | ObjRef::Target(_)), _, _)
            | Effect::PickedCounter(PickedCounter {
                on: CounterHolder::Object(ObjRef::Source | ObjRef::Target(_)),
                act: CounterAct::Remove,
            })
            | Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                ..
            }
            | Effect::Tap(ObjSet::One(ObjRef::Source | ObjRef::Target(_)))
            | Effect::Attach {
                to: ObjRef::Source | ObjRef::Target(_),
                ..
            }
    )
}

/// The public zone instruction `e` moves the ability's source itself to
/// ("sacrifice this", "exile this"), when it does (CR 400.7, 701.21a).
pub(crate) fn source_moved_to(e: &Effect) -> Option<Zone> {
    match e {
        Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::One(ObjRef::Source),
            one: false,
        }
        | Effect::Move(ObjSet::One(ObjRef::Source), Destination::Graveyard) => {
            Some(Zone::Graveyard)
        }
        Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile) => Some(Zone::Exile),
        _ => None,
    }
}

/// `f` with every "this object" test made a test of the card the source
/// became (CR 400.7: once the source has left, "another" means not that card).
fn source_card(f: &mut Filter) {
    match f {
        Filter::SameObject(r @ ObjRef::Source) => *r = ObjRef::SourceCard,
        Filter::AllOf(fs) | Filter::AnyOf(fs) => fs.iter_mut().for_each(source_card),
        Filter::Not(f) => source_card(f),
        _ => {}
    }
}

/// Compiles reflexive trigger `body` onto the card's unprinted rows
/// `granted` and returns its index there (the part [`line`] names). `moved`
/// is the public zone the instruction it follows moved the source to
/// ([`source_moved_to`]): its targets' "another" then excludes the card the
/// source became there, not the object that left (CR 400.7, 603.12).
pub(crate) fn row(
    body: &Body,
    moved: Option<Zone>,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<u8, Refusal> {
    // Never read: `REFLEX` puts the row's trigger itself (CR 603.12).
    let event = TriggerEvent::Step {
        step: Step::End,
        players: PlayerSet::One(PlayerRef::You),
    };
    let mut body = body.clone();
    if let Some(r) = body.read.as_mut().filter(|r| of_the_moved(&r.max)) {
        r.max = Value::Expr(Box::new(Expr::Performed(CARRIED)));
    }
    if moved.is_some() {
        body.targets
            .iter_mut()
            .for_each(|t| source_card(&mut t.filter));
    }
    let a = Ability::Triggered { event, body };
    let was = IN_ROW.with(|c| c.replace(true));
    let r = crate::layout::granted::compile(&a, st, granted);
    IN_ROW.with(|c| c.set(was));
    r
}

/// Compiles the reflexive trigger of the instruction just compiled (effect
/// `after` of its list, [`check`]) into `t`: the guard on its performance,
/// then `REFLEX`.
pub(super) fn line(
    after: u8,
    body: &Body,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let part = crate::effects::next_part(t)?;
    let each = core::mem::take(&mut t.for_each);
    let done = match t.done.take() {
        _ if after == CARRIED => {
            // CR 603.12a, 120.10: the one number such a trigger takes along is the excess damage it waited for.
            if targets::reads_carried(body) && !crate::toggle::on("excess-when-number-lost") {
                t.carry = Some(super::excess::only(t)?);
            }
            let r = t.reg()?;
            t.lines.push(format!("LOAD r{r}, #1"));
            r
        }
        // `step`: the register of a move, a discard or a sacrifice of this.
        Some(k) => k,
        None => done_by_last(body, c, t)?,
    };
    let done = format!("r{done}");
    // The object that a text behind damage is about goes along by itself, as an event's own one does.
    let along = match body.carries {
        Carries::Done if after != CARRIED => {
            let s = super::results::set_at(usize::from(after), true, t)?;
            format!(", #{}", s + 1)
        }
        Carries::Object(o) => {
            let s = free_set(t, "reflexive object")?;
            let o = super::resolve_obj(o, t)?;
            t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
            t.lines.push(format!("SET_ADD s{s}, {o}, #0"));
            format!(", #{}", s + 1)
        }
        _ => String::new(),
    };
    // CR 603.12, 603.2: "that player" of the first trigger's event goes along (`gx-core` `exec::delay`), so
    // that event has to name one.
    t.reads_event_subject |= targets::reads_event_player(body);
    // CR 603.12, 603.2: "that much" of the first trigger's event goes along.
    if targets::reads_event_amount(body) {
        c.reads_event_amount = true;
        let r = t.reg()?;
        t.lines.push(format!("ADD r{r}, ctx.event_n, #0"));
        t.carry = Some(r);
    }
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"):
    // the trigger is put although nothing was performed.
    let guard = !crate::toggle::on("reflexive-unguarded");
    let at = t.lines.len();
    if guard {
        // A dead register (a source that left) takes neither jump's branch
        // to the trigger: the guard fails closed.
        t.lines.push(format!("JUMP_IF {done}, #{}", at + 2));
        t.lines.push(String::new());
    }
    // Test-only wrong compile: no trigger is put.
    if !crate::toggle::on("reflexive-dropped") {
        let part = u16::try_from(part).map_err(|_| "engine:effect count")?;
        // CR 107.1b: the amount a payment of any amount paid rides in the row.
        if t.carry.is_some_and(|a| a > 7) {
            return Err("engine:reflexive amount register".into());
        }
        let carried = t.carry.take().map_or(0, |a| {
            gx_prog::delayed::AMOUNT | u16::from(a) << gx_prog::delayed::AMOUNT_SHIFT
        });
        let word = PART | carried | part;
        if each {
            for_each(word, (body.carries == Carries::Done, &along), t)?;
        } else {
            t.lines.push(format!("REFLEX #{word}{along}"));
        }
    }
    if guard {
        t.lines[at + 1] = format!("JUMP #{}", t.lines.len());
    }
    Ok(())
}

/// `REFLEX #word` for each member of `s0`, the tokens an instruction for one token made (CR 603.12a); `own`: it takes
/// along that token by itself, else what `along` says ("that creature", which is no token made).
fn for_each(word: u16, (own, along): (bool, &str), t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    let r = t.reg()?;
    let own = if own {
        Some(free_set(t, "reflexive object")?)
    } else {
        None
    };
    let head = t.lines.len();
    t.lines.push(String::new());
    match own {
        Some(s) => t.lines.extend([
            format!("SET_OP s{s}, s{s}, #0"),
            format!("SET_ADD s{s}, r{r}, #0"),
            format!("REFLEX #{word}, #{}", s + 1),
        ]),
        None => t.lines.push(format!("REFLEX #{word}{along}")),
    }
    t.lines.push(format!("NEXT #{head}"));
    t.lines[head] = format!("FOR_EACH_IN r{r}, s0, #{}", t.lines.len());
    t.next = mark;
    Ok(())
}

/// Keeps whether the first step of a "you may", just written, was done, for the trigger with a condition of
/// its own that `rest` starts with (CR 603.12): the lines of that condition come between.
pub(super) fn first_of_may(
    rest: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Some(e @ Effect::If { .. }) = rest.first()
        && let Some((0, body)) = trigger(e)
        && t.done.is_none()
    {
        t.done = Some(done_by_last(body, c, t)?);
    }
    Ok(())
}

/// The register that says whether the line just written did anything: a payment or a set's move.
fn done_by_last(body: &Body, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let last = t.lines.last().map_or("", String::as_str);
    let reg = |s: &str| s.split(',').next().and_then(|n| n.parse::<u8>().ok());
    if let Some(k) = last.strip_prefix("PAY_COST r").and_then(reg) {
        // CR 118.12: the payment's register is 1 when it was paid.
        return Ok(k);
    }
    // CR 701.61a: a paid forage is recorded behind its payment, over the same register.
    if let [.., paid, act] = t.lines.as_slice()
        && act.starts_with("DESIGNATE ")
        && let Some(k) = paid.strip_prefix("JUMP_IF_NOT r").and_then(reg)
    {
        return Ok(k);
    }
    let s = last
        .strip_prefix("MOVE_SET s")
        .and_then(reg)
        .ok_or("compile:reflexive index")?;
    // CR 603.12, 608.2h: the number goes with the trigger as the object had it before it moved.
    // Scenario mutant: read once it is a card in the graveyard.
    if let Some(p) = targets::carried_prop(body)? {
        let late = crate::toggle::on("sacrificed-read-after-move");
        let moves = if late { None } else { t.lines.pop() };
        let at = t.lines.len();
        t.carry = Some(super::results::carry(s, p, t)?);
        if moves.is_some() {
            t.lines.extend(moves);
            super::results::line_moved(at, t);
        }
    }
    let numbered = targets::carried_number(body)?.is_some();
    if numbered && !super::results::has_set(t.this_way.at, t) {
        super::results::record_carried(t);
    }
    // CR 701.21a: the set holds what was sacrificed.
    let d = t.reg()?;
    t.lines.push(format!("COUNT_SET r{d}, s{s}, #0"));
    // CR 603.12: "that many" is how many cards the pick discarded.
    t.carry = targets::reads_carried(body).then_some(d).or(t.carry.take());
    // Test-only wrong compile (CR 608.2h): it takes along how many there were.
    if crate::toggle::on("carried-number-is-the-count") && numbered {
        t.carry = Some(d);
    } else if let Some(v) = targets::carried_number(body)? {
        let at = u8::try_from(t.this_way.at).map_err(|_| "engine:effect count")?;
        t.carry = Some(kept_number(&of_effect(v, at), c, t)?);
    }
    Ok(d)
}

/// The register that holds the number `v`.
fn kept_number(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let n = super::amount(v, c, t)?;
    if let Some(r) = n.strip_prefix('r').and_then(|r| r.parse().ok()) {
        return Ok(r);
    }
    let r = t.reg()?;
    t.lines.push(format!("LOAD r{r}, {n}"));
    Ok(r)
}

/// The `MOVE_SET` zone and cause operands of a move to `d` that a reflexive
/// trigger can follow (CR 400.3); `None` for any other destination.
const fn move_code(d: Destination) -> Option<(u16, u8)> {
    match d {
        Destination::Exile => Some((5, 3)),
        Destination::Hand => Some((1, 0)),
        Destination::Graveyard => Some((3, 0)),
        Destination::LibraryTop => Some((0, 0)),
        Destination::LibraryBottom => Some((256, 0)),
        _ => None,
    }
}

/// Compiles effect `i` of `list`: through [`moved`], [`discarded`], [`mill_this_way::emit`] or
/// `sacrifice::one_counted` when a reflexive trigger follows it and the
/// kind says whether it was done, else as [`super::line`] does.
pub(super) fn step(
    list: &[Effect],
    i: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // CR 601.2d, 608.2f: the shares of a divided word are one event.
    if let Some(done) = super::divided::step(list, i, c, t) {
        return done;
    }
    // CR 712.11a, 303.4h: a card returning transformed and attached is one op.
    if let Some(done) = super::attach::put_attached_transformed(list, i, c, t) {
        return done;
    }
    // CR 611.2e: compiled with the put before it.
    if super::entering::follows(list, i) {
        return Ok(());
    }
    super::entering::leave(list, i, c, t)?;
    t.this_way.look_ahead(list, i);
    one(list, i, c, t)?;
    super::entering::taken(t)
}

/// [`step`] without what is on the objects effect `i` makes as they enter.
fn one(list: &[Effect], i: usize, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Some(e) = list.get(i) else {
        return Ok(());
    };
    let next = list.get(i + 1).and_then(|n| {
        Some((
            n,
            trigger(n).filter(|&(after, _)| usize::from(after) == i)?.1,
        ))
    });
    let follows = next.map(|(n, body)| {
        let some = matches!(n, Effect::If { cond, .. } if of_those(cond, i));
        (body, some)
    });
    performing(e, follows, c, t)?;
    // CR 603.12: the condition's own lines come between, so what was done is kept first.
    if let Some((Effect::If { .. }, body)) = next
        && t.done.is_none()
    {
        t.done = Some(done_by_last(body, c, t)?);
    }
    Ok(())
}

/// A tap or a move of any number of things, and how many it was of for the "when you do" (CR 608.2c).
fn several(e: &Effect, body: &Body, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::Tap(_) => {
            super::line(e, c, t)?;
            let r = t.reg()?;
            t.lines.push(format!("COUNT_SET r{r}, s0, #0"));
            t.carry = targets::reads_carried(body).then_some(r);
            // CR 107.1c: "any number" may be none, and tapping none of them was still done.
            // Wrong compile (scenario mutant): only a tap of one or more is.
            let done = t.reg()?;
            let some = crate::toggle::on("tap-of-none-is-not-done");
            t.lines.push(if some {
                format!("LOAD r{done}, r{r}")
            } else {
                format!("LOAD r{done}, #1")
            });
            t.done = Some(done);
            Ok(())
        }
        // The picks are still in their set: [`line`] counts what a move left there. The one text
        // read here is "you may exile one or more": none exiled, nothing was done.
        Effect::Move(s, d) if !matches!(s, ObjSet::ChosenUpTo(_)) => {
            moved(s, *d, c, t)?;
            // CR 608.2c: "that many" is how many of the picks went there.
            let done = t.done.filter(|_| targets::reads_carried(body));
            t.carry = done.or(t.carry.take());
            Ok(())
        }
        _ => super::line(e, c, t),
    }
}

/// Compiles instruction `e`, whose objects go along with the trigger that follows it (CR 603.12): those
/// it left, and the trigger is put when there are any, or it amassed.
fn taking_along(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // CR 111.1: the tokens are the batch that [`made`] collects.
    if matches!(e, Effect::CreateTokens(_) | Effect::TokensEnter(_)) {
        made(e, c, t)?;
        super::results::leave(t, t.this_way.at, super::results::Place::Set(0));
        return Ok(());
    }
    super::line(e, c, t)?;
    let s = super::results::set_at(t.this_way.at, true, t)?;
    let r = t.reg()?;
    // CR 701.47b: a player amassed even if there is no Army to name.
    t.lines.push(if matches!(e, Effect::Amass { .. }) {
        format!("LOAD r{r}, #1")
    } else {
        format!("COUNT_SET r{r}, s{s}, #0")
    });
    t.done = Some(r);
    Ok(())
}

/// Effect `e`; when a reflexive trigger whose body is `follows` comes next, whether it was done
/// is kept (`some`: whether any of it was, [`whole`]).
fn performing(
    e: &Effect,
    follows: Option<(&Body, bool)>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if follows.is_some_and(|(b, _)| b.carries == Carries::Done) {
        return taking_along(e, c, t);
    }
    let Some((body, some)) = follows.filter(|_| !t.batched && performed(e).is_ok()) else {
        return super::line(e, c, t);
    };
    // Several things chosen and acted on outside an optional payment: fewer
    // than asked would still do something (CR 609.3), so no "when you do".
    if chosen_payment(e).is_some() {
        return Err("engine:reflexive after choice of several".into());
    }
    match e {
        _ if super::dice::is(e) => super::dice::followed(e, c, t),
        Effect::PutSticker(x) if super::sticker::is(e) => super::sticker::followed(x, c, t),
        Effect::Pay(x) | Effect::PayMust(x) if super::pay_any::is(x) => {
            t.pay_any = None;
            super::line(e, c, t)?;
            let (k, a) = t.pay_any.take().ok_or("compile:reflexive index")?;
            t.done = Some(k);
            t.carry = Some(a);
            Ok(())
        }
        Effect::Pay(_) | Effect::PayPerCounter(..) => {
            let before = t.chosen_pays.len();
            super::line(e, c, t)?;
            if let Some(&(_, k)) = t.chosen_pays.get(before) {
                t.done = Some(k);
            }
            Ok(())
        }
        Effect::Tap(ObjSet::ChosenUpTo(_)) | Effect::Move(..) => several(e, body, c, t),
        // The set a pick's move leaves is counted by [`line`].
        Effect::Discard(x) if !picked(x) => discarded(e, (body, some), c, t),
        Effect::Draw(p, n) => drawn(p, (n, some), e, c, t),
        Effect::CreateTokens(_) | Effect::TokensEnter(_) => made(e, c, t),
        Effect::Library(x) => library_op(x, e, c, t),
        Effect::KeywordAct(_) => done_or_not(1, e, c, t),
        Effect::AddMana(_)
        | Effect::AddManaMore(_)
        | Effect::AddManaMarked(..)
        | Effect::AddManaCounted { .. }
        | Effect::AddManaCountedEach { .. }
        | Effect::AddManaDifferent(_)
        | Effect::AddManaEachColour(_)
        | Effect::AddManaDifferentMore(_) => added_mana(e, c, t),
        Effect::Damage {
            to: Recipient::Players(PlayerSet::One(who)),
            ..
        } => damaged(who, e, c, t),
        Effect::RemoveCounters(ObjSet::One(o), k, count) => {
            removed_counters(*o, super::counter::of(*k, t.st)?, count, e, c, t)
        }
        // Kind 0 is the count of every kind (CR 122.1): one less, whichever was picked.
        Effect::PickedCounter(PickedCounter {
            on: CounterHolder::Object(o),
            act: CounterAct::Remove,
        }) => removed_counters(*o, 0, &Value::Fixed(1), e, c, t),
        Effect::AddCounters {
            on: ObjSet::One(o),
            counter,
            ..
        } => added(*o, *counter, e, c, t),
        Effect::Tap(ObjSet::One(o)) => tapped(*o, e, c, t),
        Effect::Attach { to, .. } => attached(*to, e, c, t),
        // CR 603.12: once, however many became attached.
        Effect::ForEachObject(_) if let Some(to) = attaches_each(e) => attached(to, e, c, t),
        Effect::Mill(p, n) => {
            let need = super::amount(n, c, t)?;
            let r = t.reg()?;
            mill_this_way::emit(p, n, Some(r), c, t)?;
            whole((r, some), n, &need, t)?;
            t.done = Some(r);
            Ok(())
        }
        Effect::Sacrifice {
            players,
            set: ObjSet::One(o @ (ObjRef::Source | ObjRef::GrantingObject)),
            one: false,
        } => {
            t.done = Some(one_counted(*o, players, t)?);
            Ok(())
        }
        _ => super::line(e, c, t),
    }
}

/// `Move(s, d)` before a reflexive trigger: the members go into a set that
/// `MOVE_SET` moves, and `COUNT_SET` counts what is there now (CR 614.1a).
fn moved(s: &ObjSet, d: Destination, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (zone, cause) = move_code(d).ok_or("engine:reflexive after Move")?;
    // An exile a later return reads is `until::exile`'s.
    if t.this_way.returns() {
        return Err("engine:reflexive after Move".into());
    }
    if matches!(d, Destination::LibraryTop | Destination::LibraryBottom) {
        c.library = true;
    }
    let reg = free_set(t, "reflexive after Move")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    super::each_obj(s, true, false, t, c, |o| format!("SET_ADD s{reg}, {o}, #0"))?;
    t.lines.push(format!("MOVE_SET s{reg}, #{zone}, #{cause}"));
    record_this_way(t);
    super::linked::moved(reg, zone, t)?;
    let r = t.reg()?;
    t.lines.push(format!("COUNT_SET r{r}, s{reg}, #0"));
    t.done = Some(r);
    Ok(())
}

/// `Discard` before a reflexive trigger: the cards in every hand before and
/// after, and the register `rD` holding how many left (CR 701.9a). When the trigger's `body`
/// reads the one card ([`moves_one`]), it goes through the set [`done_by_last`] looks into.
fn discarded(
    e: &Effect,
    (body, some): (&Body, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let (Some(_), Effect::Discard(x)) = (targets::carried_number(body)?, e)
        && let Discard::Cards {
            players,
            count,
            random,
        } = &**x
    {
        if some {
            return super::discard_this_way::line(players, count, *random, c, t);
        }
        let need = super::amount(count, c, t)?;
        super::discard_this_way::line(players, count, *random, c, t)?;
        // The count itself may go along with the trigger, so it stays as it is.
        let (n, done) = (done_by_last(body, c, t)?, t.reg()?);
        t.lines.push(format!("ADD r{done}, r{n}, #0"));
        whole((done, some), count, &need, t)?;
        t.done = Some(done);
        return Ok(());
    }
    if targets::carried_prop(body)?.is_some() {
        let you = PlayerSet::One(PlayerRef::You);
        return super::discard_this_way::line(&you, &Value::Fixed(1), false, c, t);
    }
    let hands = ObjSet::Zone {
        zone: Zone::Hand,
        players: None,
        filter: Filter::Any,
    };
    let f = super::filter_ref(c, &super::set_filter_owner(&hands)?.filter, t)?;
    let (before, after) = (t.reg()?, t.reg()?);
    t.lines.push(format!("COUNT r{before}, {f}"));
    let one = Value::Fixed(1);
    let n = match e {
        Effect::Discard(x) => match &**x {
            Discard::Cards { count, .. } => count,
            _ => &one,
        },
        _ => &one,
    };
    let need = super::amount(n, c, t)?;
    super::line(e, c, t)?;
    t.lines.push(format!("COUNT r{after}, {f}"));
    t.lines.push(format!("SUB r{before}, r{before}, r{after}"));
    t.lines.push(format!("MAX r{before}, r{before}, #0"));
    whole((before, some), n, &need, t)?;
    t.done = Some(before);
    Ok(())
}

/// `Draw` before a reflexive trigger: how many cards the player had drawn this turn before and after,
/// and the register `rD` that says whether they drew as many as named ([`whole`]). A draw a
/// replacement took is none, wherever else a card came to a hand from (CR 121.6, 614.6).
fn drawn(
    p: &PlayerSet,
    (n, some): (&Value, bool),
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let drawn = Value::Expr(Box::new(Expr::TurnHistory(*p, History::Draws)));
    let (before, need) = (t.reg()?, super::amount(n, c, t)?);
    let had = super::amount(&drawn, c, t)?;
    t.lines.push(format!("ADD r{before}, {had}, #0"));
    super::line(e, c, t)?;
    let has = super::amount(&drawn, c, t)?;
    t.lines.push(format!("SUB r{before}, {has}, r{before}"));
    whole((before, some), n, &need, t)?;
    t.done = Some(before);
    Ok(())
}

/// `CreateTokens` before a reflexive trigger: `s0` collects the creation
/// batch (as for a fight, `routine::fight`) and `COUNT_SET` counts it, so a
/// creation a replacement removed does not count (CR 111.1, 608.2c).
fn made(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // `s0` is the one collected set of a routine: another reader keeps it.
    if t.lines.iter().any(|l| l == "COLLECT_NEXT s0") || t.batched {
        return Err("engine:reflexive after CreateTokens".into());
    }
    t.lines.push("COLLECT_NEXT s0".into());
    let from = t.lines.len();
    super::line(e, c, t)?;
    let one = match e {
        Effect::TokensEnter(x) => super::tokens::makes_one(&x.make),
        e => super::tokens::makes_one(e),
    };
    as_described(from, t)?;
    // Scenario mutant: "when you do" is of the instruction, however many tokens a replacement made of one.
    if one && !crate::toggle::on("one-trigger-for-doubled-tokens") {
        t.for_each = true;
    }
    let r = t.reg()?;
    t.lines.push(format!("COUNT_SET r{r}, s0, #0"));
    t.done = Some(r);
    Ok(())
}

/// Leaves in `s0` the tokens that the creation just written names (`gx-core::exec::sets::set_op::MADE`): one a
/// replacement made in place of it or besides it is no such token, and one that changed since still is (CR 111.3,
/// 614.6, 707.2).
fn as_described(from: usize, t: &mut Text<'_>) -> Result<(), Refusal> {
    fn card(l: &str) -> Option<&str> {
        l.strip_prefix("CREATE_TOKEN ")
            .or_else(|| l.strip_prefix("CREATE_TOKEN_SIZED "))?
            .split(", ")
            .nth(1)
    }
    let mut want = None;
    for l in &t.lines[from..] {
        if let Some(c) = card(l) {
            if *want.get_or_insert(c) != c {
                return Err("engine:reflexive after CreateTokens".into());
            }
        } else if l.starts_with("CREATE_") {
            return Err("engine:reflexive after CreateTokens".into());
        }
    }
    if want.is_none() {
        return Err("engine:reflexive after CreateTokens".into());
    }
    // Scenario mutant: any token made then counts.
    if !crate::toggle::on("other-tokens-count-as-made") {
        t.lines.push(format!("SET_OP s0, s0, #{MADE}"));
    }
    Ok(())
}

/// `SET_OP`'s code for the tokens of the creation before it (`gx-core::exec::sets::set_op::MADE`).
const MADE: u16 = 0x80;

/// Instruction `e`, whose being performed (`done`, 1 or 0) no board changes (CR 701.24a, 701.50f).
fn done_or_not(done: u8, e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    super::line(e, c, t)?;
    let r = t.reg()?;
    t.lines.push(format!("LOAD r{r}, #{done}"));
    t.done = Some(r);
    Ok(())
}

/// `Library` (`Surveil`, `Scry`, `Shuffle`) before a reflexive trigger: each is done even if some or
/// all of its actions were impossible, as with an empty library (CR 701.22d, 701.24a, 701.25d); a
/// surveil or scry of 0 is no event (CR 701.22b, 701.25c).
fn library_op(x: &Library, e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Library::Surveil(PlayerRef::You, Value::Fixed(..=0))
        | Library::Scry(PlayerRef::You, Value::Fixed(..=0)) => done_or_not(0, e, c, t),
        Library::Surveil(PlayerRef::You, Value::Fixed(_))
        | Library::Scry(PlayerRef::You, Value::Fixed(_))
        | Library::Shuffle(PlayerSet::One(PlayerRef::You)) => done_or_not(1, e, c, t),
        _ => Err("engine:reflexive after Library".into()),
    }
}

/// `AddMana` before a reflexive trigger: the controller's mana pool before and
/// after, and the register holding how many units were added (CR 106.3, 603.12).
fn added_mana(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (before, after) = (t.reg()?, t.reg()?);
    // 6 = every mana type (`gx-core::exec::mana::ALL_TYPES`).
    t.lines
        .push(format!("POOL_COUNT r{before}, ctx.controller, #6"));
    super::line(e, c, t)?;
    t.lines
        .push(format!("POOL_COUNT r{after}, ctx.controller, #6"));
    t.lines.push(format!("SUB r{after}, r{after}, r{before}"));
    t.lines.push(format!("MAX r{after}, r{after}, #0"));
    t.done = Some(after);
    Ok(())
}

/// `Damage` to one player before a reflexive trigger: the player's life total
/// before and after, and the register holding the life lost (CR 120.3a, 603.12).
fn damaged(who: &PlayerRef, e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let seat = super::player(who, t)?;
    let (before, after) = (t.reg()?, t.reg()?);
    t.lines
        .push(format!("GET r{before}, {seat}, #{}", prop::LIFE));
    super::line(e, c, t)?;
    t.lines
        .push(format!("GET r{after}, {seat}, #{}", prop::LIFE));
    t.lines.push(format!("SUB r{before}, r{before}, r{after}"));
    t.lines.push(format!("MAX r{before}, r{before}, #0"));
    t.done = Some(before);
    Ok(())
}

/// `Attach` to `to` before a reflexive trigger: how many permanents are attached to it before and after,
/// and the register that says how many became so. One that was attached there already did not (CR 701.3b).
fn attached(to: ObjRef, e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let on_it = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::AttachedTo(to),
    ]);
    let f = super::filter_ref(c, &on_it, t)?;
    let (before, after) = (t.reg()?, t.reg()?);
    t.lines.push(format!("COUNT r{before}, {f}"));
    super::line(e, c, t)?;
    t.lines.push(format!("COUNT r{after}, {f}"));
    // Wrong compile (scenario mutant `AttachedWhenUntested`): done, though nothing became attached.
    t.lines
        .push(match crate::toggle::on("attached-when-untested") {
            true => format!("LOAD r{before}, #1"),
            false => format!("SUB r{before}, r{after}, r{before}"),
        });
    t.done = Some(before);
    Ok(())
}

/// `Tap` on one object before a reflexive trigger: untapped on the battlefield
/// before and tapped on the battlefield after (CR 701.26a, 603.12).
fn tapped(o: ObjRef, e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let obj = super::resolve_obj(o, t)?;
    let untapped = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Not(Box::new(Filter::Tapped)),
    ]);
    let tapped_f = Filter::AllOf(vec![Filter::Zone(Zone::Battlefield), Filter::Tapped]);
    let fu = super::filter_ref(c, &untapped, t)?;
    let ft = super::filter_ref(c, &tapped_f, t)?;
    let (before, after) = (t.reg()?, t.reg()?);
    t.lines.push(format!("TEST r{before}, {fu}, {obj}"));
    super::line(e, c, t)?;
    t.lines.push(format!("TEST r{after}, {ft}, {obj}"));
    t.lines.push(format!("MUL r{before}, r{before}, r{after}"));
    t.done = Some(before);
    Ok(())
}
