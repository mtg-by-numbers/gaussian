//! `gx-bench::policy_cost`: instruction-count benches that separate a policy's
//! `choose` cost from the engine's on one four-seat Commander game.
//!
//! For each baseline `P` (`first`, `random`, `fixed`, `heuristic`), setup
//! plays one four-seat real Commander game at a fixed seed ([`SEED`]) through
//! [`gx_policy::answer_with_names`] over [`Program::choosable_names`],
//! recording every answer. Two rows share that setup:
//!
//! - `policy_<name>@4`: one iteration replays the game from the same starting
//!   snapshot with `P` answering every decision through
//!   [`gx_policy::answer_with_names`].
//! - `policy_<name>_replay@4`: one iteration replays the same game with
//!   [`gx_policy::Replay`] over the recorded answers through
//!   [`gx_policy::answer_with_names`].
//!
//! Both answer with `book.choosable_names()` attached, so a `Choose`
//! (`kind::NAME`) decision decodes to its stable `u32` name id (CR 201.4,
//! 709.4a) exactly as the engine's own driver does.
//!
//! Both rows build the seat view and pending decision on every decision and
//! take the exact same engine transitions, so differencing the two Callgrind
//! counts and dividing by the game's decisions isolates `Policy::choose` (plus
//! `chars::pull` when `Info::needs_chars` is set).
//!
//! Design: [26-policies.md](../../../docs/hld/26-policies.md); module map row
//! in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_blob::StoreCodec;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_policy::{
    Ctx as PolCtx, First, Fixed, Heuristic, Policy, Random, Replay, answer_with_names,
};
use gx_prog::format::FormatId;
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use crate::real::{self, RealBook};
use crate::real_cmdr::{self, RealCmdr};
use crate::suite::{Error, Run};
use crate::transition::n4::{Dv, N, St};

/// Fixed seed matching `real_cmdr_game`.
pub const SEED: u64 = 3;
/// Turn cap matching `real_cmdr_game` (`BENCH_TURNS`).
pub const TURN_CAP: u32 = 40;
/// Hard decision cap to stop any unexpected loop.
const MAX_DECISIONS: u64 = 200_000;
/// Game options: automatic payment so every baseline (`needs_autopay`) runs.
const OPTIONS: Options = Options { autopay: true };

/// Reusable engine buffers kept across iterations so setup allocation never
/// enters the measured body.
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

/// Shared setup for a `(policy_<name>, policy_<name>_replay)` pair.
struct Fixture {
    cmdr: RealCmdr,
    snap_g: Box<St>,
    snap_d: Box<Dv>,
    first: Decision,
    answers: Vec<u16>,
    bufs: Buffers,
}

/// One baseline verified against its `Replay` twin on the same game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairCheck {
    /// Decisions answered by the policy run.
    pub policy_decisions: u64,
    /// Decisions answered by the replay run.
    pub replay_decisions: u64,
    /// End-state blob hash of the policy run.
    pub policy_hash: u128,
    /// End-state blob hash of the replay run.
    pub replay_hash: u128,
    /// Allocations seen during the armed policy run.
    pub policy_allocs: u32,
    /// Allocations seen during the armed replay run.
    pub replay_allocs: u32,
}

fn list_codes(bufs: &mut Buffers, book: &RealBook, dec: &Decision, out: &mut [u32; 1024]) -> usize {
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

fn start_commander(bufs: &mut Buffers, cmdr: &RealCmdr) -> Result<Decision, Error> {
    *bufs.g = St::EMPTY;
    *bufs.d = Dv::ZERO;
    *bufs.x = Scratch::ZERO;
    bufs.g.set_rng(&Xoshiro256::from_seed(SEED));
    let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut bufs.g, &mut bufs.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        commander::start_with(&mut cx, &setup, &cmds, OPTIONS).map_err(Error::of("start"))?;
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
    let o = step::<NoJournal, (), St, StoreRng>(&mut bufs.g, &mut bufs.d, &mut (), &mut env)
        .map_err(Error::of("first step"))?;
    match o {
        Outcome::Decision(d) => Ok(d),
        other => Err(Error::at("first step", other)),
    }
}

/// Single non-inlined policy-call seam shared by both `policy_<name>` and
/// `policy_<name>_replay`. Using `&mut dyn Policy` ensures `SeatView::new`
/// runs on both sides rather than being dead-code-eliminated for `Replay`.
/// Answers through [`gx_policy::answer_with_names`] with
/// [`Program::choosable_names`] attached, as the engine's own driver does, so
/// a `Choose` (`kind::NAME`) decision decodes to its stable `u32` card-name
/// id (CR 201.4, 709.4a) instead of no id at all.
#[inline(never)]
fn ask(
    pol: &mut dyn Policy,
    bufs: &mut Buffers,
    book: &RealBook,
    dec: &Decision,
    codes: &[u32],
    cx: &PolCtx,
) -> Result<u16, Error> {
    let chars = if pol.info().needs_chars {
        gx_view::chars::pull(&*bufs.g, &mut *bufs.d, book, &mut *bufs.x)
            .map_err(Error::of("policy_cost: chars pull"))?;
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

fn apply_decision(
    bufs: &mut Buffers,
    book: &RealBook,
    dec: &Decision,
    ans: u16,
) -> Result<Outcome, Error> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *bufs.x);
    apply::<NoJournal, (), St, StoreRng>(&mut bufs.g, &mut bufs.d, &mut (), &mut env, dec.tag, ans)
        .map_err(Error::of("apply"))
}

pub(crate) fn finish(o: &Outcome, decisions: u64, capped: bool) -> Result<u64, Error> {
    if capped {
        return Err(Error::at("policy_cost: decision cap", decisions));
    }
    match *o {
        Outcome::Over | Outcome::Decision(_) => Ok(decisions),
        Outcome::Halt(k) => Err(Error::at("policy_cost: halt", k)),
    }
}

fn play_loop(
    bufs: &mut Buffers,
    book: &RealBook,
    first: Decision,
    mut pick: impl FnMut(&mut Buffers, &Decision, &[u32], &PolCtx) -> Result<u16, Error>,
) -> Result<u64, Error> {
    let mut ords = [0u32; N];
    let mut code_buf = [0u32; 1024];
    let mut o = Outcome::Decision(first);
    let mut decisions = 0u64;
    let mut capped = false;

    while let Outcome::Decision(dec) = o {
        let turn = EmitStore::regions(&mut *bufs.g).turn_plan.turn_no;
        if turn > TURN_CAP {
            break;
        }
        if decisions >= MAX_DECISIONS {
            capped = true;
            break;
        }
        let n = list_codes(bufs, book, &dec, &mut code_buf);
        let codes = &code_buf[..n];
        let s = usize::from(dec.answerer);
        let cx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        let ans = pick(bufs, &dec, codes, &cx)?;
        o = apply_decision(bufs, book, &dec, ans)?;
        decisions += 1;
    }
    finish(&o, decisions, capped)
}

impl Fixture {
    fn build<P: Policy + Copy>(pol: P, bench_name: &str) -> Result<Option<Self>, Error> {
        let cmdr = match real_cmdr::load_fixed() {
            Ok(c) => c,
            Err(real::Missing::Absent) => {
                eprintln!("{bench_name}: SKIP: {}", gx_front::ogram::ABSENT);
                return Ok(None);
            }
            Err(e) => return Err(Error::at("real cards", e)),
        };
        let mut bufs = Buffers::new();
        let first = start_commander(&mut bufs, &cmdr)?;
        let snap_g = Box::new(*bufs.g);
        let snap_d = Box::new(*bufs.d);
        let mut answers = Vec::with_capacity(2048);
        let mut pols: [P; N] = core::array::from_fn(|s| {
            let mut p = pol;
            p.reset(SEED, s as u8);
            p
        });
        let book = &cmdr.book;
        play_loop(&mut bufs, book, first, |b, dec, codes, cx| {
            let ans = ask(
                &mut pols[usize::from(dec.answerer)],
                b,
                book,
                dec,
                codes,
                cx,
            )?;
            answers.push(ans);
            Ok(ans)
        })?;
        Ok(Some(Self {
            cmdr,
            snap_g,
            snap_d,
            first,
            answers,
            bufs,
        }))
    }

    fn restore(&mut self) {
        *self.bufs.g = *self.snap_g;
        *self.bufs.d = *self.snap_d;
    }

    fn play_policy<P: Policy + Copy>(&mut self, pol: P) -> Result<u64, Error> {
        self.restore();
        let mut pols: [P; N] = core::array::from_fn(|s| {
            let mut p = pol;
            p.reset(SEED, s as u8);
            p
        });
        let book = &self.cmdr.book;
        play_loop(&mut self.bufs, book, self.first, |b, dec, codes, cx| {
            ask(
                &mut pols[usize::from(dec.answerer)],
                b,
                book,
                dec,
                codes,
                cx,
            )
        })
    }

    fn play_replay(&mut self) -> Result<u64, Error> {
        self.restore();
        let mut replay = Replay::new(&self.answers);
        let book = &self.cmdr.book;
        let decisions = play_loop(&mut self.bufs, book, self.first, |b, dec, codes, cx| {
            ask(&mut replay, b, book, dec, codes, cx)
        })?;
        if replay.ran_out() || replay.used() != self.answers.len() {
            return Err(Error::at(
                "policy_cost: replay",
                (replay.used(), self.answers.len(), replay.ran_out()),
            ));
        }
        Ok(decisions)
    }

    fn end_hash(&self, buf: &mut [u8]) -> Result<u128, Error> {
        let end = self.bufs.g.encode(buf).map_err(Error::of("blob encode"))?;
        Ok(gx_blob::codec::hash(&buf[..end]))
    }
}

fn bench_policy<P: Policy + Copy>(pol: P, bench_name: &str, n: u64) -> Result<Run, Error> {
    let Some(mut fx) = Fixture::build(pol, bench_name)? else {
        return Ok(Run::default());
    };
    let armed = gx_alloc::check::arm();
    let mut work = 0u64;
    let mut res = Ok(());
    for _ in 0..n {
        match fx.play_policy(pol) {
            Ok(d) => work += d,
            Err(e) => {
                res = Err(e);
                break;
            }
        }
    }
    let allocs = armed.disarm();
    res?;
    Ok(Run {
        allocs,
        bytes: 0,
        work,
    })
}

fn bench_replay<P: Policy + Copy>(pol: P, bench_name: &str, n: u64) -> Result<Run, Error> {
    let Some(mut fx) = Fixture::build(pol, bench_name)? else {
        return Ok(Run::default());
    };
    let armed = gx_alloc::check::arm();
    let mut work = 0u64;
    let mut res = Ok(());
    for _ in 0..n {
        match fx.play_replay() {
            Ok(d) => work += d,
            Err(e) => {
                res = Err(e);
                break;
            }
        }
    }
    let allocs = armed.disarm();
    res?;
    Ok(Run {
        allocs,
        bytes: 0,
        work,
    })
}

/// Runs one armed policy game and one armed `Replay` game from the same setup
/// and returns both decision counts, end-state blob hashes and allocation
/// counts. `Ok(None)` when the card release is absent.
pub fn verify<P: Policy + Copy>(pol: P) -> Result<Option<PairCheck>, Error> {
    let Some(mut fx) = Fixture::build(pol, "policy_cost")? else {
        return Ok(None);
    };
    let mut blob = vec![0u8; <St as StoreCodec>::BYTES];

    let a1 = gx_alloc::check::arm();
    let r1 = fx.play_policy(pol);
    let policy_allocs = a1.disarm();
    let policy_decisions = r1?;
    let policy_hash = fx.end_hash(&mut blob)?;

    let a2 = gx_alloc::check::arm();
    let r2 = fx.play_replay();
    let replay_allocs = a2.disarm();
    let replay_decisions = r2?;
    let replay_hash = fx.end_hash(&mut blob)?;

    Ok(Some(PairCheck {
        policy_decisions,
        replay_decisions,
        policy_hash,
        replay_hash,
        policy_allocs,
        replay_allocs,
    }))
}

/// `policy_first@4`: one four-seat Commander game with `First` answering.
pub fn policy_first(n: u64) -> Result<Run, Error> {
    bench_policy(First, "policy_first", n)
}

/// `policy_first_replay@4`: the same game with `Replay` of `First`'s answers.
pub fn policy_first_replay(n: u64) -> Result<Run, Error> {
    bench_replay(First, "policy_first_replay", n)
}

/// `policy_random@4`: one four-seat Commander game with `Random` answering.
pub fn policy_random(n: u64) -> Result<Run, Error> {
    bench_policy(Random, "policy_random", n)
}

/// `policy_random_replay@4`: the same game with `Replay` of `Random`'s answers.
pub fn policy_random_replay(n: u64) -> Result<Run, Error> {
    bench_replay(Random, "policy_random_replay", n)
}

/// `policy_fixed@4`: one four-seat Commander game with `Fixed::plain` answering.
pub fn policy_fixed(n: u64) -> Result<Run, Error> {
    bench_policy(Fixed::plain(), "policy_fixed", n)
}

/// `policy_fixed_replay@4`: the same game with `Replay` of `Fixed::plain`'s answers.
pub fn policy_fixed_replay(n: u64) -> Result<Run, Error> {
    bench_replay(Fixed::plain(), "policy_fixed_replay", n)
}

/// `policy_heuristic@4`: one four-seat Commander game with `Heuristic` answering.
pub fn policy_heuristic(n: u64) -> Result<Run, Error> {
    bench_policy(Heuristic::new(), "policy_heuristic", n)
}

/// `policy_heuristic_replay@4`: the same game with `Replay` of `Heuristic`'s answers.
pub fn policy_heuristic_replay(n: u64) -> Result<Run, Error> {
    bench_replay(Heuristic::new(), "policy_heuristic_replay", n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_core::control::{DecisionKind, FrameKind, Topic};

    fn sample_decision() -> Decision {
        Decision {
            seat: 0,
            answerer: 0,
            kind: DecisionKind::Priority,
            topic: Topic::Plain,
            frame: 0,
            count: 1,
            tag: 1,
        }
    }

    #[test]
    fn finish_accepts_over_and_turn_cap_and_rejects_halt_and_decision_cap() {
        assert_eq!(finish(&Outcome::Over, 7, false).unwrap(), 7);
        assert_eq!(
            finish(&Outcome::Decision(sample_decision()), 7, false).unwrap(),
            7
        );

        let halt_err = finish(&Outcome::Halt(FrameKind::Subgame), 7, false)
            .expect_err("Outcome::Halt must fail");
        assert_eq!(halt_err.at, "policy_cost: halt");

        let cap_err = finish(&Outcome::Decision(sample_decision()), 7, true)
            .expect_err("decision cap must fail");
        assert_eq!(cap_err.at, "policy_cost: decision cap");
    }
}
