//! A resolving effect that grants a triggered ability lowers to
//! `Change::GrantAbility(Ability::Triggered)` inside an `Effect::Continuous`
//! (CR 113.10, 611.2a, 603.1): an instant whose target creature gains "when
//! this creature dies, return it to its owner's hand" until end of turn. A
//! perpetual grant stays refused. Cards are cited by Oracle id; the compile of
//! the same card is proved in `gx-bench`'s `granted_trigger_effect` (this
//! crate cannot see `gx-compile`). Skips, saying so, when the release is
//! absent.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::change::Change;
use gx_front::ir::effect::Effect;
use gx_front::lower;
use gx_front::ogram;

/// An instant: "until end of turn, target creature gains 'when this creature
/// dies, ...'".
const SPELL: &str = "c35540ad-9ab1-4be9-b97d-603813394a26";
/// A creature whose perpetual effect grants a triggered ability.
const PERPETUAL: &str = "9c728e66-c065-42af-845f-191f33a31167";
/// A Saga whose chapter II grants itself a triggered ability under a Landfall
/// ability-word presentation wrapper (CR 207.2c, 603.1, 613.1f).
const SAGA: &str = "e3491542-569e-48a8-b625-fa7c4aa2792a";

/// Lowers face 0 of `id` (the first match with `layout`) through the pinned release.
fn lowered_layout(id: &str, layout: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("granted_trigger_effect: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut out = None;
    rel.faces(|f, _| {
        if f.oracle_id == id && f.layout == layout && out.is_none() {
            out = Some(lower::judge(&schema, f));
        }
    })
    .expect("faces decode");
    Some(out.unwrap_or_else(|| panic!("{id} ({layout}) is in the release")))
}

/// Lowers face 0 of `id` (the first normal match) through the pinned release.
fn lowered(id: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    lowered_layout(id, "normal")
}

#[test]
fn a_real_effect_grant_of_a_trigger_lowers() {
    let Some(r) = lowered(SPELL) else { return };
    let card = r.expect("the card lowers").card;
    let granted: Vec<&Ability> = card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Spell(b) => Some(b),
            _ => None,
        })
        .flat_map(|b| &b.effects)
        .filter_map(|e| match e {
            Effect::Continuous(x) => Some(x),
            _ => None,
        })
        .flat_map(|x| &x.changes)
        .filter_map(|c| match c {
            Change::GrantAbility(a) => Some(&**a),
            _ => None,
        })
        .collect();
    assert!(
        matches!(
            granted[..],
            [Ability::Triggered {
                event: TriggerEvent::ZoneChange { .. },
                ..
            }]
        ),
        "{granted:?}"
    );
}

#[test]
fn a_perpetual_grant_still_refuses() {
    let Some(r) = lowered(PERPETUAL) else { return };
    assert!(r.is_err(), "a perpetual effect is not lowered");
}

#[test]
fn a_real_saga_chapter_grant_of_a_labelled_trigger_lowers() {
    let Some(r) = lowered_layout(SAGA, "saga") else {
        return;
    };
    let card = r.expect("the Saga lowers").card;
    let granted: Vec<&Ability> = card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered {
                event: TriggerEvent::Chapter(2),
                body,
            } => Some(body),
            _ => None,
        })
        .flat_map(|b| &b.effects)
        .filter_map(|e| match e {
            Effect::Continuous(x) => Some(x),
            _ => None,
        })
        .flat_map(|x| &x.changes)
        .filter_map(|c| match c {
            Change::GrantAbility(a) => Some(&**a),
            _ => None,
        })
        .collect();
    assert!(
        matches!(
            granted[..],
            [Ability::Triggered {
                event: TriggerEvent::ZoneChange { .. },
                ..
            }]
        ),
        "{granted:?}"
    );
}
