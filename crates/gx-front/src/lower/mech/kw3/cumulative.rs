//! Cumulative upkeep (CR 702.24a): each upkeep, an age counter, then the cost
//! once per age counter, or the permanent is sacrificed. It expands into an upkeep trigger whose intervening "if"
//! (CR 603.4) counts the source on the battlefield, an age counter put on
//! it, one optional payment of the cost times its age counters
//! ([`Effect::PayPerCounter`]) and "sacrifice this" when it was not paid.
//! A mana cost lowers, a payment of life, and counters put on the permanent, each done once as
//! many times over; a cost of several parts, the drawing of cards, or a cost with a
//! choice per counter (CR 702.24a) refuses `engine:mechanic CumulativeUpkeep`. The
//! wrong compiles (`cr_compile_kw2a`) pay the cost once, put no age counter,
//! or keep the permanent unpaid.

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::{Cmp, Value as Num};

/// The mechanics this module lowers.
pub const MECHANICS: &[&str] = &["CumulativeUpkeep"];

/// The lowering of mechanic `name` (`x` is the node's `args`), `None` when
/// this module does not lower it.
pub fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let Some(age) = age().filter(|_| plain) else {
        return Some(Err(refused()));
    };
    Some(
        x.get("cost")
            .and_then(|c| upkeep(c, age))
            .map(|u| cumulative(u, age))
            .ok_or_else(refused),
    )
}

/// `n` for each age counter on the permanent (CR 702.24a).
fn each(n: i32, age: Counter) -> Num {
    let count = Num::Expr(Box::new(Expr::CountersOn(Some(age), ObjRef::Source)));
    if n == 1 {
        return count;
    }
    Num::Expr(Box::new(Expr::Mul(count, Num::Fixed(n))))
}

/// The payment of cost `c` once per age counter, and the sacrifice when it is not paid (CR
/// 702.24a, 118.12); `None` for a cost this module does not take.
fn upkeep(c: &Value, age: Counter) -> Option<Vec<Effect>> {
    let me = || ObjSet::One(ObjRef::Source);
    // Counters on the permanent or adding mana are acts the player may always do (CR 118.3, 608.2d).
    // Drawing cards is not: a player who can't draw could not pay it, and would keep the permanent.
    let act = |e: Effect| vec![Effect::MayElse(Box::new([vec![e], unpaid(me())]))];
    if let Some(e) = add_mana_cost(c, age) {
        return Some(act(e));
    }
    let c = cost(c).ok()?;
    let pay = |e: Effect| {
        vec![
            e,
            Effect::If {
                cond: Cond::Not(Box::new(Cond::Paid(0))),
                then: unpaid(me()),
                otherwise: Vec::new(),
            },
        ]
    };
    Some(match c.parts.as_slice() {
        [CostPart::PayLife(Num::Fixed(n))] => pay(Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::PayLife(each(*n, age))],
            },
        }))),
        [CostPart::PutCountersOnSource { kind, count }] => act(Effect::AddCounters {
            on: me(),
            counter: *kind,
            count: each(i32::from(*count), age),
        }),
        _ if mana_only(&c).is_some() || scalable(&c) => pay(per_counter(c, age)),
        _ => return None,
    })
}

/// Whether every part of `c` can be scaled once per age counter via `Effect::PayPerCounter`
/// (CR 702.24a, 118.3): fixed mana, fixed life, non-random discard, or permanent sacrifice.
fn scalable(c: &Cost) -> bool {
    !c.parts.is_empty()
        && c.parts.iter().all(|p| match p {
            CostPart::Mana(m) => m.x == 0 && m.flex.is_empty(),
            CostPart::PayLife(Num::Fixed(_)) => true,
            CostPart::Discard { random: false, .. } => true,
            CostPart::Sacrifice { set, .. } => !matches!(set, ObjSet::One(ObjRef::Source)),
            _ => false,
        })
}

/// A cumulative upkeep cost whose sole part is the controller adding a fixed amount of one colour
/// of mana (CR 702.24a, 106.1).
fn add_mana_cost(c: &Value, age: Counter) -> Option<Effect> {
    let [part] = c.get("parts")?.arr()? else {
        return None;
    };
    let pa = part.get("PlayerAction")?;
    if pa.get("player")?.get("kind")?.str() != Some("AbilityController") {
        return None;
    }
    let [ins] = pa.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    // A result below this one is a number that a later step names; the cost has no later step.
    const UNUSED: u64 = 0x8000_0000;
    if ins.get("kind")?.str() != Some("Effect") {
        return None;
    }
    let op = ins.get("args")?.get("operation")?;
    if op.get("kind")?.str() != Some("AddMana") || ins.get("args")?.get("result")?.uint()? < UNUSED
    {
        return None;
    }
    let (mana, per) = fixed_mana(op)?;
    Some(Effect::AddManaCounted {
        mana,
        per,
        count: each(1, age),
    })
}

/// The mana of `op`, an `AddMana` that gives the ability's controller a fixed amount of one type with no
/// restriction on what it is spent on, and how much of it (CR 106.1, 106.6).
fn fixed_mana(op: &Value) -> Option<(gx_ir::effect::Mana, u8)> {
    let args = op.get("args")?;
    if !null(args.get("restriction")) {
        return None;
    }
    if args.get("players")?.get("kind")?.str() != Some("One")
        || args.get("players")?.get("args")?.get("kind")?.str() != Some("AbilityController")
    {
        return None;
    }
    let amt = args.get("mana")?.get("Amount")?;
    if amt.get("amount")?.get("kind")?.str() != Some("Constant") {
        return None;
    }
    let per = u8::try_from(amt.get("amount")?.get("args")?.int()?).ok()?;
    let mana = crate::lower::ability::costs::mana(amt.get("color")?.str())?;
    Some((mana, per))
}

/// The payment of cost `c` once per age counter.
fn per_counter(c: Cost, age: Counter) -> Effect {
    let pay = Box::new(Pay { cost: c });
    // Mutant: the cost is paid once, not once per age counter.
    if toggle::on("cumulative-upkeep-pays-once") {
        Effect::Pay(pay)
    } else {
        Effect::PayPerCounter(pay, age)
    }
}

/// The age counter (CR 122.1, 702.24a): a counter with no rules meaning of
/// its own.
fn age() -> Option<Counter> {
    crate::lower::counter::plain("AgeCounter")
}

/// The cumulative upkeep trigger whose payment is `upkeep` (CR 702.24a, 603.4,
/// 118.12).
fn cumulative(upkeep: Vec<Effect>, age: Counter) -> Ability {
    let me = || ObjSet::One(ObjRef::Source);
    let here = Cond::Compare(
        Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::SameObject(ObjRef::Source),
        })),
        Cmp::Ge,
        Num::Fixed(1),
    );
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: [vec![Effect::Intervening(here)], aged(me(), age), upkeep].concat(),
            ..Default::default()
        },
    }
}

/// "Put an age counter on this permanent" (CR 702.24a).
fn aged(me: ObjSet, age: Counter) -> Vec<Effect> {
    // Mutant: no age counter is put.
    if toggle::on("cumulative-upkeep-no-age") {
        return Vec::new();
    }
    vec![Effect::AddCounters {
        on: me,
        counter: age,
        count: Num::Fixed(1),
    }]
}

/// Attaches a `DeclinesCumulativeUpkeep` or `PaysCumulativeUpkeep` trigger on the same face
/// as a reflexive trigger inside its cumulative upkeep ability (CR 702.24a, 603.12).
pub(in crate::lower) fn attach_trigger(
    card: &mut gx_ir::card::Card,
    a: &Value,
) -> Option<Result<(), Refusal>> {
    let a = if a.get("kind").and_then(Value::str) == Some("WithPresentation") {
        a.get("args")?.get("ability")?
    } else {
        a
    };
    if a.get("kind")?.str() != Some("Triggered") {
        return None;
    }
    let x = a.get("args")?;
    let pl = x.get("event")?.get("Player")?;
    let ev_name = pl.get("event")?.str()?;
    let pays = match ev_name {
        "PaysCumulativeUpkeep" => true,
        "DeclinesCumulativeUpkeep" => false,
        _ => return None,
    };
    if pl.get("objects")?.get("kind")?.str() != Some("SameObject")
        || pl.get("objects")?.get("args")?.get("kind")?.str() != Some("Source")
    {
        return None;
    }
    let p_ok = match pl.get("players")?.get("kind")?.str()? {
        "All" => true,
        "One" => pl.get("players")?.get("args")?.get("kind")?.str() == Some("AbilityController"),
        _ => false,
    };
    if !p_ok {
        return None;
    }
    Some(attach_to_upkeep(card, x, pays))
}

fn attach_to_upkeep(card: &mut gx_ir::card::Card, x: &Value, pays: bool) -> Result<(), Refusal> {
    let body = super::super::super::ability::plain_trigger_body(x)?;
    let Some(Ability::Triggered { body: up, .. }) = card.abilities.iter_mut().find(|ab| {
        matches!(
            ab,
            Ability::Triggered {
                event: TriggerEvent::Step {
                    step: Step::Upkeep,
                    ..
                },
                body,
            } if body
                .effects
                .iter()
                .any(|e| matches!(e, Effect::PayPerCounter(..)))
        )
    }) else {
        return Err("engine:cumulative upkeep trigger without upkeep".into());
    };
    if toggle::on("cumulative-upkeep-trigger-dropped") {
        return Ok(());
    }
    if pays {
        let Some(pay_idx) = up
            .effects
            .iter()
            .position(|e| matches!(e, Effect::PayPerCounter(..)))
        else {
            return Err("engine:cumulative upkeep pay index".into());
        };
        up.effects.insert(
            pay_idx + 1,
            Effect::Reflexive {
                after: pay_idx as u8,
                body: Box::new(body),
            },
        );
    } else {
        let Some(Effect::If { then, .. }) = up
            .effects
            .iter_mut()
            .find(|e| matches!(e, Effect::If { .. }))
        else {
            return Err("engine:cumulative upkeep unpaid branch".into());
        };
        if then.is_empty() {
            return Err("engine:cumulative upkeep unpaid branch".into());
        }
        // CR 702.24a, 101.2: "when a player doesn't pay" hangs on not paying alone,
        // even if the permanent can't be sacrificed (`CARRIED = u8::MAX` = unconditional
        // inside the `Not(Paid(0))` branch). Wrong compile: hangs on the sacrifice moving it.
        let after = if toggle::on("cumulative-upkeep-declined-needs-sacrifice") {
            0
        } else {
            u8::MAX
        };
        then.push(Effect::Reflexive {
            after,
            body: Box::new(body),
        });
    }
    Ok(())
}

/// "If you don't, sacrifice it" (CR 702.24a).
fn unpaid(me: ObjSet) -> Vec<Effect> {
    // Mutant: the permanent is kept unpaid.
    if toggle::on("cumulative-upkeep-keeps-unpaid") {
        return Vec::new();
    }
    vec![Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: me,
        one: false,
    }]
}
