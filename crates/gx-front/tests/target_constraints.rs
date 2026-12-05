//! A target object that deals damage to a union of recipients (CR 120.2,
//! 120.3, 608.2f), through `lower::judge` on one real face by Oracle id prefix.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::filter::ObjRef;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const TARGET_DEALS_TO_ALL_OTHERS: &str = "f61680da";

/// Lowers face 0 of the id with this prefix, or `None` with no release.
fn lowered(prefix: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("target_constraints: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut out = None;
    rel.faces(|f: &FaceRec, _| {
        if f.oracle_id.starts_with(prefix) && f.face_index == 0 && out.is_none() {
            out = Some(lower::judge(&schema, f));
        }
    })
    .expect("faces decode");
    Some(out.unwrap_or_else(|| panic!("{prefix} is in the release")))
}

#[test]
fn the_real_face_lowers() {
    let Some(r) = lowered(TARGET_DEALS_TO_ALL_OTHERS) else {
        return;
    };
    assert!(r.is_ok(), "{:?}", r.err());
}

#[test]
fn the_target_deals_the_damage_to_each_arm_in_one_batch() {
    let Some(Ok(l)) = lowered(TARGET_DEALS_TO_ALL_OTHERS) else {
        return;
    };
    let Some(Ability::Spell(body)) = l.card.abilities.first() else {
        panic!("a spell");
    };
    let text = format!("{:?}", body.effects);
    assert_eq!(text.matches("DamageFrom").count(), 2, "{text}");
    assert!(text.contains(&format!("{:?}", ObjRef::Target(0))), "{text}");
    assert!(!text.contains("Effect::Damage {"), "{text}");
}
