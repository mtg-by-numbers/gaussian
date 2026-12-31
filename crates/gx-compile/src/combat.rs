//! `gx-compile::combat`: rules that ask a cost for attacking or blocking (CR 508.1g-508.1h, 509.1d) or forbid a blocker (CR 509.1b), as combat checks.
//!
//! A [`Rule::DeclareCost`] is not a layer part: it is one [`Check`] of the
//! face's [`Row::combat`](crate::layout::Row::combat), which a program serves
//! through `Program::combat_checks` and the declare frames read (508 "Attack
//! costs", 509 "Block costs"). The static's scope says which creatures have it
//! ([`group`], as for a blocker rule): the source, what it is attached to, or a
//! set. An attack cost over a set may name whom they attack (CR 508.1h): the
//! source's controller, their planeswalkers or both, which is then the check's
//! scope. A block cost may name which attackers it is for, the check's `by`
//! (CR 509.1d); the cost of being blocked is one of the creatures that block.
//!
//! A `Rule::MaxBlockers(n)` ("can't be blocked by more than `n` creatures",
//! CR 509.1b) or `Rule::MinBlockers(n)` ("can't be blocked except by `n` or
//! more creatures", CR 509.1b, 702.111a) is a [`Kind::MaxBlockers`] or
//! [`Kind::MinBlockers`] check over the same four scopes, with `n` in its
//! first pip byte and no `by`.
//!
//! A `Rule::BlockedBy` is the same kind of check ("the objects can't be
//! blocked by objects that pass the filter", CR 509.1b): its `by` is the
//! printed filter and its `who` narrows the scope's attackers. Four scopes
//! serve: the static's own source (`SelfOnly`, `who` every attacker), the
//! object it is attached to ("enchanted creature", "equipped creature":
//! `Attached`, CR 301.5f, 303.4m), a battlefield set of "you control" and at
//! most one card type or subtype (`YourCreatures`, `who` that set), and any
//! other battlefield set whose filter reads only the object itself
//! (`AllCreatures`, `who` that set, its "you" the source's controller,
//! CR 109.5). A set whose filter names another object or a chosen value
//! refuses as `engine:blocked by scope`, and a game-state condition as
//! `engine:blocked by condition` (a check carries no layer condition).
//!
//! A tax's game-state condition ("as long as this is untapped", "as long as
//! this is attacking", CR 611.3a) rides on the check's
//! [`flags`](gx_prog::combat::flags), read at the declaration: a check carries
//! no layer condition, so a tax that would need one has it here or not at all.
//!
//! A `Rule::CantBlockMatching` ("can't block ...", "can block only ...") is the
//! same check read from the other side (CR 509.1b): [`cant_block`] makes the
//! static's subject the `by` and the printed filter the attacker side.
//!
//! Refusals, one kind each: any other scope (`engine:combat tax scope`), a cost
//! that is no mana (`engine:combat cost part`), a number no operand reads or a
//! hybrid or Phyrexian symbol (`engine:combat tax cost`), and a cost on a static
//! with any other game-state condition (`engine:combat tax condition`: no check
//! flag serves it, so it would be charged always).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), [10-combat.md](../../../docs/hld/10-combat.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Site, Subtypes};
use crate::rule::Kind as RuleKind;
use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, Filter as IrFilter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::rule::{AsThough, AttackBar, Attacked, Declared, Rule};
use gx_ir::statics::Scope as IrScope;
use gx_ir::value::Value;
use gx_prog::combat::{Check, Kind, Scope as CheckScope, attack_despite, be_blocked, flags};
use gx_prog::filter::{Filter, Operand, needs};
use gx_prog::spell::Pips;

pub(crate) mod gated;

/// The served pips of a cost: refuses what [`Pips`] cannot hold
/// (the compile's `layout::pips` drops `{X}` and the side-list).
fn pips(c: &ManaCost) -> Result<Pips, Refusal> {
    if c.x > 0 || !c.flex.is_empty() {
        return Err("engine:combat tax cost".to_owned());
    }
    Ok(crate::layout::pips(c))
}

/// The cost `c` in a check that has nothing else yet: its pips, and with a counted number how much it adds for
/// each ([`Check::each`], [`Check::times`]; CR 508.1h, 509.1d).
fn priced(c: &Cost, st: &Subtypes) -> Result<Check, Refusal> {
    match &c.parts[..] {
        [CostPart::Mana(m)] => Ok(Check {
            pips: pips(m)?,
            ..Check::NONE
        }),
        [CostPart::ManaCounted { mana, x }] => {
            let (of_it, times) = number(x, st)?;
            let fixed = ManaCost { x: 0, ..*mana };
            Ok(Check {
                pips: pips(&fixed)?,
                each: mana.x,
                times,
                flags: if of_it { flags::OF_IT } else { 0 },
                ..Check::NONE
            })
        }
        _ => Err("engine:combat cost part".to_owned()),
    }
}

/// The number `x` as the declaration reads it, and whether it is one of the creature that is declared (its
/// counters, CR 122.1) and not one of the source.
fn number(x: &Value, st: &Subtypes) -> Result<(bool, Operand), Refusal> {
    let of_it = match x {
        Value::Expr(e) => match &**e {
            Expr::CountersOn(k, ObjRef::Bound(_)) => Some(Expr::CountersOn(*k, ObjRef::Source)),
            _ => None,
        },
        _ => None,
    };
    let read = |v: &Value| {
        crate::filter::declared_number(v, st).map_err(|_| "engine:combat tax cost".to_owned())
    };
    Ok(match of_it {
        Some(e) => (true, read(&Value::Expr(Box::new(e)))?),
        None => (false, read(x)?),
    })
}

/// The combat check a [`Rule::DeclareCost`] `x` over the static scope `sc` compiles to
/// (CR 508.1g-508.1h, 509.1d), gated by `gate` (CR 611.3a).
pub fn check(x: &Rule, sc: &IrScope, gate: u8, st: &Subtypes) -> Result<Check, Refusal> {
    let bad = || "engine:combat tax scope".to_owned();
    let Rule::DeclareCost { act, cost } = x else {
        return Err(bad());
    };
    let (subject, who) = group(sc, st).map_err(|_| bad())?;
    // Only a creature on the battlefield attacks or blocks: "creatures" asks nothing more of it.
    fn creatures(f: &IrFilter) -> bool {
        match f {
            IrFilter::AllOf(v) => v.iter().all(creatures),
            _ => matches!(f, IrFilter::Permanent | IrFilter::Type(CardType::Creature)),
        }
    }
    let who = match sc {
        IrScope::Objects(ObjSet::Zone { filter, .. }) if creatures(filter) => Filter::ANY,
        _ => who,
    };
    let (kind, scope, by) = match (act, subject) {
        (Declared::Attack(None), _) => (Kind::AttackCost, subject, Filter::ANY),
        (Declared::Attack(Some(what)), CheckScope::AllCreatures) => (
            Kind::AttackCost,
            match what {
                Attacked::Player => CheckScope::AttackingYou,
                Attacked::PlayerOrPlaneswalkers => CheckScope::AttackingYouOrYours,
                Attacked::Planeswalkers => CheckScope::AttackingYours,
                Attacked::Permanents | Attacked::Matching(_) => return Err(bad()),
            },
            Filter::ANY,
        ),
        (Declared::Block(f), _) => (
            Kind::BlockCost,
            subject,
            crate::filter::compile_with(f, Site::Combat, st, crate::filter::fills::COMBAT)?,
        ),
        (Declared::BeBlocked, CheckScope::SelfOnly) => {
            (Kind::BlockCost, CheckScope::BlockingThis, Filter::ANY)
        }
        (Declared::BeBlocked, CheckScope::Attached) => {
            (Kind::BlockCost, CheckScope::BlockingAttached, Filter::ANY)
        }
        _ => return Err(bad()),
    };
    let price = priced(cost, st)?;
    Ok(Check {
        kind,
        scope,
        flags: price.flags | gate,
        who,
        by,
        ..price
    })
}

/// Flattens `f` through its `AllOf`s into `out`.
fn flatten<'a>(f: &'a IrFilter, out: &mut Vec<&'a IrFilter>) {
    match f {
        IrFilter::AllOf(v) => v.iter().for_each(|x| flatten(x, out)),
        other => out.push(other),
    }
}

/// Whether `f` is a battlefield set of "you control" with at most one card
/// type and one subtype, the one set besides the source a
/// `Rule::BlockedBy` serves (CR 509.1b): every other atom would make
/// `who` a filter the declaration cannot test.
fn you_control_set(f: &IrFilter) -> bool {
    let mut parts = Vec::new();
    flatten(f, &mut parts);
    let mut control = false;
    let (mut types, mut subtypes) = (0u8, 0u8);
    for p in parts {
        match p {
            IrFilter::Controller(Relation::You) if !control => control = true,
            IrFilter::Type(_) if types == 0 => types += 1,
            IrFilter::Subtype(_) if subtypes == 0 => subtypes += 1,
            // "With power 4 or greater": read on the attacker's characteristics.
            IrFilter::Compare(_, _, gx_ir::value::Value::Fixed(_)) => {}
            // The set is already the battlefield's (`ObjSet::Zone`).
            IrFilter::Any | IrFilter::Permanent | IrFilter::Zone(Zone::Battlefield) => {}
            _ => return false,
        }
    }
    control
}

/// Whether `f` reads only the object it tests, the source's controller and a number or colour of the source
/// ("Slivers", "Serpents you control", "creatures of the chosen colour"): the `who` of an
/// [`CheckScope::AllCreatures`] check. A filter that names another object, a chosen type, a link or
/// another amount refuses. Its counters and what is attached to it are the object's own
/// (CR 122.1, 303.4): the declaration reads them of each creature.
fn self_read(f: &IrFilter) -> bool {
    match f {
        IrFilter::AllOf(v) | IrFilter::AnyOf(v) => v.iter().all(self_read),
        IrFilter::Not(x) => self_read(x),
        IrFilter::Zone(z) => *z == Zone::Battlefield,
        // CR 107.1a: a number of objects is counted as the creatures are declared.
        IrFilter::Compare(_, _, Value::Fixed(_) | Value::Count(_))
        // CR 607.2d: what the source chose.
        | IrFilter::ChosenColour
        | IrFilter::Counters {
            value: Value::Fixed(_),
            ..
        } => true,
        IrFilter::Any
        | IrFilter::Type(_)
        | IrFilter::Subtype(_)
        | IrFilter::Supertype(_)
        | IrFilter::Colour(_)
        | IrFilter::Colourless
        | IrFilter::Multicoloured
        | IrFilter::Controller(_)
        | IrFilter::Owner(_)
        | IrFilter::Tapped
        | IrFilter::FaceDown
        | IrFilter::Attacking
        | IrFilter::Token
        | IrFilter::Permanent
        | IrFilter::Keyword(_)
        | IrFilter::Commander
        | IrFilter::Named(_)
        | IrFilter::Nameless
        | IrFilter::Modified
        | IrFilter::Equipped
        | IrFilter::Enchanted
        | IrFilter::HasAttached(_)
        // CR 113.10: "with no abilities", those it has now.
        | IrFilter::HasFamily(gx_ir::filter::KeywordFamily::AnyAbility) => true,
        // A power, toughness or mana value beside the source's own, or its host's.
        IrFilter::Compare(_, _, Value::Expr(e)) => {
            matches!(**e, Expr::Of(_, ObjRef::Source | ObjRef::AttachedToSource))
        }
        _ => false,
    }
}

/// Whether `f` reads the source: a property of it or of its host, or what it chose. The check of an effect
/// has no source permanent (CR 611.2a).
fn asks_source(f: &Filter) -> bool {
    let of_it = |o: &Operand| o.kind == gx_prog::filter::operand::kind::PROP_OF;
    f.needs & needs::CHOSEN != 0 || f.ops.iter().take(usize::from(f.ops_n)).any(of_it)
}

/// The check `c` of a static over `sc`, unless it reads what the source is attached to and the source is
/// nothing that is attached: only of "enchanted creature" and "equipped creature" is it known that it is.
pub(crate) fn hosted(c: Check, sc: &IrScope) -> Result<Check, Refusal> {
    let reads = |f: &Filter| { f.ops.iter().take(usize::from(f.ops_n)) }.any(Operand::of_host);
    if (reads(&c.who) || reads(&c.by) || c.times.of_host()) && *sc != IrScope::Attached {
        return Err("engine:combat host number".to_owned());
    }
    Ok(c)
}

/// The `who` of an [`CheckScope::AllCreatures`] check over the creatures of `f`, which [`self_read`]
/// passed: read as attackers or blockers are declared, their counters too (CR 122.1, 508.1, 509.1).
fn any_creature(f: &IrFilter, st: &Subtypes) -> Result<Filter, Refusal> {
    // Wrong compile (scenario mutant `CombatGroupIsEveryCreature`): the set is not read.
    if crate::toggle::on("combat-group-is-every-creature") {
        return Ok(Filter::ANY);
    }
    crate::filter::compile_with(f, Site::Combat, st, crate::filter::fills::COMBAT_BLOCKER)
}

/// The scope and `who` a blocker rule over the static scope `sc` serves
/// (CR 509.1b): the source itself, the object it is attached to, or a
/// battlefield set, which the check's `who` names.
fn group(sc: &IrScope, st: &Subtypes) -> Result<(CheckScope, Filter), Refusal> {
    Ok(match sc {
        IrScope::This | IrScope::Objects(ObjSet::One(ObjRef::Source)) => {
            (CheckScope::SelfOnly, Filter::ANY)
        }
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) if you_control_set(filter) => (
            CheckScope::YourCreatures,
            crate::filter::compile(filter, Site::Other, st)?,
        ),
        IrScope::Attached => (CheckScope::Attached, Filter::ANY),
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) if self_read(filter) => (CheckScope::AllCreatures, any_creature(filter, st)?),
        _ => return Err("engine:blocked by scope".to_owned()),
    })
}

/// The check a `Rule::BlockedBy` `by` over the static scope `sc` compiles
/// to (CR 509.1b).
pub fn blocked_by(by: &IrFilter, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    let (scope, who) = group(sc, st)?;
    // What the defending player is, who controls the blockers, or what they are not.
    let (asked, flags) = match by {
        IrFilter::Not(x) if matches!(**x, IrFilter::Player(_)) => (&**x, flags::UNLESS),
        f => (f, 0),
    };
    // Wrong compile (CR 509.1b): "unless" is read as "as long as".
    let flags = if crate::toggle::on("blocked-unless-read-as-if") {
        0
    } else {
        flags
    };
    let by = if let IrFilter::Player(_) = asked {
        crate::layout::quality::combat(asked, st)?
    } else {
        let fills = crate::filter::fills::COMBAT_BLOCKER;
        crate::filter::compile_with(asked, Site::Combat, st, fills)?
    };
    Ok(Check {
        kind: Kind::CantBeBlockedBy,
        scope,
        flags,
        pips: [0; 8],
        who,
        by,
        ..Check::NONE
    })
}

/// The check of a `Rule::BlockedBy` `by` a resolving effect makes
/// (CR 509.1b, 611.2a): the effect's record names the one attacker, so the
/// check names none (`who` any); `by` is read at each declaration of
/// blockers on their current characteristics, with the effect's controller
/// as "you".
pub fn blocked_by_effect(by: &IrFilter, st: &Subtypes) -> Result<Check, Refusal> {
    let by =
        crate::filter::compile_with(by, Site::Combat, st, crate::filter::fills::COMBAT_EFFECT)?;
    // An effect has no source permanent to read a value from.
    if by.needs & gx_prog::filter::needs::OPERANDS != 0 {
        return Err("engine:blocked by effect source".to_owned());
    }
    Ok(Check {
        kind: Kind::CantBeBlockedBy,
        scope: CheckScope::SelfOnly,
        flags: 0,
        pips: [0; 8],
        who: Filter::ANY,
        by,
        ..Check::NONE
    })
}

/// [`blocked_by_effect`] over the live battlefield set `on` (CR 611.2c): the check itself names
/// the attackers, tested as the blockers are declared.
pub fn blocked_by_live(by: &IrFilter, on: &ObjSet, st: &Subtypes) -> Result<Check, Refusal> {
    let (scope, who) = group(&IrScope::Objects(on.clone()), st)?;
    if asks_source(&who) {
        return Err("engine:blocked by effect source".to_owned());
    }
    let check = blocked_by_effect(by, st)?;
    Ok(Check {
        scope,
        who,
        ..check
    })
}

/// The check of "can't be the target of" `by` that a resolving effect says of the live set `on`, or of the
/// one object its record names (CR 115.1, 611.2c): both are read as a target is asked.
pub fn untargetable(by: &IrFilter, on: Option<&ObjSet>, st: &Subtypes) -> Result<Check, Refusal> {
    let by = crate::player_rule::of_source(by)?;
    let by = crate::filter::compile(&by, Site::Other, st)?;
    let (scope, who) = match on {
        None => (CheckScope::SelfOnly, Filter::ANY),
        Some(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => {
            let guard = crate::filter::fills::GUARD;
            let who = crate::filter::compile_with(filter, Site::Other, st, guard)?;
            (CheckScope::AllCreatures, who)
        }
        Some(_) => return Err("engine:target ban set of an effect".to_owned()),
    };
    // An effect has no source permanent to read a value from.
    if (by.needs | who.needs) & needs::OPERANDS != 0 {
        return Err("engine:target ban source".to_owned());
    }
    Ok(Check {
        kind: Kind::CantBeTargeted,
        scope,
        who,
        by,
        ..Check::NONE
    })
}

/// Whether `c` is a condition on "attacking alone" (CR 506.5), read as a check flag.
pub fn alone_cond(c: &gx_ir::statics::StaticCond) -> bool {
    use gx_ir::statics::StaticCond::{HostAttackingAlone, SourceAttackingAlone};
    matches!(c, SourceAttackingAlone | HostAttackingAlone)
}

/// The check flag of a static gated on "attacking alone" (CR 506.5): zero for
/// any other static. Such a static serves only a lone "can't be blocked" rule
/// (`engine:attacking alone condition` otherwise): it has no layer condition.
pub fn alone_flags(s: &gx_ir::statics::StaticAbility) -> Result<u8, Refusal> {
    if !s.cond.as_ref().is_some_and(alone_cond) {
        return Ok(0);
    }
    match &s.changes[..] {
        [gx_ir::change::Change::Rule(x)] if **x == Rule::CantBeBlocked => Ok(
            if s.cond == Some(gx_ir::statics::StaticCond::HostAttackingAlone) {
                gx_prog::combat::flags::HOST_ATTACKING_ALONE
            } else {
                gx_prog::combat::flags::SOURCE_ATTACKING_ALONE
            },
        ),
        _ => Err("engine:attacking alone condition".to_owned()),
    }
}

/// The check of "can't be blocked as long as it's attacking alone" over the
/// static scope `sc` (CR 506.5, 509.1b): the source's own check, which no
/// blocker passes while it holds: the source itself, or, for the host's
/// condition, the object the source is attached to. Any other scope refuses.
fn unblockable_alone(sc: &IrScope, flags: u8) -> Result<Check, Refusal> {
    let host = flags & gx_prog::combat::flags::HOST_ATTACKING_ALONE != 0;
    let scope = match (sc, host) {
        (IrScope::This | IrScope::Objects(ObjSet::One(ObjRef::Source)), false) => {
            CheckScope::SelfOnly
        }
        (IrScope::Attached | IrScope::Objects(ObjSet::One(ObjRef::AttachedToSource)), true) => {
            CheckScope::Attached
        }
        _ => return Err("engine:attacking alone scope".to_owned()),
    };
    Ok(Check {
        kind: Kind::CantBeBlockedBy,
        scope,
        flags,
        pips: [0; 8],
        who: Filter::ANY,
        by: Filter::ANY,
        ..Check::NONE
    })
}

/// The check a `Rule::CantBlockMatching` `what` over the static scope `sc` (the
/// blockers) compiles to (CR 509.1b): "`sc` can't block `what`" is "`what`
/// can't be blocked by `sc`", so the attacker side is `what` and the blocker
/// side, the `by`, is the static's own subject: the source, the object it is
/// attached to, or a battlefield set's filter (tested as blockers are
/// declared, so it may read the source's power, CR 509.1b). An attacker side
/// of the source or its attached object is that check's own scope; any other
/// must read only the attacker itself ([`self_read`]), as a `who` does.
pub fn cant_block(what: &IrFilter, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    let by = match sc {
        IrScope::This | IrScope::Objects(ObjSet::One(ObjRef::Source)) => {
            IrFilter::SameObject(ObjRef::Source)
        }
        IrScope::Attached => IrFilter::SameObject(ObjRef::AttachedToSource),
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => filter.clone(),
        _ => return Err("engine:cant block scope".to_owned()),
    };
    let (scope, who) = match what {
        IrFilter::SameObject(ObjRef::Source) => (CheckScope::SelfOnly, Filter::ANY),
        IrFilter::SameObject(ObjRef::AttachedToSource) => (CheckScope::Attached, Filter::ANY),
        f if self_read(f) => (CheckScope::AllCreatures, any_creature(f, st)?),
        _ => return Err("engine:cant block who".to_owned()),
    };
    Ok(Check {
        kind: Kind::CantBeBlockedBy,
        scope,
        flags: 0,
        pips: [0; 8],
        who,
        by: if crate::toggle::on("cant-block-every-blocker") {
            Filter::ANY
        } else {
            crate::filter::compile_with(
                &by,
                Site::Combat,
                st,
                crate::filter::fills::COMBAT_BLOCKER,
            )?
        },
        ..Check::NONE
    })
}

/// The second ability unleash gives (CR 702.98a, 611.3a, 613.1f): the objects
/// of the granter's set with a +1/+1 counter (`plus_one`) on them can't block,
/// while the granter gives it. A combat check of the granter's face, read as
/// blockers are declared, so it ends with the granter and with the counter.
pub fn unleash_bar(set: &IrFilter, st: &Subtypes) -> Result<Check, Refusal> {
    let with_counter = IrFilter::Counters {
        kind: gx_ir::effect::Counter::PlusOne,
        cmp: gx_ir::value::Cmp::Ge,
        value: gx_ir::value::Value::Fixed(1),
    };
    let scope = IrScope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        // Wrong compile (CR 702.98a): the granter's set is dropped.
        filter: if crate::toggle::on("granted-unleash-bar-any-seat") {
            with_counter
        } else {
            IrFilter::AllOf(vec![set.clone(), with_counter])
        },
    });
    cant_block(&IrFilter::Any, &scope, st)
}

/// The check a `Rule::MaxBlockers(n)` or `Rule::MinBlockers(n)` over `sc`
/// compiles to (CR 509.1b, 702.111a): `n` rides in the first pip byte.
fn blocker_limit(kind: Kind, n: u8, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    let (scope, who) = group(sc, st)?;
    let mut pips = [0; 8];
    pips[0] = n;
    Ok(Check {
        kind,
        scope,
        flags: 0,
        pips,
        who,
        by: Filter::ANY,
        ..Check::NONE
    })
}
pub fn max_blockers(n: u8, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    blocker_limit(Kind::MaxBlockers, n, sc, st)
}

/// The check of an effect-made `Rule::MaxBlockers(n)` on the one creature of its record (CR 509.1b).
pub(crate) fn max_blockers_effect(n: u8) -> Check {
    let mut pips = [0; 8];
    pips[0] = n;
    Check {
        kind: Kind::MaxBlockers,
        scope: CheckScope::SelfOnly,
        pips,
        ..Check::NONE
    }
}
pub fn min_blockers(n: u8, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    blocker_limit(Kind::MinBlockers, n, sc, st)
}

/// The check a `Rule::Company` over `sc` compiles to (CR 506.5, 508.1c, 509.1b). A filter of the
/// others reads the check's source as the creature itself, so then the static must be its own; so
/// must one that asks for others at all, or be its host's.
pub fn company(r: &Rule, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    let Rule::Company {
        blocks,
        least,
        most,
        others,
    } = r
    else {
        return Err("engine:blocked by scope".to_owned());
    };
    let (scope, who) = match sc {
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) if *filter == IrFilter::Type(gx_ir::filter::CardType::Creature) => {
            (CheckScope::AllCreatures, Filter::ANY)
        }
        _ => group(sc, st)?,
    };
    let own = scope == CheckScope::SelfOnly;
    let any = *others == IrFilter::Any;
    if !(own || *least == 0 || (scope == CheckScope::Attached && any)) {
        return Err("engine:company scope".to_owned());
    }
    Ok(Check {
        kind: Kind::Company,
        scope,
        flags: 0,
        pips: gx_prog::combat::company::pips(
            *blocks,
            *least,
            most.unwrap_or(gx_prog::combat::company::NO_LIMIT),
        ),
        who,
        by: if any {
            Filter::ANY
        } else {
            crate::filter::compile_with(
                others,
                Site::Combat,
                st,
                crate::filter::fills::COMBAT_BLOCKER,
            )?
        },
        ..Check::NONE
    })
}

/// The check a `Rule::BlocksDespite` over the blockers of `sc` compiles to (CR 509.1b, 609.4).
pub fn despite(what: AsThough, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    use gx_prog::combat::despite::{EVERY, HAS_SHADOW, NO_SHADOW, NO_WALK, UNTAPPED, WALK, WHAT};
    let (scope, who) = group(sc, st)?;
    let (what, walk) = match what {
        AsThough::NoWalk(walk) => (NO_WALK, walk),
        AsThough::NoShadow => (NO_SHADOW, None),
        AsThough::HasShadow => (HAS_SHADOW, None),
        AsThough::Untapped => (UNTAPPED, None),
    };
    // Wrong compile (CR 702.14c): one landwalk is read as all of them.
    let walk = walk.filter(|_| !crate::toggle::on("one-landwalk-is-every"));
    let mut pips = [0; 8];
    pips[WALK] = walk.unwrap_or(0);
    pips[EVERY] = u8::from(what == NO_WALK && walk.is_none());
    pips[WHAT] = what;
    Ok(Check {
        kind: Kind::Despite,
        scope,
        flags: 0,
        pips,
        who,
        by: Filter::ANY,
        ..Check::NONE
    })
}

/// The check a `Rule::AssignAsUnblocked` over `sc` compiles to (CR 510.1c, 609.4): 1 for one
/// that is no choice.
pub fn as_unblocked(may: bool, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    blocker_limit(Kind::AssignAsUnblocked, u8::from(!may), sc, st)
}

/// The same check of a resolving effect on `scope`: its one locked object, or a set read as the
/// damage is assigned (CR 611.2a, 611.2c).
pub fn as_unblocked_effect(may: bool, scope: CheckScope) -> Check {
    Check {
        kind: Kind::AssignAsUnblocked,
        scope,
        pips: [u8::from(!may), 0, 0, 0, 0, 0, 0, 0],
        ..Check::NONE
    }
}

/// The check a `Rule::BlockExtra(n)` over `sc` compiles to (CR 509.1a): the creatures in scope
/// can block `n` creatures more than one, [`gx_prog::combat::ANY_NUMBER`] any number.
pub fn block_extra(n: u8, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    blocker_limit(Kind::BlockExtra, extra(n), sc, st)
}

/// The same with the number `n` read as blockers are declared (`Rule::BlockExtraEach`).
pub fn block_extra_each(n: &Value, sc: &IrScope, st: &Subtypes) -> Result<Check, Refusal> {
    let times = crate::filter::declared_number(n, st)
        .map_err(|_| "engine:block extra number".to_owned())?;
    Ok(Check {
        each: 1,
        times,
        ..blocker_limit(Kind::BlockExtra, 0, sc, st)?
    })
}

/// The same check of an effect's one locked object (CR 611.2a, 611.2c).
pub fn block_extra_effect(n: u8) -> Check {
    // Wrong compile (scenario mutant `BlockExtraEffectDropped`): the effect allows nothing.
    let n = if crate::toggle::on("block-extra-effect-dropped") {
        0
    } else {
        extra(n)
    };
    Check {
        kind: Kind::BlockExtra,
        scope: CheckScope::SelfOnly,
        flags: 0,
        pips: [n, 0, 0, 0, 0, 0, 0, 0],
        who: Filter::ANY,
        by: Filter::ANY,
        ..Check::NONE
    }
}

/// The count a [`Kind::BlockExtra`] check carries for `Rule::BlockExtra(n)`.
fn extra(n: u8) -> u8 {
    let any = n == gx_prog::combat::ANY_NUMBER;
    match n {
        // Wrong compile (scenario mutant `AnyNumberIsOneMore`): any number is one more.
        _ if any && crate::toggle::on("block-any-number-is-one-more") => 1,
        // Wrong compile (scenario mutant `BlockExtraIsTheTotal`): the number is all it can block.
        n if !any && crate::toggle::on("block-extra-is-the-total") => n - 1,
        n => n,
    }
}

/// The check of an effect's "assigns no combat damage" on one locked object (CR 510.1a).
pub fn no_combat_damage() -> Check {
    Check {
        kind: Kind::NoCombatDamage,
        ..Check::default()
    }
}

/// The check of an effect whose locked objects alone can attack (CR 508.1c, 611.2c).
pub fn only_these_attack() -> Check {
    Check {
        kind: Kind::OnlyTheseAttack,
        ..Check::NONE
    }
}

/// The check of a `Rule::MustBlock` effect on a locked object or live creature
/// scope (CR 509.1c, 611.2c).
pub fn block_require(scope: CheckScope) -> Check {
    Check {
        kind: Kind::BlockRequire,
        scope,
        ..Check::NONE
    }
}

/// The check of a `Rule::MustBlockObject` effect on one locked blocker
/// (CR 509.1c, 611.2c): `pips[0] == 0` reads the attacker from `CeRecord.src`,
/// `pips[0] == 1` from `CeRecord.regs[0..2]`.
pub fn block_object_effect(from_regs: bool) -> Check {
    Check {
        kind: Kind::LureRequire,
        scope: CheckScope::SelfOnly,
        pips: [u8::from(from_regs), 0, 0, 0, 0, 0, 0, 0],
        ..Check::NONE
    }
}

/// The check of a `Rule::CantBlockMatching(SameObject(Source))` effect on one
/// locked blocker (CR 509.1b, 611.2c): `pips[0] == 1` marks `CeRecord.src` as
/// the attacker and `CeRecord.scope` as the barred blocker.
pub fn cant_block_source_effect() -> Check {
    Check {
        kind: Kind::CantBeBlockedBy,
        scope: CheckScope::SelfOnly,
        pips: [1, 0, 0, 0, 0, 0, 0, 0],
        ..Check::NONE
    }
}

/// The creature scope a plain battlefield creature filter names for a
/// [`Kind::LureRequire`] or [`Kind::BlockRequire`] check (CR 509.1c): `gx-core`
/// tests only the check's `scope` (not `who`), so any narrowing atom beyond
/// `Creature` and at most one controller relation returns `None`.
pub(crate) fn plain_creatures_scope(f: &IrFilter) -> Option<CheckScope> {
    let mut parts = Vec::new();
    flatten(f, &mut parts);
    let mut ctl: Option<Relation> = None;
    for p in parts {
        match p {
            IrFilter::Any
            | IrFilter::Permanent
            | IrFilter::Zone(Zone::Battlefield)
            | IrFilter::Type(gx_ir::filter::CardType::Creature) => {}
            IrFilter::Controller(r @ (Relation::You | Relation::Opponent))
                if ctl.is_none() || ctl == Some(*r) =>
            {
                ctl = Some(*r);
            }
            _ => return None,
        }
    }
    Some(match ctl {
        Some(Relation::You) => CheckScope::YourCreatures,
        Some(Relation::Opponent) => CheckScope::OpponentsCreatures,
        None => CheckScope::AllCreatures,
        _ => return None,
    })
}

/// The creature scope of a combat-requirement check (`LureRequire`,
/// `BeBlockedRequire`, `AttackHostController`), refusing with `err` for any
/// unsupported scope.
fn req_scope(sc: &IrScope, err: &str) -> Result<CheckScope, Refusal> {
    match sc {
        IrScope::This | IrScope::Objects(ObjSet::One(ObjRef::Source)) => Ok(CheckScope::SelfOnly),
        IrScope::Attached | IrScope::Objects(ObjSet::One(ObjRef::AttachedToSource)) => {
            Ok(CheckScope::Attached)
        }
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => plain_creatures_scope(filter).ok_or_else(|| err.to_owned()),
        _ => Err(err.to_owned()),
    }
}

/// The attackers a lure is on (CR 509.1c): [`req_scope`], or those of a set the check's `who` names, "this
/// creature or enchanted creature" among them.
fn lured(sc: &IrScope, st: &Subtypes) -> Result<(CheckScope, Filter), Refusal> {
    fn named(f: &IrFilter) -> bool {
        match f {
            IrFilter::AllOf(v) | IrFilter::AnyOf(v) => v.iter().all(named),
            f => {
                matches!(
                    f,
                    IrFilter::SameObject(ObjRef::Source | ObjRef::AttachedToSource)
                ) || self_read(f)
            }
        }
    }
    let plain = req_scope(sc, "engine:lure scope");
    match sc {
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) if plain.is_err() && named(filter) => {
            Ok((CheckScope::AllCreatures, any_creature(filter, st)?))
        }
        _ => plain.map(|scope| (scope, Filter::ANY)),
    }
}

/// The check a static combat-requirement rule (`MustBeBlockedByAll`,
/// `MustBeBlockedByAllMatching`, `MustBeBlocked`, `MustAttackHostController`,
/// or an attack-where rule, [`attack_where`]) over static scope `sc` compiles to (CR 508.1d, 509.1c), gated by `flags`
/// (CR 611.3a).
pub fn combat_req(x: &Rule, sc: &IrScope, flags: u8, st: &Subtypes) -> Result<Check, Refusal> {
    if crate::rule::kind(x) == RuleKind::AttackWhere {
        return attack_where(x, sc, flags, st);
    }
    if *x == Rule::CantBeBlocked {
        return unblockable_alone(sc, flags);
    }
    let mut who = Filter::ANY;
    let mut lure = || {
        let (scope, on) = lured(sc, st)?;
        who = on;
        Ok::<_, Refusal>(scope)
    };
    let (kind, scope, by) = match x {
        Rule::MustBeBlockedByAll => (Kind::LureRequire, lure()?, Filter::ANY),
        Rule::MustBeBlockedByAllMatching(f) => (
            Kind::LureRequire,
            lure()?,
            crate::filter::compile_with(f, Site::Combat, st, crate::filter::fills::COMBAT)?,
        ),
        Rule::MustBeBlocked => (
            Kind::BeBlockedRequire,
            req_scope(sc, "engine:must be blocked scope")?,
            Filter::ANY,
        ),
        Rule::MustBeBlockedByTwo | Rule::MustBeBlockedByExactlyOne => (
            Kind::BeBlockedRequire,
            req_scope(sc, "engine:must be blocked scope")?,
            Filter::ANY,
        ),
        Rule::MustBeBlockedBy(f) => (
            Kind::BeBlockedRequire,
            req_scope(sc, "engine:must be blocked scope")?,
            crate::filter::compile_with(f, Site::Combat, st, crate::filter::fills::COMBAT)?,
        ),
        Rule::MustBlock => (
            Kind::BlockRequire,
            req_scope(sc, "engine:must block scope")?,
            Filter::ANY,
        ),
        Rule::MustAttackHostController => (
            Kind::AttackHostController,
            req_scope(sc, "engine:attack host controller scope")?,
            Filter::ANY,
        ),
        Rule::MustAttackOneOf(f) => (
            Kind::AttackHostController,
            req_scope(sc, "engine:attack one of scope")?,
            crate::layout::quality::combat(f, st)?,
        ),
        Rule::MayExert => (
            Kind::MayExert,
            req_scope(sc, "engine:may exert scope")?,
            Filter::ANY,
        ),
        Rule::MayEnlist => (
            Kind::MayEnlist,
            req_scope(sc, "engine:may enlist scope")?,
            Filter::ANY,
        ),
        _ => return Err("engine:combat req scope".to_owned()),
    };
    let mut pips = [0; 8];
    pips[be_blocked::WHAT] = match x {
        Rule::MustBeBlockedByTwo => be_blocked::TWO,
        Rule::MustBeBlockedByExactlyOne => be_blocked::EXACTLY_ONE,
        Rule::MustBeBlockedBy(_) => be_blocked::KIND,
        _ => be_blocked::ONE,
    };
    Ok(Check {
        kind,
        scope,
        flags,
        pips,
        who,
        by,
        ..Check::NONE
    })
}

/// The check of a static "is goaded" ([`Rule::Goad`] in a static, CR 701.15b):
/// the creatures in the static's scope avoid attacking the source's controller
/// while they can attack another player. Its other half, the attack
/// requirement, is the part [`crate::rule::MUST_ATTACK`] (`crate::statics`).
pub fn goaded(sc: &IrScope, conditional: bool, st: &Subtypes) -> Result<Check, Refusal> {
    if conditional {
        return Err("engine:goad condition".to_owned());
    }
    let (scope, who) = group(sc, st).map_err(|_| "engine:goad scope".to_owned())?;
    // CR 701.15b: whoever asks if a creature is goaded has no value or attachment to give.
    if who.needs & (needs::OPERANDS | needs::ATTACHED | needs::CHOSEN) != 0 {
        return Err("engine:goad scope".to_owned());
    }
    Ok(Check {
        kind: Kind::GoadedBySource,
        scope,
        flags: 0,
        pips: [0; 8],
        who,
        by: Filter::ANY,
        ..Check::NONE
    })
}

/// The check a [`Rule::CantAttackYou`] of a resolved effect compiles to: on the creatures of the player
/// whom its record holds (CR 508.1c, 611.2a).
pub fn attack_where_effect(x: &Rule, st: &Subtypes) -> Result<Check, Refusal> {
    let any = IrScope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: IrFilter::Type(gx_ir::filter::CardType::Creature),
    });
    let mut c = attack_where(x, &any, 0, st)?;
    c.scope = CheckScope::ThatPlayers;
    Ok(c)
}

/// The check of a resolved effect that has the creatures of the player whom its record holds attack the
/// player who made it (CR 508.1d, 611.2c).
pub fn attack_me_effect() -> Check {
    Check {
        kind: Kind::AttackHostController,
        scope: CheckScope::ThatPlayers,
        ..Check::NONE
    }
}

/// The check a [`Rule::CantAttackYou`] of a resolved effect compiles to over the live battlefield set `on`,
/// everyone's creatures (CR 508.1c, 611.2c).
pub fn attack_where_live(x: &Rule, on: &ObjSet, st: &Subtypes) -> Result<Check, Refusal> {
    let c = attack_where(x, &IrScope::Objects(on.clone()), 0, st)?;
    if c.scope != CheckScope::AllCreatures || asks_source(&c.who) {
        return Err("engine:attack where effect set".to_owned());
    }
    Ok(c)
}

/// The static `s` when it says that the creatures of a set that compares with a number of objects can't
/// attack ("creatures with power greater than the number of cards in your hand", CR 508.1c): no layer counts
/// objects for a scope, so the rule is a check, asked as attackers are declared. It bars every defender:
/// each lacks a permanent that is in a library.
pub(crate) fn at_declaration(
    s: &gx_ir::statics::StaticAbility,
) -> Option<gx_ir::statics::StaticAbility> {
    use gx_ir::change::Change;
    use gx_ir::value::Value;
    fn counts(f: &IrFilter) -> bool {
        match f {
            IrFilter::AllOf(v) => v.iter().any(counts),
            f => matches!(f, IrFilter::Compare(_, _, Value::Count(_))),
        }
    }
    let IrScope::Objects(ObjSet::Zone { filter, .. }) = &s.scope else {
        return None;
    };
    let alone = matches!(s.changes.as_slice(), [Change::Rule(r)] if **r == Rule::CantAttack);
    let bar = Rule::CantAttackUnless(IrFilter::Zone(Zone::Library));
    (alone && counts(filter)).then(|| gx_ir::statics::StaticAbility {
        changes: vec![Change::Rule(Box::new(bar))],
        ..s.clone()
    })
}

/// The check a [`Rule::CantAttackYou`], [`Rule::AttackNearest`], [`Rule::CantBlockUnless`] or [`Rule::CantAttackUnless`]
/// (`CantAttackIf`) over the
/// static scope `sc` compiles to (CR 508.1c, 802.3a), gated by `flags`
/// (CR 611.3a). The scope is the static's own subject, as a blocker rule's is
/// ([`group`]); the "you" is the source's controller for the first and the
/// defending player for the second's `by` (the engine reads it so).
pub fn attack_where(x: &Rule, sc: &IrScope, flags: u8, st: &Subtypes) -> Result<Check, Refusal> {
    let (scope, who) = group(sc, st).map_err(|_| "engine:attack where scope".to_owned())?;
    let (kind, flags, by) = attack_where_rule(x, flags, st)?;
    let mut pips = [0; 8];
    pips[gx_prog::combat::company::ROLE] = u8::from(matches!(x, Rule::CantBlockUnless(_)));
    match x {
        Rule::AttackDespite { despite, .. } => {
            pips[attack_despite::WHAT] = match despite {
                AttackBar::Sickness => attack_despite::SICK,
                AttackBar::Defender => attack_despite::DEFENDER,
            };
        }
        Rule::MaxAttackersOnSelf(n) => pips[0] = *n,
        _ => {}
    }
    Ok(Check {
        kind,
        scope,
        flags,
        pips,
        who,
        by,
        ..Check::NONE
    })
}

fn attack_where_rule(x: &Rule, flags: u8, st: &Subtypes) -> Result<(Kind, u8, Filter), Refusal> {
    Ok(match x {
        Rule::CantAttackYou { what, owner } => (
            Kind::CantAttackYou,
            flags
                | match what {
                    Attacked::Player => 0,
                    Attacked::PlayerOrPlaneswalkers => gx_prog::combat::flags::OR_PLANESWALKERS,
                    Attacked::Permanents | Attacked::Matching(_) => {
                        gx_prog::combat::flags::PERMANENTS
                    }
                    Attacked::Planeswalkers => return Err("engine:attack where walkers".to_owned()),
                }
                | if *owner {
                    gx_prog::combat::flags::OWNER
                } else {
                    0
                },
            match what {
                Attacked::Matching(f) => {
                    let fills = crate::filter::fills::COMBAT_BLOCKER;
                    crate::filter::compile_with(f, Site::Combat, st, fills)?
                }
                _ => Filter::ANY,
            },
        ),
        Rule::CantAttackUnless(f @ IrFilter::Player(_)) | Rule::CantBlockUnless(f) => (
            Kind::CantAttackUnless,
            flags,
            crate::layout::quality::combat(f, st)?,
        ),
        // CR 508.1b, 508.1c: such a player can't be attacked, what is theirs can.
        Rule::CantAttackIf(f @ IrFilter::Player(_)) => (
            Kind::CantAttackUnless,
            flags | gx_prog::combat::flags::DEFENDER_CONTROLS | gx_prog::combat::flags::PLAYER_ONLY,
            crate::layout::quality::combat(f, st)?,
        ),
        Rule::CantAttackUnless(f) | Rule::CantAttackIf(f) => (
            Kind::CantAttackUnless,
            if matches!(x, Rule::CantAttackIf(_)) {
                flags | gx_prog::combat::flags::DEFENDER_CONTROLS
            } else {
                flags
            },
            crate::filter::compile_with(f, Site::Combat, st, crate::filter::fills::COMBAT)?,
        ),
        Rule::AttackNearest => (Kind::AttackNearest, flags, Filter::ANY),
        Rule::MaxAttackersOnSelf(_) => (Kind::MaxAttackersOnPermanent, flags, Filter::ANY),
        Rule::AttackDespite { whom, walkers, .. } => (
            Kind::AttackDespite,
            if *walkers {
                flags | gx_prog::combat::flags::OR_PLANESWALKERS
            } else {
                flags
            },
            match whom {
                IrFilter::Any => Filter::ANY,
                f => crate::layout::quality::combat(f, st)?,
            },
        ),
        _ => return Err("engine:attack where scope".to_owned()),
    })
}
