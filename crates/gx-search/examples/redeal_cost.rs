//! `redeal_cost --worlds N`: builds the roots of the fairness test (a real
//! four-seat Commander game played by `Heuristic`, then the edited roots) and
//! makes `N` worlds round-robin over them, each for the next seat in turn.
//!
//! This is the workload the cost of a redeal is measured on (Callgrind between
//! two `N`, release profile): the roots do not depend on `N`, so the difference
//! is the worlds alone. Prints the worlds made, the refusals and the cards moved.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../tests/fair/roots.rs"]
mod roots;

use std::process::ExitCode;

use gx_search::determinise::{Redeal, world_seed};
use roots::{Dv, N, St};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let worlds = match (
        args.next().as_deref(),
        args.next().map(|n| n.parse::<u32>()),
    ) {
        (Some("--worlds"), Some(Ok(n))) => n,
        _ => {
            eprintln!("usage: redeal_cost --worlds N");
            return ExitCode::from(2);
        }
    };
    let Some(mut fx) = roots::build() else {
        return ExitCode::SUCCESS;
    };
    let edited = roots::edited(&fx.roots);
    fx.roots.extend(edited);
    let mut re = Redeal::new();
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let (mut made, mut refused, mut moved) = (0u32, 0u32, 0u64);
    for i in 0..worlds {
        let root = &fx.roots[i as usize % fx.roots.len()];
        let seat = (i as usize / fx.roots.len() % N) as u8;
        match re.world(&root.g, &root.d, &mut g, &mut d, seat, world_seed(1, i)) {
            Ok(dealt) => {
                made += 1;
                moved += u64::from(dealt.moved);
            }
            Err(_) => refused += 1,
        }
    }
    println!(
        "redeal_cost: {} roots, {made} worlds, {refused} refused, {moved} cards moved",
        fx.roots.len()
    );
    ExitCode::SUCCESS
}
