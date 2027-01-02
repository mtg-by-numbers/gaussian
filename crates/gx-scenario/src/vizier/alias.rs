//! `gx-scenario::vizier::alias`: the observed aliases of tokens, stack
//! abilities and cards of a melded permanent that no fixture named ([docs/compliance.md](../../../../docs/compliance.md#observations)).

use super::Driver;
use crate::dsl::Zone;
use crate::run::engine::ObjectRead;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, COLOURS, PickList, Target};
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
    // An emblem is the one object of the command zone that no card stands for
    // (CR 114.1, 114.5).
    let emblems = zones
        .iter()
        .filter(|(z, _, _)| *z == Zone::Command)
        .flat_map(|(_, _, objs)| objs)
        .filter(|o| !o.token() && o.handles.is_empty());
    // A dungeon card comes from outside the game (CR 309.2a).
    let (dungeons, emblems): (Vec<&ObjectRead>, _) =
        emblems.partition(|o| o.types & super::types::DUNGEON != 0);
    let slots = |of: Vec<&ObjectRead>| of.iter().map(|o| o.slot).collect();
    number(&mut out, "entered_dungeon", slots(dungeons));
    number(&mut out, "created_emblem", slots(emblems));
    // A copy of a spell, on the stack or, with its prepared permanent, in exile (CR 707.10).
    let copies = zones.iter().flat_map(|(_, _, objs)| objs).filter(|o| {
        o.copy() && !o.stack_ability && !o.handles.iter().any(|h| alias_of.contains_key(h))
    });
    number(&mut out, "created_copy", slots(copies.collect()));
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

/// The number of a generated alias `PREFIX_N`.
fn number_of(alias: &str, prefix: &str) -> Option<usize> {
    alias.strip_prefix(prefix)?.strip_prefix('_')?.parse().ok()
}

impl Driver<'_> {
    /// Binds what an action names that no line made: the N-th
    /// `$created_copy_N` of the spells on the stack and the copies of cards in exile
    /// (CR 707.10, 707.12),
    /// `$created_ability_N` of its abilities (CR 113.3b, 113.7) and
    /// `$created_emblem_N` of the command zone (CR 114.1), each in slot order.
    pub(super) fn name_made(&mut self, a: &Act) -> Result<(), Refusal> {
        let shared: Vec<Target>;
        let (targets, source) = match a {
            Act::Cast { targets, card, .. } => (&targets[..], Some(card)),
            Act::Activate {
                targets, source, ..
            } => (&targets[..], Some(source)),
            // With "do you?" open the name of the ability, or of the copy, is the yes.
            Act::Choose { value, .. } if !self.yes_no_pending()? => {
                (std::slice::from_ref(value), None)
            }
            Act::ChooseMany { picks, .. } | Act::ChooseOrdered { picks, .. } => match picks {
                PickList::Targets(ts) => (&ts[..], None),
                PickList::Ordinals(_) => return Ok(()),
            },
            Act::ChooseDivision { shares, .. } => {
                shared = shares.iter().map(|(t, _)| t.clone()).collect();
                (&shared[..], None)
            }
            _ => return Ok(()),
        };
        let aimed = targets.iter().filter_map(|t| match t {
            Target::Object(alias) => Some(alias),
            _ => None,
        });
        for alias in source.into_iter().chain(aimed) {
            let bound = self.handles.get(alias).cloned();
            if bound.is_some_and(|h| self.eng.handle_slot(&h).is_some()) {
                continue;
            }
            let found = ["created_copy", "created_ability", "created_emblem"]
                .into_iter()
                .find_map(|p| Some((p, number_of(alias, p)?.checked_sub(1)?)));
            let Some((kind, i)) = found else { continue };
            // A copy that was bound to such a name keeps its place among them.
            let other: Vec<String> = (self.handles.iter())
                .filter(|(a, _)| number_of(a, kind).is_none())
                .map(|(_, h)| h.clone())
                .collect();
            let unnamed = |o: &ObjectRead| !o.handles.iter().any(|h| other.contains(h));
            let mut slots: Vec<usize> = self
                .read()?
                .zones
                .iter()
                .flat_map(|z| z.2.iter().map(move |o| (z.0, o)))
                .filter(|(z, o)| match kind {
                    "created_copy" => {
                        matches!(z, Zone::Stack | Zone::Exile)
                            && o.copy()
                            && !o.stack_ability
                            && unnamed(o)
                    }
                    "created_ability" => *z == Zone::Stack && o.stack_ability,
                    _ => {
                        *z == Zone::Command
                            && !o.token()
                            && o.handles.is_empty()
                            && o.types & super::types::DUNGEON == 0
                    }
                })
                .map(|(_, o)| o.slot)
                .collect();
            slots.sort_unstable();
            if let Some(&slot) = slots.get(i) {
                self.bind_created(alias, slot);
            }
        }
        Ok(())
    }

    /// Whether `value` is `$created_ability_N`, the ability itself, or `$created_copy_N`, the copy
    /// it offers to cast: the answer that takes its "you may" (CR 608.2d, 707.12).
    pub(super) fn names_own_ability(&self, value: &Target) -> bool {
        matches!(value, Target::Object(a)
            if (!self.handles.contains_key(a) && number_of(a, "created_ability").is_some())
                || number_of(a, "created_copy").is_some())
    }

    /// `$created_token_N` in `a` once that token is gone: the suite numbers the
    /// tokens still there again, so the name passes to the N-th of them.
    pub(super) fn reuse_token_names(&mut self, a: &Act) {
        let gone = |d: &mut Self, alias: &String| {
            let handle = d.handles.get(alias).cloned();
            handle.is_some_and(|h| d.eng.handle_slot(&h).is_none())
        };
        let names = self.auto_tokens.clone();
        let mut dead = names.iter().filter(|n| gone(self, n)).peekable();
        if dead.peek().is_none() {
            return;
        }
        // An alias is a quoted string wherever an action holds one.
        let said = format!("{a:?}");
        if dead.any(|n| said.contains(&format!("{n:?}"))) {
            self.order_tokens_by_slot();
        }
    }

    /// `choice N = color C` in an activation names the colour the ability asks
    /// for as it resolves (CR 608.2d); the case's next number gives it.
    pub(super) fn colour_given_later(
        &self,
        at: usize,
        by: usize,
        colour: Option<&str>,
    ) -> Result<(), Refusal> {
        let Some(c) = colour else { return Ok(()) };
        let given = self
            .case
            .actions
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .find_map(|a| match a {
                Act::ChooseNumber { by: b, n, .. } if *b == by => Some(*n),
                _ => None,
            });
        let n = COLOURS.iter().position(|k| *k == c).map(|i| i as i64 + 1);
        if given.is_some() && given == n {
            return Ok(());
        }
        Err(Refusal::unsupported("action:choosing-choice", "choice"))
    }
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
