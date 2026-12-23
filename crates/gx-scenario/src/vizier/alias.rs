//! `gx-scenario::vizier::alias`: the observed aliases of tokens, stack
//! abilities and cards of a melded permanent that no fixture named ([docs/compliance.md](../../../../docs/compliance.md#observations)).

use crate::dsl::Zone;
use crate::run::engine::ObjectRead;
use std::collections::BTreeMap;

/// Deterministic `created_token_N`, `stack_ability_N` and
/// `materialized_component_N` (the slots `loose`) aliases in ascending
/// object-arena (`slot`) order, skipping fixture aliases already in use.
pub(super) fn token_aliases(
    zones: &[(Zone, Option<u8>, Vec<ObjectRead>)],
    alias_of: &BTreeMap<String, String>,
    used: &BTreeMap<String, String>,
    loose: &[usize],
) -> BTreeMap<usize, String> {
    let number = |out: &mut BTreeMap<usize, String>, prefix: &str, mut slots: Vec<usize>| {
        slots.sort_unstable();
        let mut next = 1u32;
        for slot in slots {
            let alias = loop {
                let cand = format!("{prefix}_{next}");
                next += 1;
                if !used.contains_key(&cand) {
                    break cand;
                }
            };
            out.insert(slot, alias);
        }
    };
    let mut out = BTreeMap::new();
    number(&mut out, "materialized_component", loose.to_vec());
    for (prefix, want_tok) in [("created_token", true), ("stack_ability", false)] {
        let slots: Vec<usize> = zones
            .iter()
            .flat_map(|(z, _, objs)| objs.iter().map(move |o| (*z, o)))
            .filter(|(z, o)| {
                let hit = if want_tok {
                    o.token()
                } else {
                    *z == Zone::Stack && o.stack_ability
                };
                hit && !o.handles.iter().any(|h| alias_of.contains_key(h))
            })
            .map(|(_, o)| o.slot)
            .collect();
        number(&mut out, prefix, slots);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::zone::status;

    #[test]
    fn token_aliases_orders_by_slot_and_skips_fixture_aliases() {
        let mk = |slot: usize| ObjectRead {
            slot,
            status: status::TOKEN,
            ..ObjectRead::default()
        };
        // Zone lists top-first (slot 7 before slot 4); aliases follow slot order.
        let zones = vec![(Zone::Battlefield, None, vec![mk(7), mk(4)])];
        let mut used = BTreeMap::new();
        used.insert("created_token_1".into(), "v0".into());
        let map = token_aliases(&zones, &BTreeMap::new(), &used, &[]);
        assert_eq!(map.get(&4).map(String::as_str), Some("created_token_2"));
        assert_eq!(map.get(&7).map(String::as_str), Some("created_token_3"));
    }
}
