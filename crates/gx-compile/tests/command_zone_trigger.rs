//! A triggered ability that works in the command zone or on the battlefield
//! (CR 113.6b, 903.6) compiles to a plain trigger row marked
//! `COMMAND_OR_BATTLEFIELD`; the real cards that print one compile whole, and
//! a plain trigger keeps zone 0. Oracle ids only: no card text.

gx_alloc::install!();

use gx_compile::cycling::COMMAND_OR_BATTLEFIELD;
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::scoped::ScopeZone;

/// Three commanders whose trigger works in both zones: an attack, a spell
/// cast, a target at the beginning of combat.
const CARDS: [&str; 3] = [
    "b229f314-a5e5-41a3-a8c6-217a3c5a61c3",
    "41e2790d-49f5-4e98-b8d9-04179f47f13a",
    "66944a11-40a1-4f3a-9f83-52324e0edfef",
];

/// Each scoped trigger of each card compiles, and exactly those rows carry
/// the zone code: the card's other triggers keep 0.
#[test]
fn real_command_zone_triggers_compile_with_their_zone() {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    for id in CARDS {
        let l = cards
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| {
                let why = lower::verdicts_shared(&rel).ok().and_then(|v| v.get(id).cloned());
                panic!("{id} lowers: {why:?}")
            });
        let scoped = l
            .card
            .abilities
            .iter()
            .filter(|a| {
                matches!(a, Ability::Scoped(s)
                    if s.zone == ScopeZone::CommandOrBattlefield
                        && matches!(s.ability, Ability::Triggered { .. }))
            })
            .count();
        assert_eq!(scoped, 1, "{id}: one scoped trigger");
        let rows = compile_card(&[&l.card], l.layout, &st)
            .unwrap_or_else(|e| panic!("{id} compiles: {e}"));
        let marked = rows
            .iter()
            .flat_map(|r| &r.triggers)
            .filter(|t| t.zone == COMMAND_OR_BATTLEFIELD)
            .count();
        assert_eq!(marked, 1, "{id}: one row works in both zones");
        let others = rows
            .iter()
            .flat_map(|r| &r.triggers)
            .filter(|t| t.zone != COMMAND_OR_BATTLEFIELD)
            .all(|t| t.zone == 0);
        assert!(others, "{id}: the other triggers work from the battlefield");
    }
}
