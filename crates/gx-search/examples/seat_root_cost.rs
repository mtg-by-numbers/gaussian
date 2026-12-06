//! `seat_root_cost --seat-roots N | --worlds N`: the cost of the fence
//! (`gx_search::seat::root`), measured as `redeal_cost` measures a world
//! (Callgrind between two `N`, release profile), over the roots of the
//! fairness test: a real four-seat Commander game played by `Heuristic`, then
//! the edited roots.
//!
//! - `--seat-roots N`: `N` seat roots, round-robin over the roots, each for
//!   the next seat in turn: what a search pays once, before its first world.
//! - `--worlds N`: one seat root per root and seat first (the same work for
//!   every `N`), then `N` worlds dealt from them in `redeal_cost`'s order and
//!   with its seeds: what a search pays per world, beside `redeal_cost`'s
//!   world dealt from the true root.
//!
//! Prints what was made and refused. Report-only: a gated bench row would be
//! a change to the protected bench (`gx-bench`).

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../tests/fair/roots.rs"]
mod roots;

use std::process::ExitCode;

use gx_search::determinise::{Redeal, world_seed};
use gx_search::seat::root::{Lists, SeatRoot};
use roots::{Dv, N, St};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (worlds, n) = match (
        args.next().as_deref(),
        args.next().map(|n| n.parse::<u32>()),
    ) {
        (Some("--seat-roots"), Some(Ok(n))) => (false, n),
        (Some("--worlds"), Some(Ok(n))) => (true, n),
        _ => {
            eprintln!("usage: seat_root_cost --seat-roots N | --worlds N");
            return ExitCode::from(2);
        }
    };
    let Some(mut fx) = roots::build() else {
        return ExitCode::SUCCESS;
    };
    let edited = roots::edited(&fx.roots);
    fx.roots.extend(edited);
    let k = fx.roots.len();
    // Root `i % k` for seat `i / k % N`, as `redeal_cost` deals them.
    let at = |i: u32| (i as usize % k, (i as usize / k % N) as u8);
    let (mut made, mut refused) = (0u32, 0u32);
    if !worlds {
        let mut sr = SeatRoot::new();
        for i in 0..n {
            let (r, seat) = at(i);
            let root = &fx.roots[r];
            let got = sr.of(
                (&root.g, &root.d),
                seat,
                Lists::Exact,
                &fx.cmdr.book,
                &mut fx.x,
            );
            match got {
                Ok(_) => made += 1,
                Err(_) => refused += 1,
            }
        }
        println!("seat_root_cost: {k} roots, {made} seat roots, {refused} refused");
        return ExitCode::SUCCESS;
    }
    let mut srs: Vec<SeatRoot> = (0..k * N).map(|_| SeatRoot::new()).collect();
    for (j, sr) in srs.iter_mut().enumerate() {
        let root = &fx.roots[j % k];
        let seat = (j / k) as u8;
        let _ = sr.of(
            (&root.g, &root.d),
            seat,
            Lists::Exact,
            &fx.cmdr.book,
            &mut fx.x,
        );
    }
    let mut re = Redeal::new();
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    for i in 0..n {
        let (r, seat) = at(i);
        let sr = &srs[usize::from(seat) * k + r];
        if !sr.dealable() {
            refused += 1;
            continue;
        }
        match re.world(
            sr.store(),
            sr.derived(),
            &mut g,
            &mut d,
            seat,
            world_seed(1, i),
        ) {
            Ok(_) => made += 1,
            Err(_) => refused += 1,
        }
    }
    println!("seat_root_cost: {k} roots, {made} worlds from seat roots, {refused} refused");
    ExitCode::SUCCESS
}
