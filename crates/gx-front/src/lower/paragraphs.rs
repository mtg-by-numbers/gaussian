//! `gx-front::lower::paragraphs`: the printed paragraph of each ability
//! (CR 603.11, 607.2h).
//!
//! A static ability and the triggered abilities after it, with no other kind
//! between, are one printed paragraph: the static comes first and each
//! triggered ability is linked to it. Each such run gets the next number from 1
//! in `Card::paragraphs`; every other ability is `0`. The numbers are read by
//! `gx-compile::routine::linked`, which gives each paragraph its own link id
//! once two paragraphs of a face read one.

use gx_ir::ability::Ability;

/// `Card::paragraphs` for `abilities`: empty when no ability is in a run.
pub(crate) fn of(abilities: &[Ability]) -> Vec<u8> {
    let mut out = vec![0u8; abilities.len()];
    let mut next = 0u8;
    let mut i = 0;
    while i < abilities.len() {
        let after = abilities[i + 1..]
            .iter()
            .take_while(|a| matches!(a, Ability::Triggered { .. }))
            .count();
        if matches!(abilities[i], Ability::Static(_)) && after > 0 && next < u8::MAX {
            next += 1;
            out[i..=i + after].fill(next);
        }
        i += after + 1;
    }
    if next == 0 { Vec::new() } else { out }
}

#[cfg(test)]
mod tests {
    use super::of;
    use gx_ir::ability::{Ability, TriggerEvent};
    use gx_ir::effect::Body;
    use gx_ir::keyword::Keyword;
    use gx_ir::statics::{Scope, StaticAbility};

    fn stat() -> Ability {
        Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: Vec::new(),
            cond: None,
        })
    }

    fn trig() -> Ability {
        Ability::Triggered {
            event: TriggerEvent::DayNightChanges,
            body: Body::default(),
        }
    }

    #[test]
    fn a_static_and_the_triggers_after_it_are_one_paragraph() {
        let abs = [
            Ability::Keyword(Keyword::Flying),
            stat(),
            trig(),
            trig(),
            stat(),
            trig(),
            trig(),
        ];
        assert_eq!(of(&abs), [0, 1, 1, 1, 2, 2, 2]);
    }

    #[test]
    fn a_trigger_before_a_static_and_a_lone_static_are_none() {
        assert!(of(&[trig(), stat()]).is_empty());
        assert!(of(&[stat(), Ability::Keyword(Keyword::Flying), trig()]).is_empty());
    }
}
