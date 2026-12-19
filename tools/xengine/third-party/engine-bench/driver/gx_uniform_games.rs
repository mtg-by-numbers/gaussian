//! gx_uniform_games: a fixed number of two-seat games through mtg-kernel's public session API, every decision
//! answered by a seeded uniform draw over its legal actions (combat inclusion substeps included). Written for
//! gaussian's cross-engine instruction count (2026-12-19); staged into the clone's examples/ by the sandboxed
//! user only; kept here, never committed to mtg-kernel.
//!   gx_uniform_games --lane fast|full --decks A,B --games N --seed S
//! Prints one JSON line: games, natural terminals, physical decisions, policy steps.
use mtg_kernel::rl_session::{
    FastActorResponseV1, FastActorSessionV1, RlEpisodeSessionV1, RlSessionResponseV1, RlSessionTerminalV1,
};
use mtg_kernel::rl::TerminalClassificationV1;
use mtg_kernel::state::SplitMix64;

const CAP: u64 = 200_000;

fn arg(args: &[String], flag: &str, default: &str) -> String {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| default.into())
}

fn pick(rng: &mut SplitMix64, n: u64) -> u32 {
    assert!(n > 0, "a decision with no legal action");
    (rng.next_u64() % n) as u32
}

fn fast(ep: u64, decks: [String; 2], rng: &mut SplitMix64) -> RlSessionTerminalV1 {
    let mut s = FastActorSessionV1::reset_with_decks_and_limits(ep, ep, CAP, CAP * 128, decks).expect("reset");
    let mut r = s.current_response();
    loop {
        match r {
            FastActorResponseV1::Terminal(t) => return t,
            FastActorResponseV1::Decision(d) => {
                let i = pick(rng, d.legal_action_count as u64);
                r = s.step(ep, d.step, i).expect("step");
            }
        }
    }
}

fn full(ep: u64, decks: [String; 2], rng: &mut SplitMix64) -> RlSessionTerminalV1 {
    let mut s = RlEpisodeSessionV1::reset_with_decks_and_limits(ep, ep, CAP, CAP * 128, decks).expect("reset");
    let mut r = s.current_response();
    loop {
        match r {
            RlSessionResponseV1::Terminal(t) => return t,
            RlSessionResponseV1::Decision(d) => {
                let i = pick(rng, d.legal_actions.len() as u64) as usize;
                let a = &d.legal_actions[i];
                r = s.step(ep, d.step, a.selected_index, &a.stable_id.clone()).expect("step");
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lane = arg(&args, "--lane", "fast");
    let decks: Vec<String> = arg(&args, "--decks", "Burn,Burn").split(',').map(String::from).collect();
    let games: u64 = arg(&args, "--games", "100").parse().expect("--games");
    let seed: u64 = arg(&args, "--seed", "1").parse().expect("--seed");
    let (mut natural, mut decisions, mut steps, mut digest) = (0u64, 0u64, 0u64, 0xcbf2_9ce4_8422_2325u64);
    for g in 0..games {
        let ep = seed + g;
        let mut rng = SplitMix64::seed(ep ^ 0x9e37_79b9_7f4a_7c15);
        let pair = [decks[0].clone(), decks[1].clone()];
        let t = if lane == "full" { full(ep, pair, &mut rng) } else { fast(ep, pair, &mut rng) };
        natural += u64::from(matches!(t.terminal_classification, TerminalClassificationV1::Natural));
        decisions += t.physical_decision_count;
        steps += t.policy_step_count;
        for b in t.policy_step_count.to_le_bytes() {
            digest = (digest ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    println!(
        "{{\"lane\":\"{lane}\",\"decks\":\"{}\",\"games\":{games},\"seed\":{seed},\"natural\":{natural},\"physical_decisions\":{decisions},\"policy_steps\":{steps},\"digest\":\"{digest:016x}\"}}",
        decks.join(",")
    );
}
