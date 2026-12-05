//! A real card whose static grants a triggered ability lowers to
//! `Change::GrantAbility(Ability::Triggered)` (CR 113.10, 613.1f, 603.1): an
//! Aura whose enchanted creature "has 'whenever this creature attacks, you
//! draw a card'". The card is cited by Oracle id; the compile of the same
//! card is proved in `gx-bench`'s `granted_trigger` (this crate cannot see
//! `gx-compile`). Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::change::Change;
use gx_front::lower;
use gx_front::ogram;

const AURA: &str = "b4cf61e5-b2b7-4fb9-addf-db84dec49681";

#[test]
fn a_real_static_grant_of_a_trigger_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("granted_trigger: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut seen = 0;
    rel.faces(|f, _| {
        if f.oracle_id != AURA || !f.pool || f.layout != "normal" || f.status != "unique" {
            return;
        }
        seen += 1;
        let card = lower::judge(&schema, f).expect("the card lowers").card;
        let granted: Vec<&Ability> = card
            .abilities
            .iter()
            .filter_map(|a| match a {
                Ability::Static(s) => Some(s),
                _ => None,
            })
            .flat_map(|s| &s.changes)
            .filter_map(|c| match c {
                Change::GrantAbility(a) => Some(&**a),
                _ => None,
            })
            .collect();
        assert!(
            matches!(
                granted[..],
                [Ability::Triggered {
                    event: TriggerEvent::Attacks(_),
                    ..
                }]
            ),
            "{granted:?}"
        );
    })
    .expect("faces decode");
    assert_eq!(seen, 1, "the card is in the release");
}
