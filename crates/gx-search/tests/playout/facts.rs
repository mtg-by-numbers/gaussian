//! HB8: the walk hands its rollouts the printed card facts (`CardFacts`,
//! HB1b) the planner holds, under both children, and a policy that ignores
//! them plans as it did without them; `hbot` is the policy that reads them.

use super::*;

use gx_encode::facts::CardFacts;
use gx_policy::{Hbot, Policy};

/// The printed card facts of `game`'s program, built once (HB8).
fn facts(game: &Game) -> CardFacts {
    let cards = u16::try_from(game.cmdr.book.len()).expect("a program of cards");
    CardFacts::build(&game.cmdr.book, cards)
}

/// What the witness saw at one decision.
#[derive(Clone, Copy)]
struct Seen {
    /// The walk attached a table.
    table: bool,
    /// The answering seat's known hand as the seat view lists it.
    known: u32,
    /// Those hand cards whose printed facts the table answers
    /// ([`gx_encode::SeatView::facts_of`], what `hbot` reads).
    with_facts: u32,
}

/// The walk hands every decision it poses the table the planner holds (HB8),
/// under both children, and hands it nothing when the planner holds none: a
/// policy reading printed facts the way `hbot` does sees every known hand
/// card's facts with the table, and none without it.
#[test]
fn the_walk_hands_the_policy_its_facts() {
    use gx_encode::view::Place;
    use gx_encode::{Pending, SeatView};
    use gx_policy::{Info, Tier};
    use std::cell::RefCell;
    use std::rc::Rc;

    static INFO: Info = Info {
        name: "facts-witness",
        tier: Tier::Baseline,
        needs_autopay: true,
        needs_chars: false,
        memory_bytes: 0,
    };
    #[derive(Clone)]
    struct Witness(Rc<RefCell<Vec<Seen>>>);
    impl Policy for Witness {
        fn info(&self) -> &'static Info {
            &INFO
        }
        fn reset(&mut self, _seed: u64, _seat: u8) {}
        fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, _cx: &PolCtx) -> u16 {
            let hand = v
                .objects()
                .filter(|o| o.place == Place::Hand && o.known)
                .collect::<Vec<_>>();
            let with_facts = hand.iter().filter(|o| v.facts_of(o, p).is_some()).count();
            self.0.borrow_mut().push(Seen {
                table: p.facts.is_some(),
                known: u32::try_from(hand.len()).expect("a hand of cards"),
                with_facts: u32::try_from(with_facts).expect("a hand of cards"),
            });
            0
        }
    }

    let Some(mut game) = Game::build() else {
        return;
    };
    let facts = facts(&game);
    let program: &dyn Program = &game.cmdr.book;
    let base = Cfg {
        sims_per_option: 2,
        horizon: 2,
        ..plan_cfg(Child::Fork)
    };
    for child in [Child::Fork, Child::Mark] {
        let cfg = Cfg { child, ..base };
        for attached in [true, false] {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let mut planner = Planner::new();
            if attached {
                planner = planner.with_facts(&facts);
            }
            let r = game
                .roots
                .iter_mut()
                .find(|r| r.codes.len() >= 2)
                .expect("a root with two options");
            let mut root =
                Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
            planner
                .plan(&mut root, &cfg, &Witness(Rc::clone(&seen)))
                .expect("plan");
            r.dec = root.dec();
            let seen = seen.borrow();
            assert!(
                !seen.is_empty(),
                "{child:?}, attached={attached}: no decision was posed"
            );
            assert!(
                seen.iter().all(|s| s.table == attached),
                "{child:?}, attached={attached}: a decision the planner did not hold a table for"
            );
            assert!(
                seen.iter().any(|s| s.known > 0),
                "{child:?}, attached={attached}: no decision posed a seat with a known hand"
            );
            for s in seen.iter() {
                let want = if attached { s.known } else { 0 };
                assert_eq!(
                    s.with_facts, want,
                    "{child:?}, attached={attached}: facts_of over the known hand"
                );
            }
        }
    }
}

/// HB8 changes no policy that ignores the facts: `random` reads none, so its
/// plans are the plans it made before the table was attached.
#[test]
fn facts_do_not_move_a_policy_that_ignores_them() {
    let Some(mut game) = Game::build() else {
        return;
    };
    let facts = facts(&game);
    let cfg = plan_cfg(Child::Fork);
    let mut plain = Planner::new();
    let without = game.plan_all(&mut plain, &cfg);
    let mut attached = Planner::new().with_facts(&facts);
    let with = game.plan_all(&mut attached, &cfg);
    assert_eq!(
        without, with,
        "`random` reads no facts: its plans are the same either way"
    );
}

/// Plans every root with `pol` (`Game::plan_all` fixes the rollout policy to
/// `Random`), writing each root's re-posed decision back.
fn plan_all_with<P: Policy + Clone>(
    game: &mut Game,
    planner: &mut Planner<'_>,
    cfg: &Cfg,
    pol: &P,
) -> Vec<Plan> {
    let program: &dyn Program = &game.cmdr.book;
    game.roots
        .iter_mut()
        .map(|r| {
            let mut root =
                Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
            let plan = planner.plan(&mut root, cfg, pol).expect("plan");
            r.dec = root.dec();
            plan
        })
        .collect()
}

/// `hbot` is a rollout policy of the walk with the table attached (HB8): it
/// reads printed facts (`CardFacts`, `SeatView::facts_of`) and pulls `chars`,
/// so a plan over every root of the game must run to completion with no
/// stalled simulation and score every option.
#[test]
fn hbot_plans_in_the_walk_with_the_facts_attached() {
    let Some(mut game) = Game::build() else {
        return;
    };
    let facts = facts(&game);
    let cfg = plan_cfg(Child::Fork);
    let mut planner = Planner::new().with_facts(&facts);
    let plans = plan_all_with(&mut game, &mut planner, &cfg, &Hbot::new());
    assert_eq!(plans.len(), game.roots.len(), "one plan per root");
    for (i, p) in plans.iter().enumerate() {
        assert_eq!(p.stalled, 0, "root {i}: a simulation stalled");
        assert_eq!(
            p.scored.iter().sum::<u32>(),
            p.sims,
            "root {i}: every simulation is scored"
        );
        assert!(p.decisions > 0, "root {i}: no decisions rolled out");
    }
}
