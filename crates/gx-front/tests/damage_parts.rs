//! The parts of one damage instruction are dealt together (CR 608.2f, 120.3;
//! #4426): each part is its own act, and all the acts are one batch. Cited by
//! Oracle id from the release.

gx_alloc::install!();

use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;

/// Instructions that deal damage to a target and damage to the caster.
const PARTS: [&str; 3] = [
    "7f221ad6-7ec4-483d-a6b5-1456c95c1cad",
    "e57d90ad-2f54-46ca-8237-aa383353a0de",
    "0391691f-6708-481a-93a5-6677e6fa2ff3",
];

fn is_batch(e: &Effect) -> Option<&[Effect]> {
    match e {
        Effect::If { cond: Cond::OnEvent(c), then, .. } if matches!(&**c, Cond::All(v) if v.is_empty()) => {
            Some(then)
        }
        _ => None,
    }
}

/// One batch of acts: each act is a batch of its one damage effect.
#[test]
fn the_parts_of_one_damage_instruction_are_one_batch_of_acts() {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let (cards, verdicts) = lower::cached_with_verdicts_shared(&rel).expect("the faces decode");
    for id in PARTS {
        let l = cards
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers: {:?}", verdicts.get(id)));
        let mut found = 0;
        for a in &l.card.abilities {
            let body = match a {
                Ability::Triggered { body, .. } | Ability::Activated { body, .. } | Ability::Spell(body) => &body.effects,
                _ => continue,
            };
            let damages = |es: &[Effect]| es.iter().filter(|e| matches!(e, Effect::Damage { .. })).count();
            if damages(body) < 2 && !body.iter().any(|e| is_batch(e).is_some()) {
                continue;
            }
            found += 1;
            let [one] = body.as_slice() else {
                panic!("{id}: the parts are {} separate effects, not one batch", body.len())
            };
            let acts = is_batch(one).unwrap_or_else(|| panic!("{id}: not a batch: {one:?}"));
            assert_eq!(acts.len(), 2, "{id}: two acts");
            for act in acts {
                let arms = is_batch(act).unwrap_or_else(|| panic!("{id}: an act is no batch: {act:?}"));
                assert!(matches!(arms, [Effect::Damage { .. }]), "{id}: one damage per act");
            }
        }
        assert_eq!(found, 1, "{id}: one damage instruction");
    }
}
