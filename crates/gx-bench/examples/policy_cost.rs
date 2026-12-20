//! `policy_cost`: play four-seat real Commander games under a `gx-policy`
//! baseline (`fixed`, `random`, `heuristic`), then replay the exact recorded
//! answers with `gx_policy::Replay` and assert both runs end in the same
//! `gxchain64` event-chain hash.
//!
//! Policy calls go through a single `#[inline(never)]` function
//! (`policy_call`) so Callgrind `--toggle-collect=*policy_call*` isolates
//! policy cost alone, while `--toggle-collect=*play_policy_game*` and
//! `--toggle-collect=*play_replay_game*` isolate whole-game play with and
//! without policy calls (excluding card loading).
//!
//! ```text
//! policy_cost --policy fixed --seed 1 [--turn-cap 40] [--mode both|policy|replay] [--repeats 1]
//! ```
//!
//! `--seed n` names game number `n`, seeded `game_seed(NUMBERED, n)` (`docs/seeding.md`).

#![forbid(unsafe_code)]

use std::process::ExitCode;

use gx_bench::real::RealBook;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_bench::transition::n4::{Dv, N, St};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_log::log as gxlog;
use gx_policy::seed::{NUMBERED, game_seed};
use gx_policy::{Baseline, Ctx as PolCtx, Policy, Replay, answer_with_names, baseline};
use gx_prog::format::FormatId;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

/// Default turn cap per four-seat Commander game (matches `xengine::MAX_TURNS`).
const DEFAULT_TURN_CAP: u32 = 300;
/// Hard decision cap to stop any unexpected loop.
const MAX_DECISIONS: u64 = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Both,
    Policy,
    Replay,
}

impl Mode {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "both" => Ok(Self::Both),
            "policy" => Ok(Self::Policy),
            "replay" => Ok(Self::Replay),
            _ => Err(format!(
                "unknown --mode {s}: expected both, policy, or replay"
            )),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Args {
    policy: String,
    seeds: Vec<u64>,
    turn_cap: u32,
    mode: Mode,
    repeats: u32,
}

fn parse_seeds(spec: &str) -> Result<Vec<u64>, String> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let s: u64 = trimmed
            .parse()
            .map_err(|_| format!("bad seed {trimmed}: expected unsigned integer"))?;
        out.push(s);
    }
    if out.is_empty() {
        return Err("empty --seed list".to_owned());
    }
    Ok(out)
}

fn parse_args(argv: &[String]) -> Result<Args, String> {
    let mut policy = String::from("fixed");
    let mut seeds: Vec<u64> = Vec::new();
    let mut turn_cap = DEFAULT_TURN_CAP;
    let mut mode = Mode::Both;
    let mut repeats = 1u32;

    let mut it = argv.iter();
    while let Some(raw) = it.next() {
        let trimmed = raw.trim_start_matches('-');
        let (flag, inline) = match trimmed.split_once('=') {
            Some((k, v)) => (k, Some(v.to_owned())),
            None => (trimmed, None),
        };
        let mut val = || -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            it.next()
                .cloned()
                .ok_or_else(|| format!("{raw} wants a value"))
        };
        match flag {
            "policy" => policy = val()?,
            "seed" | "seeds" => seeds.extend(parse_seeds(&val()?)?),
            "turn-cap" => {
                turn_cap = val()?
                    .parse()
                    .map_err(|_| "--turn-cap wants a positive integer")?;
                if turn_cap == 0 {
                    return Err("--turn-cap must be at least 1".to_owned());
                }
            }
            "mode" => mode = Mode::parse(&val()?)?,
            "repeats" => {
                repeats = val()?
                    .parse()
                    .map_err(|_| "--repeats wants a positive integer")?;
                if repeats == 0 {
                    return Err("--repeats must be at least 1".to_owned());
                }
            }
            _ => return Err(format!("unknown flag {raw}")),
        }
    }
    if !matches!(policy.as_str(), "fixed" | "random" | "heuristic") {
        return Err(format!(
            "unsupported --policy {policy}: expected fixed, random, or heuristic"
        ));
    }
    if seeds.is_empty() {
        seeds.push(1);
    }
    Ok(Args {
        policy,
        seeds,
        turn_cap,
        mode,
        repeats,
    })
}

/// Zero-allocation `FullLog` that folds every emitted event into the
/// `gxchain64` v1 event-chain hash (identical to `gx_log::log::FullRing`).
#[derive(Clone, Copy, Debug)]
struct ChainLog {
    tail: u64,
    hash: u64,
}

impl ChainLog {
    const fn new() -> Self {
        Self {
            tail: 0,
            hash: gxlog::SEED,
        }
    }
}

impl FullLog for ChainLog {
    fn append(&mut self, ev: &Event) {
        self.tail += 1;
        self.hash = gxlog::step(self.hash, &ev.to_bytes());
    }

    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.tail,
            chain_hash: self.hash,
        }
    }

    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        if mark.ring_tail > self.tail {
            return Err(FullLogError::Ahead {
                mark: mark.ring_tail,
                tail: self.tail,
            });
        }
        Ok(())
    }

    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.check(mark)?;
        self.tail = mark.ring_tail;
        self.hash = mark.chain_hash;
        Ok(())
    }
}

/// Reusable engine buffers kept across repeats so setup allocation never
/// enters the measured game functions.
struct Buffers {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl Buffers {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GameResult {
    decisions: u64,
    turns: u32,
    winner: i8,
    stalled: bool,
    chain_hash: u64,
    events: u64,
}

fn list_codes<P: Program>(
    bufs: &mut Buffers,
    book: &P,
    dec: &Decision,
    out: &mut [u32; 1024],
) -> usize {
    if let Some(codes) = legal::posed(&*bufs.x, &*bufs.g, dec)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *bufs.x);
    let mut log = ();
    let mut cx =
        Ctx::<NoJournal, (), St, StoreRng>::new(&mut bufs.g, &mut bufs.d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return 0;
    };
    let n = usize::from(dec.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    n
}

fn start_game(
    bufs: &mut Buffers,
    log: &mut ChainLog,
    cmdr: &RealCmdr,
    seed: u64,
) -> Result<Outcome, String> {
    *bufs.g = St::EMPTY;
    *bufs.d = Dv::ZERO;
    *bufs.x = Scratch::ZERO;
    bufs.g.set_rng(&Xoshiro256::from_seed(seed));
    let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
        let mut cx =
            Ctx::<Full, ChainLog, St, StoreRng>::new(&mut bufs.g, &mut bufs.d, log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        let opts = Options { autopay: true };
        commander::start_with(&mut cx, &setup, &cmds, opts)
            .map_err(|e| format!("start seed {seed}: {e:?}"))?;
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
    step::<Full, ChainLog, St, StoreRng>(&mut bufs.g, &mut bufs.d, log, &mut env)
        .map_err(|e| format!("first step seed {seed}: {e:?}"))
}

fn finish_result(
    bufs: &mut Buffers,
    log: &ChainLog,
    outcome: Outcome,
    decisions: u64,
    stalled: bool,
) -> GameResult {
    let r = EmitStore::regions(&mut *bufs.g);
    let turns = r.turn_plan.turn_no;
    let winners = r.header.seat_fields[5];
    let winner = if !stalled && matches!(outcome, Outcome::Over) && winners.count_ones() == 1 {
        winners.trailing_zeros() as i8
    } else {
        -1
    };
    GameResult {
        decisions,
        turns,
        winner,
        stalled,
        chain_hash: log.hash,
        events: log.tail,
    }
}

/// The one non-inlined policy-call seam so Callgrind `--toggle-collect`
/// isolates policy cost (including `chars::pull` when `needs_chars` is set).
/// Answers with `book.choosable_names()` attached (CR 201.4, 709.4a), as the
/// engine's own driver does, so a `Choose` (`kind::NAME`) decision decodes to
/// its stable `u32` card-name id.
#[inline(never)]
fn policy_call(
    pol: &mut Baseline,
    bufs: &mut Buffers,
    book: &RealBook,
    dec: &Decision,
    codes: &[u32],
    cx: &PolCtx,
) -> Result<u16, String> {
    let chars = if pol.info().needs_chars {
        gx_view::chars::pull(&*bufs.g, &mut *bufs.d, book, &mut *bufs.x)
            .map_err(|e| format!("chars pull: {e:?}"))?;
        Some(bufs.d.view())
    } else {
        None
    };
    Ok(answer_with_names(
        pol,
        &mut *bufs.g,
        chars,
        dec,
        codes,
        cx,
        book.choosable_names(),
    ))
}

/// Plays one four-seat Commander game with all four seats under `base_pol`,
/// recording every answer into `answers` when `record` is true.
#[inline(never)]
fn play_policy_game(
    bufs: &mut Buffers,
    cmdr: &RealCmdr,
    base_pol: Baseline,
    game: u64,
    turn_cap: u32,
    answers: &mut Vec<u16>,
    record: bool,
) -> Result<GameResult, String> {
    let seed = game_seed(NUMBERED, game);
    if record {
        answers.clear();
    }
    let mut pols: [Baseline; N] = core::array::from_fn(|s| {
        let mut p = base_pol;
        p.reset(seed, s as u8);
        p
    });
    let mut ords = [0u32; N];
    let mut log = ChainLog::new();
    let mut o = start_game(bufs, &mut log, cmdr, seed)?;
    let mut decisions = 0u64;
    let mut stalled = false;
    let mut code_buf = [0u32; 1024];

    loop {
        let dec = match o {
            Outcome::Decision(dec) => dec,
            Outcome::Over => break,
            Outcome::Halt(_) => {
                stalled = true;
                break;
            }
        };
        let turn = EmitStore::regions(&mut *bufs.g).turn_plan.turn_no;
        if turn > turn_cap || decisions >= MAX_DECISIONS {
            stalled = true;
            break;
        }
        let n = list_codes(bufs, &cmdr.book, &dec, &mut code_buf);
        let codes = &code_buf[..n];
        let s = usize::from(dec.answerer);
        let cx = PolCtx {
            seed,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        let ans = policy_call(&mut pols[s], bufs, &cmdr.book, &dec, codes, &cx)?;
        if record {
            answers.push(ans);
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
        o = match apply::<Full, ChainLog, St, StoreRng>(
            &mut bufs.g,
            &mut bufs.d,
            &mut log,
            &mut env,
            dec.tag,
            ans,
        ) {
            Ok(next) => next,
            Err(e) => return Err(format!("apply game {game}: {e:?}")),
        };
        decisions += 1;
    }

    Ok(finish_result(bufs, &log, o, decisions, stalled))
}

/// Plays the same four-seat Commander game using `Replay` of the recorded
/// answers (no policy calls).
#[inline(never)]
fn play_replay_game(
    bufs: &mut Buffers,
    cmdr: &RealCmdr,
    game: u64,
    turn_cap: u32,
    answers: &[u16],
) -> Result<GameResult, String> {
    let seed = game_seed(NUMBERED, game);
    let mut replay = Replay::new(answers);
    let mut ords = [0u32; N];
    let mut log = ChainLog::new();
    let mut o = start_game(bufs, &mut log, cmdr, seed)?;
    let mut decisions = 0u64;
    let mut stalled = false;
    let mut code_buf = [0u32; 1024];

    loop {
        let dec = match o {
            Outcome::Decision(dec) => dec,
            Outcome::Over => break,
            Outcome::Halt(_) => {
                stalled = true;
                break;
            }
        };
        let turn = EmitStore::regions(&mut *bufs.g).turn_plan.turn_no;
        if turn > turn_cap || decisions >= MAX_DECISIONS {
            stalled = true;
            break;
        }
        let n = list_codes(bufs, &cmdr.book, &dec, &mut code_buf);
        let codes = &code_buf[..n];
        let s = usize::from(dec.answerer);
        let cx = PolCtx {
            seed,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        let ans = answer_with_names(
            &mut replay,
            &mut *bufs.g,
            None,
            &dec,
            codes,
            &cx,
            cmdr.book.choosable_names(),
        );
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
        o = match apply::<Full, ChainLog, St, StoreRng>(
            &mut bufs.g,
            &mut bufs.d,
            &mut log,
            &mut env,
            dec.tag,
            ans,
        ) {
            Ok(next) => next,
            Err(e) => return Err(format!("replay apply game {game}: {e:?}")),
        };
        decisions += 1;
    }

    if replay.ran_out() || replay.used() != answers.len() {
        return Err(format!(
            "replay cursor mismatch on game {game}: used {} of {} (ran_out={})",
            replay.used(),
            answers.len(),
            replay.ran_out()
        ));
    }
    Ok(finish_result(bufs, &log, o, decisions, stalled))
}

fn check_match(policy: &str, seed: u64, pol: GameResult, rep: GameResult) -> Result<(), String> {
    if pol.chain_hash != rep.chain_hash
        || pol.decisions != rep.decisions
        || pol.turns != rep.turns
        || pol.winner != rep.winner
    {
        return Err(format!(
            "replay mismatch for policy={policy} seed={seed}: \
             policy(decisions={}, turns={}, winner={}, hash={:016x}) != \
             replay(decisions={}, turns={}, winner={}, hash={:016x})",
            pol.decisions,
            pol.turns,
            pol.winner,
            pol.chain_hash,
            rep.decisions,
            rep.turns,
            rep.winner,
            rep.chain_hash,
        ));
    }
    Ok(())
}

fn new_answers() -> Vec<u16> {
    Vec::with_capacity(MAX_DECISIONS as usize)
}

fn run(args: &Args) -> Result<(), String> {
    let base_pol =
        baseline(&args.policy).ok_or_else(|| format!("unknown baseline {}", args.policy))?;
    let cmdr = real_cmdr::load_fixed().map_err(|e| match e {
        gx_bench::real::Missing::Absent => gx_front::ogram::ABSENT.to_owned(),
        gx_bench::real::Missing::Broken(b) => b,
    })?;
    let mut bufs = Buffers::new();
    let mut answers = new_answers();

    for &seed in &args.seeds {
        let mut pol_res = None;
        let mut rep_res = None;
        match args.mode {
            Mode::Both => {
                for _ in 0..args.repeats {
                    answers.clear();
                    let p = play_policy_game(
                        &mut bufs,
                        &cmdr,
                        base_pol,
                        seed,
                        args.turn_cap,
                        &mut answers,
                        true,
                    )?;
                    let r = play_replay_game(&mut bufs, &cmdr, seed, args.turn_cap, &answers)?;
                    check_match(&args.policy, seed, p, r)?;
                    pol_res = Some(p);
                    rep_res = Some(r);
                }
            }
            Mode::Policy => {
                for _ in 0..args.repeats {
                    answers.clear();
                    let p = play_policy_game(
                        &mut bufs,
                        &cmdr,
                        base_pol,
                        seed,
                        args.turn_cap,
                        &mut answers,
                        false,
                    )?;
                    pol_res = Some(p);
                }
            }
            Mode::Replay => {
                answers.clear();
                let p = play_policy_game(
                    &mut bufs,
                    &cmdr,
                    base_pol,
                    seed,
                    args.turn_cap,
                    &mut answers,
                    true,
                )?;
                pol_res = Some(p);
                for _ in 0..args.repeats {
                    let r = play_replay_game(&mut bufs, &cmdr, seed, args.turn_cap, &answers)?;
                    check_match(&args.policy, seed, p, r)?;
                    rep_res = Some(r);
                }
            }
        }
        let res = pol_res.or(rep_res).ok_or("no game ran")?;
        let replay_match = rep_res.map(|r| r.chain_hash == res.chain_hash);
        let match_json = match replay_match {
            Some(b) => format!("{b}"),
            None => "null".to_owned(),
        };
        println!(
            "{{\"policy\":\"{}\",\"seed\":{},\"turn_cap\":{},\"repeats\":{},\"decisions\":{},\"turns\":{},\"winner\":{},\"stalled\":{},\"events\":{},\"chain_hash\":\"{:016x}\",\"replay_match\":{}}}",
            args.policy,
            seed,
            args.turn_cap,
            args.repeats,
            res.decisions,
            res.turns,
            res.winner,
            res.stalled,
            res.events,
            res.chain_hash,
            match_json,
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&argv).and_then(|a| run(&a)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("policy_cost: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
gx_alloc::install!(root);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_defaults_and_flags() {
        let a = parse_args(&[]).expect("default args");
        assert_eq!(a.policy, "fixed");
        assert_eq!(a.seeds, vec![1]);
        assert_eq!(a.turn_cap, DEFAULT_TURN_CAP);
        assert_eq!(a.mode, Mode::Both);
        assert_eq!(a.repeats, 1);

        let b = parse_args(
            &[
                "--policy",
                "heuristic",
                "--seed",
                "1,2,3",
                "--turn-cap=25",
                "--mode",
                "replay",
                "--repeats",
                "5",
            ]
            .map(str::to_owned),
        )
        .expect("full args");
        assert_eq!(b.policy, "heuristic");
        assert_eq!(b.seeds, vec![1, 2, 3]);
        assert_eq!(b.turn_cap, 25);
        assert_eq!(b.mode, Mode::Replay);
        assert_eq!(b.repeats, 5);
    }

    #[test]
    fn reject_unknown_policy() {
        assert!(parse_args(&["--policy".into(), "bogus".into()]).is_err());
    }

    #[test]
    fn chain_log_matches_gxlog_step_and_restore() {
        let mut cl = ChainLog::new();
        assert_eq!(cl.hash, gxlog::SEED);
        let ev = Event::from_bytes(&[0u8; 16]);
        let m0 = cl.mark();
        cl.append(&ev);
        assert_eq!(cl.tail, 1);
        assert_eq!(cl.hash, gxlog::step(gxlog::SEED, &[0u8; 16]));
        cl.restore(m0).expect("restore");
        assert_eq!(cl.tail, 0);
        assert_eq!(cl.hash, gxlog::SEED);
    }

    #[test]
    fn answers_buffer_reuses_capacity_up_to_decision_cap_without_allocating() {
        let mut answers = new_answers();
        let armed = gx_alloc::check::arm();
        for game in 0..2u16 {
            answers.clear();
            for i in 0..MAX_DECISIONS {
                answers.push((i as u16).wrapping_add(game));
            }
            assert_eq!(answers.len(), MAX_DECISIONS as usize);
        }
        assert_eq!(armed.disarm(), 0);
    }

    #[test]
    fn measured_games_do_not_allocate() {
        let cmdr = match real_cmdr::load_fixed() {
            Ok(c) => c,
            Err(gx_bench::real::Missing::Absent) => {
                println!("policy_cost: SKIP: {}", gx_front::ogram::ABSENT);
                return;
            }
            Err(gx_bench::real::Missing::Broken(b)) => panic!("{b}"),
        };
        let base_pol = baseline("random").expect("random baseline");
        let mut bufs = Buffers::new();
        let mut answers = new_answers();

        let armed_pol = gx_alloc::check::arm();
        let pol = play_policy_game(
            &mut bufs,
            &cmdr,
            base_pol,
            1,
            DEFAULT_TURN_CAP,
            &mut answers,
            true,
        )
        .expect("policy game");
        assert_eq!(armed_pol.disarm(), 0, "play_policy_game allocated");

        let armed_rep = gx_alloc::check::arm();
        let rep =
            play_replay_game(&mut bufs, &cmdr, 1, DEFAULT_TURN_CAP, &answers).expect("replay game");
        assert_eq!(armed_rep.disarm(), 0, "play_replay_game allocated");

        check_match("random", 1, pol, rep).expect("replay match");
    }
}
