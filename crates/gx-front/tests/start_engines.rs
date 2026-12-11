//! Start your engines! and Max speed (`gx_front::lower::mech`, `statics`,
//! `flow`, `cycling`; CR 702.178a-b, 702.179a-f). Real cards cited by Oracle id.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond};
use gx_front::ir::{effect::Effect, filter::PlayerRef, flow::Cond, keyword::Keyword};
use gx_front::ir::{scoped::ScopeZone, statics::StaticCond};
use gx_front::{census::Schema, json::parse, lower, ogram};

#[test]
fn start_your_engines_mechanic_and_max_speed_cond_lower() {
    let j = |s: &str| parse(s.as_bytes()).expect("json");
    let sye = j(r#"{"kind":"Mechanic","args":{"amount":null,"cost":null,"filter":null,"mechanic":"StartYourEngines"}}"#);
    assert_eq!(lower::mech::ability(&sye), Some(Ok(Ability::Keyword(Keyword::StartYourEngines))));
    let bad = j(r#"{"kind":"Mechanic","args":{"amount":{"kind":"Constant","args":1},"cost":null,"filter":null,"mechanic":"StartYourEngines"}}"#);
    assert_eq!(lower::mech::ability(&bad), Some(Err("engine:mechanic StartYourEngines".into())));
    let ms = j(r#"{"kind":"PlayerState","args":{"player":{"kind":"AbilityController"},"state":"MaxSpeed"}}"#);
    assert_eq!(lower::flow::condition(&ms), Ok(Cond::MaxSpeed(PlayerRef::You)));
}

#[test]
fn real_issue_3947_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("start_engines: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("pinned release");
    let schema = Schema::new(&rel.schema).expect("schema");
    let oids = [
        "b5fa5651-d714-44d6-867b-be0e3224b7ed", // activated max speed
        "237758f3-84b2-4e5b-a2c7-b28c893e2790", // graveyard activated max speed
        "b4d970ed-f332-440c-8c2f-8a8a0191410b", // activated mana max speed
        "791b8ac8-8db8-44b4-8c85-fcc9017c17ef", // static max speed
        "2af236b0-6b30-4ddc-8735-864d2ffad68e", // triggered max speed
    ];
    let mut seen = [false; 5];
    rel.faces(|f, _| {
        let Some(pos) = oids.iter().position(|&id| id == f.oracle_id) else {
            return;
        };
        if f.layout != "normal" || seen[pos] {
            return;
        }
        seen[pos] = true;
        let l = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        let abs = &l.card.abilities;
        assert!(abs.contains(&Ability::Keyword(Keyword::StartYourEngines)));
        let ok = match pos {
            0 | 2 => abs.iter().any(|a| matches!(a, Ability::Activated { limits, .. } if limits.cond == Some(ActCond::MaxSpeed))),
            1 => abs.iter().any(|a| matches!(a, Ability::Scoped(s) if s.zone == ScopeZone::Graveyard && matches!(&s.ability, Ability::Activated { limits, .. } if limits.cond == Some(ActCond::MaxSpeed)))),
            3 => abs.iter().any(|a| matches!(a, Ability::Static(s) if s.cond == Some(StaticCond::MaxSpeed))),
            4 => abs.iter().any(|a| matches!(a, Ability::Triggered { body, .. } if matches!(body.effects.first(), Some(Effect::Intervening(Cond::OnEvent(c))) if **c == Cond::MaxSpeed(PlayerRef::You)))),
            _ => unreachable!(),
        };
        assert!(ok, "missing expected MaxSpeed lowering on {}", f.oracle_id);
    })
    .expect("faces decode");
    assert!(seen.iter().all(|&s| s), "seen: {seen:?}");
}
