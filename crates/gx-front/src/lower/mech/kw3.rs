//! Keyword mechanics that expand into a triggered ability the compiler
//! already takes (02 "Keyword expansion"): For Mirrodin! (CR 702.163a), job
//! select (702.182a), fabricate (702.123a), mentor (702.134a) and, in
//! [`cascade`], cascade (702.85a) and, in [`mobilize`], mobilize (702.181a), and, in
//! [`firebending`], firebending (702.189a). Each wrong-compile branch sits behind `gx_front::toggle` for
//! the scenario mutants (`cr_compile_kw3`).

use super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::casting::Casting;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Counter, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, Prop, Zone};
use gx_ir::flow::Cond;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::{Cmp, Value as Num};

pub mod bargain;
pub mod cascade;
pub mod cascade_given;
pub mod cast_grant;
pub mod champion;
pub mod combat;
pub mod cumulative;
pub mod embalm;
pub mod encore;
pub mod ent_counters;
pub mod firebending;
pub mod frenzy;
pub mod kw4;
pub mod mayhem;
pub mod mobilize;
pub mod own_cast;
pub mod pick;
pub mod ravenous;
pub mod reconfigure;
pub mod recover;
pub mod scavenge;
mod soulbond;
pub mod transfigure;
pub mod transmute;
pub mod unearth;
pub mod vanishing;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &[
    "BattleCry",
    "Training",
    "ForMirrodin",
    "JobSelect",
    "Fabricate",
    "Mentor",
    "Bushido",
    "Graft",
    "Sunburst",
    "Riot",
    "Cascade",
    "Ripple",
    "Bloodthirst",
    "Casualty",
    "Bargain",
    "Replicate",
    "Conspire",
    "BloodthirstX",
    "JumpStart",
    "Fading",
    "Ravenous",
    "Vanishing",
    "VanishingEnters",
    "Escape",
    "Champion",
    "Enlist",
    "Soulbond",
    "LivingMetal",
    "Haunt",
];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("cost")) && null(x.get("filter"));
    let unit = plain && null(x.get("amount"));
    Some(match name {
        // CR 702.163a: on entering, make a 2/2 red Rebel token and attach to it.
        "ForMirrodin" if unit => Ok(equip_token(
            "Rebel",
            vec![Colour::R],
            (2, 2),
            ("for-mirrodin-attach-dropped", "for-mirrodin-on-attack"),
        )),
        // CR 702.182a: on entering, make a 1/1 colorless Hero token and attach to it.
        "JobSelect" if unit => Ok(equip_token(
            "Hero",
            Vec::new(),
            (1, 1),
            ("job-select-attach-dropped", "job-select-on-attack"),
        )),
        // Never one ability: their own modules make their abilities
        // (`dedup::push_ability`). CR 702.45a (two triggers); 702.58a, 702.44a,
        // 702.32a, 702.156a, 702.63a-b (entry counters and triggers); 702.153a,
        // 702.166a, 702.56a, 702.78a (an optional cost, a cast trigger); 702.72a, 702.95a.
        "Bushido" | "Graft" | "Sunburst" | "Fading" | "Ravenous" | "Vanishing"
        | "VanishingEnters" | "Casualty" | "Bargain" | "Replicate" | "Conspire" | "Champion"
        | "Soulbond" | "Haunt" => Err(refused()),
        // CR 702.154a: the optional cost to attack; the engine's own trigger
        // follows it.
        "Enlist" if unit => Ok(enlist()),
        "Enlist" => Err(refused()),
        "Fabricate" if plain => amount(x).map(fabricate).ok_or_else(refused),
        "Mentor" | "Training" if unit => Ok(attack_counter(name)),
        // CR 702.133a: a graveyard cast permission with a discard cost.
        "JumpStart" if unit => Ok(Ability::Casting(Box::new(Casting::JumpStart))),
        "JumpStart" => Err(refused()),
        // CR 702.138a: a graveyard cast for a cost of mana and other cards.
        "Escape" => escape(x).unwrap_or_else(|| Err(refused())),
        // CR 702.91a: each instance is its own triggered ability (702.91b).
        "BattleCry" if unit => Ok(battle_cry()),
        // CR 702.85a: the spell's own cast trigger.
        "Cascade" if unit => Ok(cascade::cascade()),
        // CR 702.60a: ripple is a cast trigger of the spell too.
        "Ripple" if plain => amount(x).map(cascade::ripple).ok_or_else(refused),
        "Ripple" => Err(refused()),
        // CR 702.161a: during your turn, this permanent is an artifact creature in addition to its other types.
        "LivingMetal" if unit => Ok(Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::Cda(Box::new(gx_ir::cda::Cda {
                change: gx_ir::cda::CdaChange::AddTypes(vec![
                    CardType::Artifact,
                    CardType::Creature,
                ]),
                cda: false,
            }))],
            // Wrong compile (scenario mutant, CR 702.161a): it is one on every turn.
            cond: (!toggle::on("living-metal-always-creature"))
                .then_some(gx_ir::statics::StaticCond::DuringYourTurn),
        })),
        "ForMirrodin" | "JobSelect" | "Fabricate" | "Mentor" | "BattleCry" | "Cascade"
        | "LivingMetal" => Err(refused()),
        _ => return sibling(name, x),
    })
}

/// The mechanics the sibling modules lower, each by its own names (CR 702.136a
/// riot and 702.54a bloodthirst among them), then [`later`]'s.
fn sibling(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    riot::mechanic(name, x)
        .or_else(|| bloodthirst::mechanic(name, x))
        .or_else(|| kw4::mechanic(name, x))
        .or_else(|| unearth::mechanic(name, x))
        .or_else(|| mobilize::mechanic(name, x))
        .or_else(|| unleash::mechanic(name, x))
        .or_else(|| pick::mechanic(name, x))
        .or_else(|| bestow::mechanic(name, x))
        .or_else(|| cumulative::mechanic(name, x))
        .or_else(|| scavenge::mechanic(name, x))
        .or_else(|| transmute::mechanic(name, x))
        .or_else(|| transfigure::mechanic(name, x))
        .or_else(|| recover::mechanic(name, x))
        .or_else(|| embalm::mechanic(name, x))
        .or_else(|| encore::mechanic(name, x))
        .or_else(|| later(name, x))
}

/// The keywords whose payment a spell's kick bits record (CR 702.33d), in the order a face is asked:
/// the names of one family, then the names it can't stand beside. `AdditionalCost` is an optional
/// additional cost with no name.
const KICK_BITS: [(&[&str], &[&str]); 5] = [
    (
        &["Offspring", "Squad"],
        &["Kicker", "Multikicker", "Entwine", "Buyback"],
    ),
    (
        &["Casualty"],
        &[
            "Kicker",
            "Multikicker",
            "Entwine",
            "Buyback",
            "Squad",
            "Offspring",
            "Bargain",
        ],
    ),
    (
        &["Bargain", "Teamwork", "AdditionalCost"],
        &[
            "Kicker",
            "Multikicker",
            "Entwine",
            "Buyback",
            "Squad",
            "Offspring",
            "Casualty",
        ],
    ),
    (
        &["Replicate"],
        &[
            "Kicker",
            "Multikicker",
            "Entwine",
            "Buyback",
            "Squad",
            "Offspring",
            "Casualty",
            "Bargain",
        ],
    ),
    (
        &["Conspire"],
        &[
            "Kicker",
            "Multikicker",
            "Entwine",
            "Buyback",
            "Squad",
            "Offspring",
            "Casualty",
            "Bargain",
            "Replicate",
        ],
    ),
];

/// Refuses a face that prints two of one family of [`KICK_BITS`], or one beside a name it can't
/// stand beside, as the family's first name there: the bits never mean two things on one face.
pub fn kick_bits(abs: &[Value]) -> Result<(), Refusal> {
    fn name(a: &Value) -> Option<&str> {
        let mut a = a;
        while kind(a) == Some("WithPresentation") {
            a = args(a).get("ability")?;
        }
        let x = args(a);
        match kind(a)? {
            "Mechanic" => x.get("mechanic").and_then(Value::str),
            "CostBranch" => x.get("keyword").and_then(Value::str),
            "Casting" => (x.get("AdditionalCost"))
                .and_then(crate::lower::casting::optional_part)
                .or_else(|| crate::lower::casting::paid_less_once(a))
                .map(|_| "AdditionalCost"),
            _ => None,
        }
    }
    let names: Vec<&str> = abs.iter().filter_map(name).collect();
    for (own, beside) in KICK_BITS {
        let mut mine = names.iter().filter(|n| own.contains(n));
        if let Some(first) = mine.next()
            && (mine.next().is_some() || names.iter().any(|n| beside.contains(n)))
        {
            return Err(format!("engine:mechanic {first}"));
        }
    }
    Ok(())
}

/// The trigger of a spell when it is cast that copies it `times` times if its kick cost was paid
/// (CR 702.153a, 702.78a, 702.56a); `copies` off is the wrong compile that never copies.
fn copy_on_cast(times: Num, copies: bool) -> Ability {
    let mut effects = vec![Effect::Intervening(Cond::Kicked)];
    if copies {
        effects.push(Effect::CopySpell(Box::new(gx_ir::effect::CopySpell {
            spell: ObjRef::Source,
            controller: PlayerRef::You,
            times,
            retarget: true,
            except: gx_ir::tokens::CopyExcept::default(),
        })));
    }
    Ability::Triggered {
        event: TriggerEvent::Cast {
            players: gx_ir::filter::PlayerSet::One(PlayerRef::You),
            spells: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    }
}

/// [`mechanic`] for the last of its children, kept apart for the length of one function.
fn later(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    trig::mechanic(name, x)
        .or_else(|| frenzy::mechanic(name, x))
        .or_else(|| reconfigure::mechanic(name, x))
        .or_else(|| firebending::mechanic(name, x))
        .or_else(|| beam::mechanic(name, x))
        .or_else(|| combat::mechanic(name, x))
        .or_else(|| own_cast::mechanic(name, x))
        .or_else(|| mayhem::mechanic(name, x))
}

/// The abilities of a printed bushido, casualty, fading or soulbond ability `a`, which lower to
/// several (`dedup::push_ability`), or `None` when `a` is none of them.
pub fn cost_and_triggers(
    a: &Value,
    face: Option<&gx_ir::cost::ManaCost>,
) -> Option<Result<Vec<Ability>, Refusal>> {
    bushido::abilities(a)
        .or_else(|| casualty::abilities(a))
        .or_else(|| bargain::abilities(a))
        .or_else(|| crate::lower::casting::paid_less_rules(a))
        .or_else(|| replicate::abilities(a))
        .or_else(|| conspire::abilities(a, face))
        .or_else(|| ent_counters::abilities(a))
        .or_else(|| ravenous::abilities(a))
        .or_else(|| vanishing::abilities(a))
        .or_else(|| champion::abilities(a))
        .or_else(|| soulbond::abilities(a))
}

/// Whether this module or its child lowers mechanic `m`.
pub fn lowers(m: &str) -> bool {
    MECHANICS.contains(&m)
        || kw4::MECHANICS.contains(&m)
        || unearth::MECHANICS.contains(&m)
        || mobilize::MECHANICS.contains(&m)
        || firebending::MECHANICS.contains(&m)
        || beam::MECHANICS.contains(&m)
        || combat::MECHANICS.contains(&m)
        || own_cast::MECHANICS.contains(&m)
        || mayhem::MECHANICS.contains(&m)
        || unleash::MECHANICS.contains(&m)
        || pick::MECHANICS.contains(&m)
        || bestow::MECHANICS.contains(&m)
        || cumulative::MECHANICS.contains(&m)
        || scavenge::MECHANICS.contains(&m)
        || transmute::MECHANICS.contains(&m)
        || transfigure::MECHANICS.contains(&m)
        || recover::MECHANICS.contains(&m)
        || reconfigure::MECHANICS.contains(&m)
        || embalm::MECHANICS.contains(&m)
        || encore::MECHANICS.contains(&m)
        || trig::MECHANICS.contains(&m)
        || frenzy::MECHANICS.contains(&m)
}

/// A positive constant `amount`.
fn amount(x: &Value) -> Option<i32> {
    x.get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0)
}

/// "When this enters" (CR 603.6a).
fn enters() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::SameObject(ObjRef::Source),
    }
}

/// "Whenever this creature attacks" (CR 508.1, 508.3a).
fn attacks() -> TriggerEvent {
    TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source))
}

/// "This creature's power", read as the ability resolves or, gone, as it
/// last existed (CR 608.2h).
fn source_power() -> Num {
    Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)))
}

/// One +1/+1 counter on `on`.
fn counter(on: ObjRef, n: i32) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(on),
        counter: Counter::PlusOne,
        count: Num::Fixed(n),
    }
}

/// The enters trigger of an Equipment that creates a creature token and
/// attaches itself to it (CR 702.163a, 702.182a); the wrong compile only
/// creates the token.
fn equip_token(
    subtype: &str,
    colours: Vec<Colour>,
    pt: (i16, i16),
    (wrong, wrong_when): (&'static str, &'static str),
) -> Ability {
    let tokens = Box::new(CreateTokens {
        count: Num::Fixed(1),
        who: PlayerRef::You,
        face: TokenFace {
            name: None,
            types: vec![CardType::Creature],
            supertypes: Vec::new(),
            subtypes: vec![subtype.to_owned()],
            colours,
            pt: Some(pt),
            abilities: Vec::new(),
            back: None,
            tapped: false,
        },
    });
    let effect = if toggle::on(wrong) {
        Effect::CreateTokens(tokens)
    } else {
        Effect::CreateTokenAndAttach(tokens)
    };
    // The wrong compile `wrong_when` waits for the Equipment's attack, not its entry.
    let event = if toggle::on(wrong_when) {
        attacks()
    } else {
        enters()
    };
    Ability::Triggered {
        event,
        body: Body {
            targets: Vec::new(),
            effects: vec![effect],
            ..Default::default()
        },
    }
}

/// CR 702.123a: fabricate N is an enters trigger: N +1/+1 counters on it, or
/// else N 1/1 colorless Servo tokens. When the permanent is gone, no counter can be put on it:
/// the choice offers only what can be done (`gx-compile::routine::choose_among`, CR 608.2d), so the
/// Servos are made. The wrong compile always puts the counters.
fn fabricate(n: i32) -> Ability {
    let servos = Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(n),
        who: PlayerRef::You,
        face: TokenFace {
            name: None,
            types: vec![CardType::Artifact, CardType::Creature],
            supertypes: Vec::new(),
            subtypes: vec!["Servo".to_owned()],
            colours: Vec::new(),
            pt: Some((1, 1)),
            abilities: Vec::new(),
            back: None,
            tapped: false,
        },
    }));
    let counters = counter(ObjRef::Source, n);
    let choice = Effect::ChooseOne(Box::new([vec![counters.clone()], vec![servos]]));
    let effect = if toggle::on("fabricate-always-counters") {
        counters
    } else {
        choice
    };
    Ability::Triggered {
        event: enters(),
        body: Body {
            targets: Vec::new(),
            effects: vec![effect],
            ..Default::default()
        },
    }
}

/// CR 702.134a: mentor is an attack trigger: a +1/+1 counter on an attacking
/// creature of lesser power. The wrong compile
/// drops the power test.
fn mentor() -> Ability {
    let mut filter = vec![Filter::Type(CardType::Creature), Filter::Attacking];
    if !toggle::on("mentor-any-power") {
        filter.push(Filter::Compare(Prop::Power, Cmp::Lt, source_power()));
    }
    Ability::Triggered {
        event: attacks(),
        body: Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::AllOf(filter),
                players: Players::All,
            }],
            // Wrong compile (CR 702.134a): the mentor grows itself, not its target.
            effects: vec![counter(
                if toggle::on("mentor-counter-on-self") {
                    ObjRef::Source
                } else {
                    ObjRef::Target(0)
                },
                1,
            )],
            ..Default::default()
        },
    }
}

/// The attack trigger of mentor (CR 702.134a) or training (CR 702.149a).
fn attack_counter(name: &str) -> Ability {
    if name == "Mentor" {
        mentor()
    } else {
        training()
    }
}

/// CR 702.149a: training is an attack trigger of the creature itself, with
/// the event's own condition (CR 603.2, 603.4): at least one other attacking
/// creature has power greater than this creature's. It is tested when the
/// creature attacks, and the counter goes on the source. The wrong
/// compiles drop the power test, or put the counter on the greater attacker.
fn training() -> Ability {
    let mut filter = vec![
        Filter::Type(CardType::Creature),
        Filter::Attacking,
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ];
    if !toggle::on("training-any-power") {
        filter.push(Filter::Compare(Prop::Power, Cmp::Gt, source_power()));
    }
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(filter),
    };
    let seen = Cond::Compare(Num::Count(Box::new(set)), Cmp::Ge, Num::Fixed(1));
    Ability::Triggered {
        event: attacks(),
        body: Body {
            targets: Vec::new(),
            effects: vec![
                Effect::Intervening(Cond::OnEvent(Box::new(seen))),
                counter(ObjRef::Source, 1),
            ],
            ..Default::default()
        },
    }
}

/// CR 702.91a: battle cry is an attack trigger: each other attacking creature
/// gets +1/+0 until end of turn. The set is fixed when the
/// ability resolves (CR 611.2c). The wrong compile pumps the source too.
fn battle_cry() -> Ability {
    let mut filter = vec![Filter::Type(CardType::Creature), Filter::Attacking];
    if !toggle::on("battle-cry-pumps-source") {
        filter.push(Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))));
    }
    Ability::Triggered {
        event: attacks(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: if toggle::on("battle-cry-never-ends") {
                    Duration::Indefinite
                } else {
                    Duration::EndOfTurn
                },
                changes: vec![Change::Pump {
                    power: Amount::Fixed(1),
                    toughness: Amount::Fixed(0),
                }],
                on: Recipient::Objects(ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(filter),
                }),
            })],
            ..Default::default()
        },
    }
}

/// CR 702.154a: enlist's static ability, an optional cost to attack with this
/// creature.
fn enlist() -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Rule(Box::new(Rule::MayEnlist))],
        cond: None,
    })
}

/// Escape's one casting ability (CR 702.138a): the node carries only its cost,
/// which the alternative-cost family reads (its parts are mana and one move).
fn escape(x: &Value) -> Option<Result<Ability, Refusal>> {
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return None;
    }
    let cost = x.get("cost").filter(|c| !c.is_null())?;
    Some(
        crate::lower::casting::alternative(cost).and_then(|c| match c {
            Casting::AlternativeCost(c) => Ok(Ability::Casting(Box::new(Casting::Escape(c)))),
            _ => Err("engine:mechanic Escape".to_owned()),
        }),
    )
}

pub mod beam;
pub mod bestow;
pub mod bloodthirst;
pub mod bushido;
pub mod casualty;
pub mod conspire;
pub mod graft;
pub mod replicate;
pub mod riot;
pub mod sunburst;

/// Graft's or sunburst's abilities, or `None` for another keyword.
pub(in crate::lower) fn graft_or_sunburst(
    a: &Value,
    types: &[gx_ir::filter::CardType],
) -> Option<Result<Vec<Ability>, Refusal>> {
    graft::abilities(a).or_else(|| sunburst::abilities(a, types))
}

pub mod trig;
pub mod unleash;
