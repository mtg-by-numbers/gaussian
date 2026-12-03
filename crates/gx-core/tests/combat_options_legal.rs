//! Property test: no offered combat option leads to an illegal declaration or
//! dead end across random attacker and blocker boards (#82).

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::control::Topic;
use gx_core::legal::operand::{Action, decode};
use std::collections::BTreeSet;

const BLOCK_SEED: u64 = 0x82_b10c_5eed_0001;
const ATTACK_SEED: u64 = 0x82_a77a_5eed_0002;
const SEEDS: usize = 150;

const ATTACKERS: &[u16] = &[BEAR, MENACE_PLAIN, MENACE_MUST, MUST_PLAIN, LURE_BEAST];
const BLOCKERS: &[u16] = &[BEAR, DUTY_GUARD, TOLL_GUARD, TOLL_MUST_BLK];
const TAX_ATTACKERS: &[u16] = &[TOLL_BOAR, TOLL_MUST_ATK, MUST_BOAR];

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn usize(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) != 0
    }
}

fn check_unique_and_unused(
    codes: &[u32],
    used: &BTreeSet<u16>,
    want_block: bool,
    ctx: &str,
) -> (Option<usize>, Vec<usize>) {
    let done = code(class::DONE, 0);
    let mut seen = BTreeSet::new();
    let mut done_idx = None;
    let mut non_done = Vec::new();
    for (idx, &c) in codes.iter().enumerate() {
        assert!(
            seen.insert(c),
            "{ctx}: duplicate offered code {c:#x} in {codes:#x?}"
        );
        if c == done {
            done_idx = Some(idx);
            continue;
        }
        non_done.push(idx);
        let slot = match decode(c) {
            Action::Block { slot, .. } if want_block => slot,
            Action::Attack { slot, .. } if !want_block => slot,
            other => panic!("{ctx}: unexpected offered action {other:?} ({c:#x})"),
        };
        assert!(
            !used.contains(&slot),
            "{ctx}: already-used creature slot {slot} offered again in {codes:#x?}"
        );
    }
    if done_idx.is_none() {
        assert!(
            !non_done.is_empty(),
            "{ctx}: dead end: neither DONE nor any declaration code offered"
        );
    }
    (done_idx, non_done)
}

fn finish_mana_window(w: &mut W, mut d: Decision, want_kind: DecisionKind, ctx: &str) {
    let done = code(class::DONE, 0);
    for step_idx in 0..16 {
        if d.kind != DecisionKind::Choose || d.topic != Topic::Mana {
            assert_ne!(
                d.kind, want_kind,
                "{ctx}: mana payment rolled back to {want_kind:?}"
            );
            return;
        }
        let codes = w.codes(&d);
        let idx = codes
            .iter()
            .position(|&c| c == done)
            .or_else(|| {
                codes
                    .iter()
                    .position(|&c| matches!(decode(c), Action::Mana { .. }))
            })
            .unwrap_or_else(|| {
                panic!("{ctx} mana step={step_idx}: no DONE or MANA in {codes:#x?}")
            });
        let outcome = w
            .try_apply(&d, idx as u16)
            .unwrap_or_else(|e| panic!("{ctx} mana step={step_idx}: apply failed: {e:?}"));
        let Outcome::Decision(next) = outcome else {
            panic!("{ctx} mana step={step_idx}: expected Decision, got {outcome:?}");
        };
        d = next;
    }
    panic!("{ctx}: mana window did not terminate");
}

fn run_declaration_loop(
    w: &mut W,
    rng: &mut Rng,
    mut d: Decision,
    want_kind: DecisionKind,
    ctx: &str,
) {
    let want_block = want_kind == DecisionKind::DeclareBlockers;
    let mut used = BTreeSet::new();
    for step_idx in 0..32 {
        assert_eq!(d.kind, want_kind, "{ctx} step={step_idx}");
        let codes = w.codes(&d);
        let (done_idx, non_done) = check_unique_and_unused(&codes, &used, want_block, ctx);

        let pick_done = done_idx.is_some() && (non_done.is_empty() || rng.bool());
        let chosen_idx = if pick_done {
            done_idx.unwrap()
        } else {
            non_done[rng.usize(non_done.len())]
        };
        let chosen_code = codes[chosen_idx];
        let outcome = w.try_apply(&d, chosen_idx as u16).unwrap_or_else(|e| {
            panic!("{ctx} step={step_idx}: apply({chosen_code:#x}) failed: {e:?}")
        });

        if pick_done {
            let Outcome::Decision(next) = outcome else {
                panic!("{ctx} step={step_idx}: after DONE expected Decision, got {outcome:?}");
            };
            finish_mana_window(w, next, want_kind, ctx);
            return;
        }
        let slot = match decode(chosen_code) {
            Action::Block { slot, .. } | Action::Attack { slot, .. } => slot,
            other => panic!("{ctx}: unexpected chosen action {other:?}"),
        };
        used.insert(slot);
        match outcome {
            Outcome::Decision(next) if next.kind == want_kind => d = next,
            Outcome::Decision(next) => {
                finish_mana_window(w, next, want_kind, ctx);
                return;
            }
            other => panic!("{ctx} step={step_idx}: unexpected outcome {other:?}"),
        }
    }
    panic!("{ctx}: declaration loop did not terminate");
}

#[test]
fn offered_block_options_never_lead_to_illegal_declaration() {
    let mut rng = Rng(BLOCK_SEED);
    let mut reached = 0usize;

    for idx in 0..SEEDS {
        let mut w = W::new(100 + idx as u64);
        let a = w.active();
        let def = next_seat(a);

        let n_atk = 1 + rng.usize(4);
        let n_blk = 1 + rng.usize(4);
        let n_lands = rng.usize(5);

        let mut atk_cards = Vec::with_capacity(n_atk);
        let mut pairs = Vec::with_capacity(n_atk);
        for _ in 0..n_atk {
            let card = ATTACKERS[rng.usize(ATTACKERS.len())];
            atk_cards.push(card);
            pairs.push((w.create(card, a), def));
        }
        let mut blk_cards = Vec::with_capacity(n_blk);
        for _ in 0..n_blk {
            let card = BLOCKERS[rng.usize(BLOCKERS.len())];
            blk_cards.push(card);
            w.create(card, def);
        }
        for _ in 0..n_lands {
            w.create(SPRING_G, def);
        }

        let o = w.declare_attackers(&pairs);
        let o = w.until(o, |w, d| {
            d.kind == DecisionKind::DeclareBlockers || w.active() != a
        });
        let Outcome::Decision(d) = o else {
            panic!("seed={BLOCK_SEED:#x} idx={idx}: unexpected non-decision {o:?}");
        };
        if d.kind != DecisionKind::DeclareBlockers {
            continue;
        }
        reached += 1;
        let ctx = format!(
            "block seed={BLOCK_SEED:#x} idx={idx} atk={atk_cards:?} blk={blk_cards:?} lands={n_lands}"
        );
        run_declaration_loop(&mut w, &mut rng, d, DecisionKind::DeclareBlockers, &ctx);
    }

    assert!(
        reached >= 100,
        "expected >= 100 boards to reach DeclareBlockers, got {reached}/{SEEDS}"
    );
}

#[test]
fn offered_attack_options_never_lead_to_illegal_declaration() {
    let mut rng = Rng(ATTACK_SEED);
    let mut reached = 0usize;

    for idx in 0..SEEDS {
        let mut w = W::new(1000 + idx as u64);
        let a = w.active();
        let def = next_seat(a);

        let n_atk = 1 + rng.usize(4);
        let n_lands = rng.usize(5);
        let taxed_def = rng.bool();

        let mut atk_cards = Vec::with_capacity(n_atk);
        for _ in 0..n_atk {
            let card = TAX_ATTACKERS[rng.usize(TAX_ATTACKERS.len())];
            atk_cards.push(card);
            w.create(card, a);
        }
        for _ in 0..n_lands {
            w.create(SPRING_G, a);
        }
        if taxed_def {
            w.create(TAX_WARD, def);
        }

        let o = w.step();
        let o = w.until(o, |w, d| {
            d.kind == DecisionKind::DeclareAttackers || w.active() != a
        });
        let Outcome::Decision(d) = o else {
            panic!("seed={ATTACK_SEED:#x} idx={idx}: unexpected non-decision {o:?}");
        };
        if d.kind != DecisionKind::DeclareAttackers {
            continue;
        }
        reached += 1;
        let ctx = format!(
            "attack seed={ATTACK_SEED:#x} idx={idx} atk={atk_cards:?} lands={n_lands} tax_ward={taxed_def}"
        );
        run_declaration_loop(&mut w, &mut rng, d, DecisionKind::DeclareAttackers, &ctx);
    }

    assert!(
        reached >= 100,
        "expected >= 100 boards to reach DeclareAttackers, got {reached}/{SEEDS}"
    );
}
