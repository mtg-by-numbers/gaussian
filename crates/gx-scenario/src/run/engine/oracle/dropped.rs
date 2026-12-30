//! `gx-scenario::run::engine::oracle::dropped`: a card's program with one printed ability
//! switched off, which the proof lists and the ledger use to tell whether a board shows it
//! (docs/hld/17-testing.md).

use gx_front::ir::ability::Ability;
use gx_front::ir::casting::Casting;
use gx_front::ir::effect::Effect;
use gx_front::lower::{Lowered, index::Index};

/// The card, the ability and the printed kinds [`without`] is switching off.
type Dropped = (String, usize, Vec<Option<usize>>);

thread_local! {
    static DROPPED: std::cell::RefCell<Option<Dropped>> =
        const { std::cell::RefCell::new(None) };
}

/// For tests: runs `f` with ability `k` of the card `oracle` made to do nothing in every program
/// built on this thread, so that a board which still passes does not show that ability. An
/// ability with a body keeps its cost, its event and its targets, so it is still activated and
/// still triggers, and loses its effects; any other ability goes with all it lowers to, as if the
/// card did not print it.
///
/// `k` counts the printed abilities and `printed` their kinds. A card that cannot be built
/// without the ability is changed in its program, and only where the program's count of
/// triggered, activated and spell abilities still agrees with the print's up to `k`.
pub fn without<R>(oracle: &str, k: usize, printed: &[String], f: impl FnOnce() -> R) -> R {
    let printed = printed.iter().map(|p| word(p)).collect();
    DROPPED.set(Some((oracle.into(), k, printed)));
    let r = f();
    DROPPED.set(None);
    r
}

pub(super) fn drop_ability(index: &Index, id: &str, l: &mut Lowered) {
    DROPPED.with_borrow(|d| {
        if let Some((o, k, printed)) = d
            && o == id
        {
            match index.lower_without(id, *k) {
                Ok(Some(without)) => take_out(l, without),
                // The card cannot be built without it (an instant with no spell left).
                _ => take_from_program(l, *k, printed),
            }
        }
    });
}

/// Makes `l` the card `without`, the same card lowered without the printed ability. Where all
/// the ability lowered to has a body, the bodies are emptied instead, so that the ability keeps
/// its cost, event and targets.
fn take_out(l: &mut Lowered, without: Lowered) {
    let mut rest: Vec<&Ability> = without.card.abilities.iter().collect();
    let mut gone = Vec::new();
    for (i, a) in l.card.abilities.iter().enumerate() {
        match rest.iter().position(|b| *b == a) {
            Some(j) => {
                rest.swap_remove(j);
            }
            None => gone.push(i),
        }
    }
    let only_gone = rest.is_empty() && !gone.is_empty();
    if !(only_gone && gone.iter().all(|&i| emptied(&mut l.card.abilities[i]))) {
        *l = without;
    }
}

/// [`take_out`] for a card with no `without`: finds the ability in the program by its number.
fn take_from_program(l: &mut Lowered, k: usize, printed: &[Option<usize>]) {
    let kept: Vec<usize> = (0..l.card.abilities.len())
        .filter(|&i| !alt_keyword(&l.card.abilities[i]))
        .collect();
    let program: Vec<_> = kept.iter().map(|&i| kind(&l.card.abilities[i])).collect();
    if let Some(&at) = kept.get(k)
        && names(&program, printed, k)
        && !emptied(&mut l.card.abilities[at])
    {
        let gone = remove_at(l, at);
        // The keyword of the alternative cost goes with the cost it names.
        if let Ability::Casting(c) = gone
            && matches!(*c, Casting::AlternativeCost(_))
            && let Some(at) = l.card.abilities.iter().position(alt_keyword)
        {
            remove_at(l, at);
        }
    }
}

/// The lowered name of a printed alternative cost (CR 118.9): no ability of its own, so `k` does
/// not count it.
fn alt_keyword(a: &Ability) -> bool {
    matches!(a, Ability::Casting(c) if matches!(**c, Casting::AltKeyword(_)))
}

fn remove_at(l: &mut Lowered, at: usize) -> Ability {
    if at < l.card.paragraphs.len() {
        l.card.paragraphs.remove(at);
    }
    l.card.abilities.remove(at)
}

/// Takes the effects out of an ability that has a body; `false` for one that has none.
/// Keeps a zero-damage no-op on `RunWord` when the ability had a run word so its target-count
/// capacity stays intact (CR 601.2c, 120.8).
fn emptied(a: &mut Ability) -> bool {
    match a {
        Ability::Spell(body)
        | Ability::Activated { body, .. }
        | Ability::Triggered { body, .. } => {
            let run = gx_compile::routine::run_index(body) != 0;
            body.effects.retain_mut(keeps_modes);
            if run && body.effects.is_empty() {
                body.effects.push(Effect::Damage {
                    to: gx_front::ir::effect::Recipient::Objects(
                        gx_front::ir::filter::ObjSet::RunWord,
                    ),
                    amount: gx_front::ir::value::Value::Fixed(0),
                });
            }
            true
        }
        Ability::Scoped(s) => emptied(&mut s.ability),
        Ability::Anchored { ability, .. } => emptied(ability),
        _ => false,
    }
}

/// A modal ability is still asked for its modes; each of them does nothing.
fn keeps_modes(e: &mut Effect) -> bool {
    let modal = match e {
        Effect::Modal(m) => &mut **m,
        Effect::ModalPick(p) => &mut p.modal,
        Effect::ModalWeighted(w) => &mut w.pick.modal,
        _ => return false,
    };
    modal.modes.iter_mut().for_each(|(_, does)| does.clear());
    true
}

/// Whether the program's ability `k` can be the printed one ([`without`]).
fn names(program: &[Option<usize>], printed: &[Option<usize>], k: usize) -> bool {
    let held = |of: &[Option<usize>]| {
        let mut n = [0; 3];
        of.iter().take(k).flatten().for_each(|i| n[*i] += 1);
        n
    };
    let Some(&at) = program.get(k) else {
        return false;
    };
    let other = matches!((at, printed.get(k)), (Some(a), Some(&Some(p))) if a != p);
    held(program) == held(printed) && !other
}

/// Which of the three a printed ability's kind is.
fn word(kind: &str) -> Option<usize> {
    ["Triggered", "Activated", "Spell"]
        .iter()
        .position(|w| *w == kind)
}

/// Which of triggered, activated and spell an ability is; a scoped or anchored one is none of
/// them, as the print names it for its scope.
fn kind(a: &Ability) -> Option<usize> {
    match a {
        Ability::Triggered { .. } => Some(0),
        Ability::Activated { .. } => Some(1),
        Ability::Spell(_) => Some(2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Gate, gate};
    use super::{names, take_out};
    use gx_front::ir::ability::Ability;
    use gx_front::ir::casting::Casting;
    use gx_front::lower::Lowered;

    /// The card with id `id` as printed, and with printed ability `k` switched off; `None`
    /// without card data.
    fn both(id: &str, k: usize) -> Option<(Lowered, Lowered)> {
        let Gate::Open(o) = gate() else { return None };
        let full = o
            .index
            .lower_one(id)
            .expect("lowers")
            .expect("in the release");
        let without = o.index.lower_without(id, k).expect("lowers without");
        let mut off = full.clone();
        take_out(&mut off, without.expect("the ability is printed"));
        Some((full, off))
    }

    /// An alternative cost takes its rider with it, and nothing printed beside it (CR 702.185a).
    #[test]
    fn switching_warp_off_takes_the_cost_and_its_rider() {
        let Some((full, off)) = both("11809d9b-30f3-49d5-9119-e45b4de044c8", 1) else {
            return;
        };
        let beside: Vec<&Ability> = (full.card.abilities.iter())
            .filter(|a| {
                !matches!(a, Ability::Casting(c) if matches!(**c,
                Casting::AlternativeCost(_) | Casting::WarpRider))
            })
            .collect();
        assert_eq!(full.card.abilities.len(), beside.len() + 2);
        assert_eq!(off.card.abilities.iter().collect::<Vec<_>>(), beside);
    }

    /// An ability printed after a spell ability inside a label is found (CR 702.170a).
    #[test]
    fn an_ability_after_a_labelled_one_is_switched_off() {
        let Some((full, off)) = both("a9471b33-b5b0-408a-9900-6964e5fe42da", 1) else {
            return;
        };
        let spell = |a: &&Ability| matches!(a, Ability::Spell(_));
        let kept: Vec<&Ability> = full.card.abilities.iter().filter(spell).collect();
        assert!(full.card.abilities.len() > kept.len());
        assert_eq!(off.card.abilities.iter().collect::<Vec<_>>(), kept);
    }

    /// A trigger the program splits in two must not be taken for the ability printed after it.
    #[test]
    fn an_ability_is_named_only_where_the_counts_still_agree() {
        let (t, a) = (Some(0), Some(1));
        let (split, print) = ([t, t, a, a], [t, a, a]);
        assert!(names(&split, &print, 0));
        assert!(!names(&split, &print, 1));
        assert!(!names(&split, &print, 2));
        // A keyword the program holds as an activated ability, one for one.
        assert!(names(&[t, a, a], &[t, a, None], 2));
        assert!(!names(&[t, a], &[t, a, None], 2));
    }
}
