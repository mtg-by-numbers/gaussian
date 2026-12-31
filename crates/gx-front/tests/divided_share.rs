//! The M1T-5 lane (`gx_front::lower::lanes::m1_t5`): "N damage divided as you
//! choose among up to K targets" lowers to K targets, the body's divided form
//! and one damage per target reading its own share (CR 601.2d, 120.2). Any
//! other shape keeps its refusal. Samples are written by hand in the
//! parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Counter, Effect, Recipient, TargetForm, TargetKind};
use gx_front::ir::filter::{ObjRef, ObjSet};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

/// A spell dividing `distribute` among targets of `count`, dealing `damage`.
fn spell(count: &str, distribute: &str, damage: &str) -> Value {
    let src = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{count},"distribute":{distribute},"filter":{{"kind":"Any"}},"kind":"DamageRecipient","players":null,"slot":0}}]}},"body":{{"instructions":[{damage}]}}}}}}"#
    );
    parse(src.as_bytes()).expect("sample parses")
}

const CONSTANT_3: &str = r#"{"args":3,"kind":"Constant"}"#;
const UP_TO_3: &str = r#"{"UpTo":{"args":3,"kind":"Constant"}}"#;
const BETWEEN_1_3: &str = r#"{"Between":{"maximum":{"args":3,"kind":"Constant"},"minimum":{"args":1,"kind":"Constant"}}}"#;
const DAMAGE: &str = r#"{"args":{"operation":{"args":{"additional":[],"amount":{"args":0,"kind":"DistributedShare"},"preventable":true,"recipients":{"args":0,"kind":"Targets"},"rider":null,"source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967295},"kind":"Effect"}"#;

/// The recipients of [`DAMAGE`]; a word of objects names them as a set.
const BARE: &str = r#"{"args":0,"kind":"Targets"}"#;

fn lowered(a: &Value) -> Body {
    match ability::ability(a) {
        Ok(Ability::Spell(b)) => b,
        other => panic!("not a spell ability: {other:?}"),
    }
}

/// CR 601.2d, 601.2c: "up to three targets" spreads to three optional
/// targets, the body divides 3, and each damage reads its target's share.
#[test]
fn up_to_three_targets_divide_three() {
    let b = lowered(&spell(UP_TO_3, CONSTANT_3, DAMAGE));
    assert_eq!(b.targets.len(), 3);
    assert!(
        b.targets
            .iter()
            .all(|t| matches!(t.kind, TargetKind::UpTo(_, _)))
    );
    let Some(TargetForm::Divided {
        up_to: Num::Fixed(3),
        total: Num::Fixed(3),
        ..
    }) = b.divided
    else {
        panic!("not divided: {:?}", b.divided);
    };
    assert_eq!(b.effects.len(), 3);
    for (i, e) in b.effects.iter().enumerate() {
        let Effect::Damage { to, amount } = e else {
            panic!("not damage: {e:?}");
        };
        assert_eq!(*to, Recipient::Target(i as u8));
        assert_eq!(*amount, Num::Share(i as u8));
    }
}

/// CR 601.2d: a minimum of one makes the first target required.
#[test]
fn a_minimum_of_one_target_is_required() {
    let b = lowered(&spell(BETWEEN_1_3, CONSTANT_3, DAMAGE));
    assert!(matches!(b.targets[0].kind, TargetKind::Any));
    assert!(matches!(b.targets[1].kind, TargetKind::UpTo(_, 1)));
    assert!(matches!(b.targets[2].kind, TargetKind::UpTo(_, 2)));
}

/// A constant total smaller than the targets keeps the refusal: each target takes at least one
/// (CR 601.2d); a variable X total with a fixed target cap lowers to a capped divided run word.
#[test]
fn other_divisions_refuse() {
    let two = r#"{"args":2,"kind":"Constant"}"#;
    let x = r#"{"kind":"AnnouncedX"}"#;
    assert!(ability::ability(&spell(UP_TO_3, two, DAMAGE)).is_err());
    let b = lowered(&spell(UP_TO_3, x, DAMAGE));
    assert!(matches!(
        b.divided,
        Some(TargetForm::Divided {
            up_to: Num::Fixed(3),
            total: Num::X,
            ..
        })
    ));
}

/// The greatest power among creatures its caster controls, read as the spell
/// is cast (CR 208.1, 601.2d).
const GREATEST_POWER: &str = r#"{"args":{"aggregation":"Maximum","objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"property":"Power"},"kind":"Aggregate"}"#;

/// CR 601.2c, 601.2d, 115.1d: "among any number of targets" with a total read
/// as the spell is cast is one optional place and a run word (CR 115.4), and the divided form carries that total as a
/// number, not a constant.
#[test]
fn any_number_of_targets_divide_a_total_read_at_cast() {
    let up_to = format!(r#"{{"UpTo":{GREATEST_POWER}}}"#);
    for count in [up_to.as_str(), r#""AnyNumber""#] {
        let b = lowered(&spell(count, GREATEST_POWER, DAMAGE));
        assert!(
            matches!(b.targets.as_slice(), [t] if matches!(t.kind, TargetKind::UpTo(_, 0))),
            "{count}"
        );
        let Some(TargetForm::Divided {
            up_to: Num::Expr(_),
            total: Num::Expr(_),
            ..
        }) = b.divided
        else {
            panic!("not divided by a number: {:?}", b.divided);
        };
        let to = Recipient::Objects(ObjSet::RunWord);
        let amount = Num::Share(0);
        assert_eq!(b.effects, vec![Effect::Damage { to, amount }]);
    }
}

/// CR 601.2c, 601.2d, 115.1d: the same word naming objects ("among any number of target
/// creatures") is one optional place and a run word bounded by that total (#4344): the damage is
/// dealt to the run word's picks, each with the share at the place, and the divided form
/// keeps the total read at cast. An activated and a triggered ability's such word are the same (CR
/// 602.2b, 603.3d), and a trigger's X is that of its source's cast (CR 107.3m): it is read, not announced.
#[test]
fn an_object_word_divides_a_total_read_at_cast_over_a_run_word() {
    let object = r#"{"Object":{"kind":"Permanent","zones":["Battlefield"]}}"#;
    let damage = DAMAGE.replace(BARE, &format!(r#"{{"args":{BARE},"kind":"Objects"}}"#));
    assert_ne!(damage, DAMAGE);
    let of = |kind: &str, extra: &str, total: &str| {
        format!(
            r#"{{"kind":"{kind}","args":{{{extra}"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":"AnyNumber","distribute":{total},"filter":{{"kind":"Any"}},"kind":{object},"players":null,"slot":0}}]}},"body":{{"instructions":[{damage}]}}}}}}"#
        )
    };
    let src = |kind: &str, extra: &str| of(kind, extra, GREATEST_POWER);
    let b = lowered(&parse(src("Spell", "").as_bytes()).expect("parses"));
    assert_eq!(b.targets.len(), 1);
    assert!(matches!(b.targets[0].kind, TargetKind::UpTo(_, 0)));
    assert_eq!(
        (b.counts.len(), b.counts[0].places, b.counts[0].min_x, b.counts[0].max_x),
        (1, 1, false, false)
    );
    let Some(TargetForm::Divided { total, .. }) = &b.divided else {
        panic!("not divided: {:?}", b.divided);
    };
    assert_eq!(
        b.read.as_ref().map(|r| (r.start, r.places, &r.max)),
        Some((0, 1, total))
    );
    assert_eq!(
        b.effects,
        [Effect::Damage {
            to: Recipient::Objects(ObjSet::RunWord),
            amount: Num::Share(0),
        }]
    );
    assert!(matches!(
        b.divided,
        Some(TargetForm::Divided {
            total: Num::Expr(_),
            ..
        })
    ));
    let act = r#""origin":"Ordinary","cost":{"parts":["TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"#;
    let a = parse(src("Activated", act).as_bytes()).expect("parses");
    let Ok(Ability::Activated { body: b, .. }) = ability::ability(&a) else {
        panic!("not an activated ability");
    };
    assert_eq!((b.targets.len(), b.counts.len(), b.read.is_some()), (1, 1, true));
    let trig = r#""event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":null,"#;
    let cast_x = r#"{"args":{"kind":"Source"},"kind":"CastX"}"#;
    for total in [GREATEST_POWER, cast_x] {
        let a = parse(of("Triggered", trig, total).as_bytes()).expect("parses");
        let Ok(Ability::Triggered { body: b, .. }) = ability::ability(&a) else {
            panic!("not a triggered ability");
        };
        assert_eq!((b.targets.len(), b.counts.len()), (1, 1));
        let Some(TargetForm::Divided { total, .. }) = &b.divided else {
            panic!("not divided: {:?}", b.divided);
        };
        assert_eq!(b.read.as_ref().map(|r| &r.max), Some(total));
        assert!(!b.counts[0].max_x, "a trigger announces no X");
    }
}

/// CR 601.2c, 601.2d: "divided among any number of targets. Target opponent gains life": the opponent is a
/// place of another word after the divided one's, with no share; a word before it that may repeat refuses.
#[test]
fn a_word_after_the_divided_one_takes_no_share() {
    let gain = GAIN_LIFE.replace(r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#, r#"{"args":1,"kind":"Targets"}"#);
    assert_ne!(gain, GAIN_LIFE);
    let src = |count: &str| {
        format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{count},"distribute":{CONSTANT_3},"filter":{{"kind":"Any"}},"kind":"DamageRecipient","players":null,"slot":0}},{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"kind":"Any"}},"kind":"Player","players":null,"slot":1}}]}},"body":{{"instructions":[{DAMAGE},{gain}]}}}}}}"#
        )
    };
    let b = lowered(&parse(src(UP_TO_3).as_bytes()).expect("parses"));
    assert_eq!((b.targets.len(), b.effects.len()), (4, 4));
    let optional = |t: &gx_front::ir::effect::Target| matches!(t.kind, TargetKind::UpTo(..));
    assert_eq!(b.targets.iter().map(optional).collect::<Vec<_>>(), [true, true, true, false]);
    assert!(ability::ability(&parse(src(BETWEEN_1_3).as_bytes()).expect("parses")).is_err());
}

/// A fixed `UpTo(k)` target cap with a non-constant total read at cast lowers to a capped
/// divided run word (CR 601.2d).
#[test]
fn a_capped_count_divides_a_total_read_at_cast() {
    let b = lowered(&spell(UP_TO_3, GREATEST_POWER, DAMAGE));
    assert!(matches!(
        b.divided,
        Some(TargetForm::Divided {
            up_to: Num::Fixed(3),
            ..
        })
    ));
    assert!(b.read.is_some());
}

const COUNTERS: &str = r#"{"args":{"operation":{"args":{"placements":[{"amount":{"args":0,"kind":"DistributedShare"},"kind":{"PowerToughness":[1,1]},"recipients":{"args":{"args":0,"kind":"Targets"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}"#;
const GAIN_LIFE: &str = r#"{"args":{"operation":{"args":{"amount":{"args":2,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967294},"kind":"Effect"}"#;

fn counter_ab(kind: &str, extra: &str, count: &str, instrs: &str) -> Value {
    let tgt = format!(r#"{{"chooser":null,"constraints":[],"count":{count},"distribute":{CONSTANT_3},"filter":{{"args":"Creature","kind":"CardType"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}"#);
    parse(format!(r#"{{"kind":"{kind}","args":{{{extra}"announcement":{{"modes":null,"targets":[{tgt}]}},"body":{{"instructions":[{instrs}]}}}}}}"#).as_bytes()).expect("parses")
}

/// CR 601.2d, 602.2b, 603.3d, 122.1: divided counters lower on spells, activated
/// and triggered abilities, and with a trailing non-target effect.
#[test]
fn divided_counters_lower_for_spell_activated_and_triggered() {
    let act = r#""origin":"Ordinary","cost":{"parts":["TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"#;
    let trig = r#""event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":null,"#;
    let trail = format!("{COUNTERS},{GAIN_LIFE}");
    for (k, ex, c, ins, n) in [
        ("Spell", "", UP_TO_3, COUNTERS, 3usize),
        ("Activated", act, BETWEEN_1_3, COUNTERS, 3),
        ("Triggered", trig, BETWEEN_1_3, trail.as_str(), 4),
    ] {
        let ab = ability::ability(&counter_ab(k, ex, c, ins)).unwrap_or_else(|e| panic!("{k}: {e}"));
        let (Ability::Spell(b) | Ability::Activated { body: b, .. } | Ability::Triggered { body: b, .. }) = ab else {
            panic!("unexpected: {ab:?}");
        };
        assert_eq!((b.targets.len(), b.effects.len()), (3, n), "{k}");
        assert!(matches!(b.divided, Some(TargetForm::Divided { total: Num::Fixed(3), .. })));
        for i in 0..3u8 {
            assert_eq!(b.effects[usize::from(i)], Effect::AddCounters { on: ObjSet::One(ObjRef::Target(i)), counter: Counter::PlusOne, count: Num::Share(i) });
        }
    }
}

/// CR 601.2c, 107.3a, 115.4: "deals N damage to each of X targets" (`DamageRecipient`) is one place and a run word.
#[test]
fn x_target_damage_recipients_lower() {
    let dmg = r#"{"args":{"operation":{"args":{"additional":[],"amount":{"args":4,"kind":"Constant"},"preventable":true,"recipients":{"args":0,"kind":"Targets"},"rider":null,"source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967295},"kind":"Effect"}"#;
    for (count, min_x) in [(r#"{"Exactly":{"kind":"AnnouncedX"}}"#, true), (r#"{"UpTo":{"kind":"AnnouncedX"}}"#, false)] {
        let b = lowered(&spell(count, "null", dmg));
        assert_eq!((b.targets.len(), b.counts.len()), (1, 1), "{count}");
        assert_eq!((b.counts[0].min_x, b.counts[0].max_x), (min_x, true), "{count}");
    }
}
