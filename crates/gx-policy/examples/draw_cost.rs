//! Measures instructions per 64-bit draw for the pseudorandom options
//! compared in `docs/seeding.md`.
//!
//! Usage:
//!   draw_cost --gen NAME --n N [--seed HEX_OR_DEC] [--seat U8] [--ordinal U64]
//!   draw_cost --check
//!
//! Generators: `splitmix`, `fmix64`, `xoshiro256`, `philox`, `pcg64`.

#![forbid(unsafe_code)]

use std::env;
use std::hint::black_box;
use std::process::ExitCode;

use gx_policy::seed::{child, decision_seed, seat_seed, stream};
use gx_policy::{Ctx, draw};
use gx_state::rng::Xoshiro256;

const GOLDEN: &str = include_str!("../golden/seed.tsv");

// ---------------------------------------------------------------- generators

/// SplitMix64 decision derivation through `gx-policy`'s own primitive:
/// `seat_seed = game_seed ^ (seat + 1)`, `decision_seed = splitmix64(seat_seed ^ splitmix64(ordinal))`.
fn run_splitmix(seed: u64, seat: u8, start: u64, n: u64) -> u64 {
    let mut acc = 0u64;
    for i in 0..n {
        acc = black_box(acc ^ decision_seed(seed, seat, start.wrapping_add(i)));
    }
    acc
}

/// MurmurHash3 64-bit finaliser (`fmix64`), applied in the same two-step
/// per-decision form `fmix64(seat_seed ^ fmix64(ordinal))`.
fn fmix64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

fn run_fmix64(seed: u64, seat: u8, start: u64, n: u64) -> u64 {
    let ss = seed ^ (u64::from(seat) + 1);
    let mut acc = 0u64;
    for i in 0..n {
        acc = black_box(acc ^ fmix64(ss ^ fmix64(start.wrapping_add(i))));
    }
    acc
}

/// `gx-state`'s carried-state xoshiro256** generator.
fn run_xoshiro256(seed: u64, seat: u8, n: u64) -> u64 {
    let mut rng = Xoshiro256::from_seed(seed ^ (u64::from(seat) + 1));
    let mut acc = 0u64;
    for _ in 0..n {
        acc = black_box(acc ^ rng.next_u64());
    }
    acc
}

/// Philox-4x32-10 counter-based generator (one 10-round block per decision,
/// returning the low 64 bits of the 128-bit output).
fn philox4x32_10(mut ctr: [u32; 4], mut key: [u32; 2]) -> [u32; 4] {
    const M0: u64 = 0xd251_1f53;
    const M1: u64 = 0xcd9e_8d57;
    const W0: u32 = 0x9e37_79b9;
    const W1: u32 = 0xbb67_ae85;
    for _ in 0..10 {
        let p0 = M0.wrapping_mul(u64::from(ctr[0]));
        let p1 = M1.wrapping_mul(u64::from(ctr[2]));
        let (lo0, hi0) = (p0 as u32, (p0 >> 32) as u32);
        let (lo1, hi1) = (p1 as u32, (p1 >> 32) as u32);
        ctr = [hi1 ^ ctr[1] ^ key[0], lo1, hi0 ^ ctr[3] ^ key[1], lo0];
        key[0] = key[0].wrapping_add(W0);
        key[1] = key[1].wrapping_add(W1);
    }
    ctr
}

fn run_philox(seed: u64, seat: u8, start: u64, n: u64) -> u64 {
    let ss = seed ^ (u64::from(seat) + 1);
    let key = [ss as u32, (ss >> 32) as u32];
    let mut acc = 0u64;
    for i in 0..n {
        let ord = start.wrapping_add(i);
        let out = philox4x32_10([ord as u32, (ord >> 32) as u32, 0, 0], key);
        let v = u64::from(out[0]) | (u64::from(out[1]) << 32);
        acc = black_box(acc ^ v);
    }
    acc
}

/// PCG64 (PCG-XSL-RR-128/64): 128-bit LCG state, 64-bit output.
struct Pcg64 {
    state: u128,
    inc: u128,
}

impl Pcg64 {
    const MULT: u128 = 0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645;

    fn from_seed(seed: u64) -> Self {
        let mut r = Self {
            state: 0,
            inc: (u128::from(seed) << 1) | 1,
        };
        let _ = r.next_u64();
        r.state = r.state.wrapping_add(u128::from(seed));
        let _ = r.next_u64();
        r
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(Self::MULT).wrapping_add(self.inc);
        let x = ((self.state >> 64) as u64) ^ (self.state as u64);
        x.rotate_right((self.state >> 122) as u32)
    }
}

fn run_pcg64(seed: u64, seat: u8, n: u64) -> u64 {
    let mut rng = Pcg64::from_seed(seed ^ (u64::from(seat) + 1));
    let mut acc = 0u64;
    for _ in 0..n {
        acc = black_box(acc ^ rng.next_u64());
    }
    acc
}

// ---------------------------------------------------------------- golden check

fn parse_u64(s: &str) -> Result<u64, String> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|e| format!("bad hex u64 {s:?}: {e}"))
    } else {
        s.parse::<u64>().map_err(|e| format!("bad u64 {s:?}: {e}"))
    }
}

fn check_row(cols: &[&str]) -> Result<bool, String> {
    match cols {
        ["tag", _, _] => Ok(false),
        ["decision", g, s, o, ss, ds] => {
            let (g, o, want_ss, want_ds) =
                (parse_u64(g)?, parse_u64(o)?, parse_u64(ss)?, parse_u64(ds)?);
            let seat = s
                .parse::<u8>()
                .map_err(|e| format!("bad seat {s:?}: {e}"))?;
            let got_ss = seat_seed(g, seat);
            let got_ds = run_splitmix(g, seat, o, 1);
            if got_ss != want_ss || got_ds != want_ds {
                return Err(format!(
                    "decision mismatch for ({g:#x}, {seat}, {o:#x}): got ({got_ss:#x}, {got_ds:#x}), want ({want_ss:#x}, {want_ds:#x})"
                ));
            }
            Ok(true)
        }
        ["child", p, t, out] => check_eq(
            "child",
            child(parse_u64(p)?, parse_u64(t)?),
            parse_u64(out)?,
        ),
        ["stream", p, t, j, out] => check_eq(
            "stream",
            stream(parse_u64(p)?, parse_u64(t)?, parse_u64(j)?),
            parse_u64(out)?,
        ),
        ["draw", g, s, o, salt, bound, out] => {
            let ord = u32::try_from(parse_u64(o)?).map_err(|_| "ordinal overflow".to_owned())?;
            let cx = Ctx {
                seed: parse_u64(g)?,
                seat: s
                    .parse::<u8>()
                    .map_err(|e| format!("bad seat {s:?}: {e}"))?,
                ordinal: ord,
                turn: 0,
            };
            let bound = bound
                .parse::<u32>()
                .map_err(|e| format!("bad bound {bound:?}: {e}"))?;
            check_eq(
                "draw",
                u64::from(draw(&cx, parse_u64(salt)?, bound)),
                parse_u64(out)?,
            )
        }
        other => Err(format!("unknown golden row: {other:?}")),
    }
}

fn check_eq(label: &str, got: u64, want: u64) -> Result<bool, String> {
    if got != want {
        return Err(format!("{label} mismatch: got {got:#x}, want {want:#x}"));
    }
    Ok(true)
}

fn check_golden() -> Result<usize, String> {
    let mut checked = 0usize;
    for line in GOLDEN.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if check_row(&cols)? {
            checked += 1;
        }
    }
    Ok(checked)
}

// ---------------------------------------------------------------- cli

struct Args {
    kind: String,
    n: u64,
    seed: u64,
    seat: u8,
    ordinal: u64,
    check: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        kind: String::from("splitmix"),
        n: 1_000,
        seed: 0,
        seat: 0,
        ordinal: 0,
        check: false,
    };
    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut next = |name: &str| it.next().ok_or_else(|| format!("missing value for {name}"));
        match flag.as_str() {
            "--gen" => args.kind = next("--gen")?,
            "--n" => args.n = parse_u64(&next("--n")?)?,
            "--seed" => args.seed = parse_u64(&next("--seed")?)?,
            "--seat" => {
                let v = next("--seat")?;
                args.seat = v
                    .parse::<u8>()
                    .map_err(|e| format!("bad --seat {v:?}: {e}"))?;
            }
            "--ordinal" => args.ordinal = parse_u64(&next("--ordinal")?)?,
            "--check" => args.check = true,
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(args)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("draw_cost: {e}");
            return ExitCode::FAILURE;
        }
    };
    if args.check {
        match check_golden() {
            Ok(n) => {
                println!("check: ok ({n} golden rows)");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("draw_cost: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    let seed = black_box(args.seed);
    let seat = black_box(args.seat);
    let ordinal = black_box(args.ordinal);
    let n = black_box(args.n);
    let acc = match args.kind.as_str() {
        "splitmix" => run_splitmix(seed, seat, ordinal, n),
        "fmix64" => run_fmix64(seed, seat, ordinal, n),
        "xoshiro256" | "xoshiro" => run_xoshiro256(seed, seat, n),
        "philox" => run_philox(seed, seat, ordinal, n),
        "pcg64" => run_pcg64(seed, seat, n),
        other => {
            eprintln!(
                "draw_cost: unknown --gen {other:?} (use splitmix, fmix64, xoshiro256, philox, pcg64)"
            );
            return ExitCode::FAILURE;
        }
    };
    println!("{} n={} acc=0x{:016x}", args.kind, args.n, black_box(acc));
    ExitCode::SUCCESS
}
