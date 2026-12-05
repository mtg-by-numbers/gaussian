//! The object a trigger's event is about, named as a reference in an effect
//! (CR 603.2, 608.2h, 120.3): "it deals X damage" by the entering creature, "it
//! gains haste", and "that player loses 2 life" for the controller of a
//! creature that died. Four real faces, by Oracle id, through `lower::judge`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const ENTER_GRANT_AND_BOLT: &str = "b9bacb46-fd1d-459b-81c2-d7d08fe73848";
const ENTER_BOLT_X: &str = "0a147009-a57c-4ac1-ab81-d8bd8b737631";
const ENTER_POWER_BOLT: &str = "42fb1a1c-ab3d-4cdc-a6ff-a591f7481583";
const DIES_LOSE_LIFE: &str = "93cf50cf-0ecc-4d3e-abea-778c1ebacec4";

/// Lowers face 0 of `id` through the pinned release, or `None` with no release.
fn lowered(id: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("event_subject_refs: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut out = None;
    rel.faces(|f: &FaceRec, _| {
        if f.oracle_id == id && f.face_index == 0 && out.is_none() {
            out = Some(lower::judge(&schema, f));
        }
    })
    .expect("faces decode");
    Some(out.unwrap_or_else(|| panic!("{id} is in the release")))
}

#[test]
fn the_real_faces_lower() {
    let mut bad = Vec::new();
    for id in [
        ENTER_GRANT_AND_BOLT,
        ENTER_BOLT_X,
        ENTER_POWER_BOLT,
        DIES_LOSE_LIFE,
    ] {
        let Some(r) = lowered(id) else { return };
        if let Err(e) = r {
            bad.push(format!("{id} refuses: {e:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Every effect of every triggered body of `l`, depth one.
fn trigger_effects(l: &lower::Lowered) -> Vec<&Effect> {
    l.card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { body, .. } => Some(body.effects.iter()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// CR 603.2, 120.3: the event's object is the damage source, and the
/// object's power is read from it.
#[test]
fn the_damage_source_is_the_event_subject() {
    let Some(r) = lowered(ENTER_POWER_BOLT) else {
        return;
    };
    let l = r.expect("lowers");
    let es = trigger_effects(&l);
    assert!(
        matches!(
            es.as_slice(),
            [Effect::DamageFrom {
                source: ObjRef::EventSubject,
                ..
            }]
        ),
        "{es:?}"
    );
}

/// CR 603.10a, 608.2h: "that player" is the controller the dying creature had.
#[test]
fn the_player_is_the_event_subject_seat() {
    let Some(r) = lowered(DIES_LOSE_LIFE) else {
        return;
    };
    let l = r.expect("lowers");
    let es = trigger_effects(&l);
    assert!(
        es.iter().any(|e| matches!(
            e,
            Effect::LoseLife(PlayerSet::One(PlayerRef::EventSubject), _)
        )),
        "{es:?}"
    );
}
