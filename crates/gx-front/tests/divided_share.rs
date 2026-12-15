//! The M1T-5 lane (`gx_front::lower::lanes::m1_t5`): "N damage divided as you
//! choose among up to K targets" lowers to K targets, the body's divided form
//! and one damage per target reading its own share (CR 601.2d, 120.2). Any
//! other shape keeps its refusal. Samples are written by hand in the
//! parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Effect, Recipient, TargetForm, TargetKind};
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

/// A total smaller than the targets, or one that is not constant, keeps the
/// refusal: each target takes at least one (CR 601.2d).
#[test]
fn other_divisions_refuse() {
    let two = r#"{"args":2,"kind":"Constant"}"#;
    let x = r#"{"kind":"AnnouncedX"}"#;
    for d in [two, x] {
        assert!(ability::ability(&spell(UP_TO_3, d, DAMAGE)).is_err(), "{d}");
    }
}

/// The greatest power among creatures its caster controls, read as the spell
/// is cast (CR 208.1, 601.2d).
const GREATEST_POWER: &str = r#"{"args":{"aggregation":"Maximum","objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"property":"Power"},"kind":"Aggregate"}"#;

/// CR 601.2c, 601.2d, 115.1d: "among any number of targets" with a total read
/// as the spell is cast spreads to seven optional targets (one register each for the targets, one shared by the shares), and
/// the divided form carries that total as a number, not a constant.
#[test]
fn any_number_of_targets_divide_a_total_read_at_cast() {
    let up_to = format!(r#"{{"UpTo":{GREATEST_POWER}}}"#);
    for count in [up_to.as_str(), r#""AnyNumber""#] {
        let b = lowered(&spell(count, GREATEST_POWER, DAMAGE));
        assert_eq!(b.targets.len(), 7, "{count}");
        assert!(
            b.targets
                .iter()
                .all(|t| matches!(t.kind, TargetKind::UpTo(_, _)))
        );
        let Some(TargetForm::Divided {
            up_to: Num::Expr(_),
            total: Num::Expr(_),
            ..
        }) = b.divided
        else {
            panic!("not divided by a number: {:?}", b.divided);
        };
        assert_eq!(b.effects.len(), 7);
    }
}

/// A count that is not the divided number keeps the refusal.
#[test]
fn a_count_that_is_not_the_total_refuses() {
    assert!(ability::ability(&spell(UP_TO_3, GREATEST_POWER, DAMAGE)).is_err());
}
