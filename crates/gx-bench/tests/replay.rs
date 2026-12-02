//! A game replays from its own `Full` log (#371; 03 "Invariants and verify",
//! 12 "Replication"): the seeded walk of `stream_hash`'s `undo_walk`, run
//! under the `Full` journal with a `gx_log::replay::Record` as its log, is
//! rebuilt from its starting blob plus the log alone, and the replayed store
//! is byte-equal to the live one.
//!
//! What can fail here: an `emit` error while replaying, and the final store
//! compare. The row and chain-hash comparisons hold by construction (replay
//! folds the rows it is given and puts back its own rewrites), so they only
//! check the harness; `tests/replay_game.rs` is the real game replayed and
//! compared at every decision, and `tests/replay_branches.rs` the staged
//! branches. This file's walk logs 12 kinds and its wipe adds `TriggerPend`.
//!
//! The record takes every row's staged payload from `emit` (a frame body, a
//! `CeAdd` record and its locked set, a trigger or delayed record and its LKI
//! images, a shuffle order) and every `Chance` result from its row, so a
//! record fed by the game alone has everything its replay consumes.
//!
//! The undo check of `stream_hash` (a chunk rolled back equals its start)
//! cannot see a store write that undo reverses but no logged row explains:
//! the mutation tests here make such a write through `emit`, journalled (so
//! the rollback restores it) but in no logged row, and the replay check
//! fails where the undo check passes.

gx_alloc::install!();

/// Steps one undo-marked chunk of the seeded walk takes (`stream_hash`'s).
const CHUNK: usize = 24;

const SEED: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a over bytes, folded into `h`.
fn fnv(mut h: u64, b: &[u8]) -> u64 {
    for &x in b {
        h ^= u64::from(x);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `f` on a thread with room for two eight-seat stores by value (the
/// record's start and the replay's copy).
fn big<R: Send + 'static>(f: fn() -> R) -> R {
    let _s = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

macro_rules! drive {
    ($m:ident) => {
        mod $m {
            use super::{CHUNK, SEED, fnv};
            use gx_bench::transition::$m::{N, St, World};
            use gx_blob::StoreCodec;
            use gx_core::act::{self, Acted};
            use gx_core::control::FrameKind;
            use gx_core::control::replace as rframe;
            use gx_core::control::{Ctx, trigger};
            use gx_core::control::{Decision, Env, Outcome, StepError, StoreRng, apply, step};
            use gx_log::replay::{Record, ReplayError, ReplayStore, replay_into, verify};
            use gx_state::event::{EmitStore, EventKind as K, Purpose, SourceFlag, keep};
            use gx_state::event::{Event, emit, open_mark, rollback};
            use gx_state::journal::NoJournal;
            use gx_state::journal::{Full, Undo};
            use gx_state::store::ObjRef;
            use gx_state::zone::{self, Cause, Pos, pack_dest};
            use gx_view::derive::PullCx;
            use gx_view::repl_index::stub as rstub;
            use gx_view::trig_index::stub as tstub;

            type Rec = Record<St>;

            fn apply_full(
                w: &mut World,
                rec: &mut Rec,
                d: &Decision,
                i: u16,
            ) -> Result<Outcome, StepError> {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                apply::<Full, Rec, St, StoreRng>(&mut w.g, &mut w.d, rec, &mut env, d.tag, i)
            }

            fn step_full(w: &mut World, rec: &mut Rec) -> Result<Outcome, StepError> {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                step::<Full, Rec, St, StoreRng>(&mut w.g, &mut w.d, rec, &mut env)
            }

            /// A store write no logged row explains, made through `emit`
            /// (so it is journalled and a rollback reverses it) with no log.
            fn unlogged_write(w: &mut World) {
                let ev = Event::gain_life(0, 0, 1, ObjRef::NONE.to_u32());
                emit::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), &ev, &[])
                    .expect("unlogged write");
            }

            /// The live game and its record after the seeded walk.
            pub struct Run {
                /// The live game.
                pub w: World,
                /// The record the game fed as its `Full` log.
                pub rec: Box<Rec>,
                /// Chunks the walk ran.
                pub chunks: u32,
            }

            fn blob(w: &World, buf: &mut [u8]) -> u64 {
                let n = w.g.encode(buf).expect("encode");
                fnv(SEED, &buf[..n])
            }

            /// `stream_hash`'s `undo_walk` under the `Full` journal with a
            /// `Record` as the log: each chunk is probed under an undo mark
            /// and rolled back (the store must equal the chunk's start, which
            /// rolls the record back too), then run again for real. With
            /// `tamper`, every answer's apply is followed by [`unlogged_write`],
            /// in the probe and in the real run alike. The record starts
            /// from the start's blob, decoded into a fresh store.
            pub fn walk(chunks: u32, seed: u32, tamper: bool) -> Run {
                let (mut w, mut d) = World::started().expect("start");
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let n = w.g.encode(&mut buf).expect("encode");
                let mut start = Box::new(St::EMPTY);
                start.decode(&buf[..n]).expect("decode");
                assert!(
                    *start == *w.g,
                    "the starting blob decodes to the live start"
                );
                let mut rec = Box::new(Record::new(*start));
                let mut keeps = [Event::ZERO; 4];
                let (mut s, mut ran) = (seed, 0);
                let armed = gx_alloc::check::arm();
                for c in 0..chunks {
                    ran = c + 1;
                    let at_start = blob(&w, &mut buf);
                    let m = open_mark::<Full, Rec, St>(&mut *w.g, &*rec).expect("mark");
                    let mut ans = [0u16; CHUNK];
                    let mut at = d;
                    let mut n = 0;
                    for a in &mut ans {
                        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        *a = ((s >> 16) % u32::from(at.count.max(1))) as u16;
                        n += 1;
                        let o = apply_full(&mut w, &mut rec, &at, *a).expect("probe");
                        if tamper {
                            unlogged_write(&mut w);
                        }
                        match o {
                            Outcome::Decision(next) => at = next,
                            _ => break,
                        }
                    }
                    rollback::<Full, Rec, St>(&mut w.g, &mut w.d, &mut *rec, m, &mut keeps, &[])
                        .expect("rollback");
                    assert_eq!(
                        blob(&w, &mut buf),
                        at_start,
                        "chunk {c}: the rolled-back store is not the chunk's start"
                    );
                    match step_full(&mut w, &mut rec).expect("re-pose") {
                        Outcome::Decision(first) => d = first,
                        _ => break,
                    }
                    for a in ans.iter().take(n) {
                        let o = apply_full(&mut w, &mut rec, &d, *a).expect("advance");
                        if tamper {
                            unlogged_write(&mut w);
                        }
                        match o {
                            Outcome::Decision(next) => d = next,
                            _ => break,
                        }
                    }
                }
                assert_eq!(armed.disarm(), 0, "the logged walk allocates nothing");
                Run {
                    w,
                    rec,
                    chunks: ran,
                }
            }

            /// `stream_hash`'s wipe (`trigger_wipe`'s board: ten creatures a
            /// seat, `watchers` of them watching their own death, destroyed
            /// at once) under `Full` with a `Record`, its triggers placed
            /// with answers `asked % count`. The record starts after the
            /// board is built, from the board's decoded blob.
            pub fn wipe(watchers: usize) -> Run {
                let mut w = World::blank(N as u8, 1).expect("blank");
                let mut ev = [Event::ZERO; 10 * N];
                let mut at = ev.iter_mut();
                for seat in 0..N as u8 {
                    for k in 0..10 {
                        let card = if k < watchers {
                            tstub::OWN_DEATH_WATCH
                        } else {
                            tstub::VANILLA
                        };
                        let o = w.create(seat, card).expect("create");
                        let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
                        if let Some(e) = at.next() {
                            *e = Event::zone_move(0, o.to_u32(), to, Cause::Destroy);
                        }
                    }
                }
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let n = w.g.encode(&mut buf).expect("encode");
                let mut start = Box::new(St::EMPTY);
                start.decode(&buf[..n]).expect("decode");
                assert!(*start == *w.g, "the starting blob decodes to the board");
                let mut rec = Box::new(Record::new(*start));
                let armed = gx_alloc::check::arm();
                {
                    let mut pcx = PullCx::new(&w.book, &mut *w.x);
                    act::act::<Full, Rec, St>(
                        &mut w.g,
                        &mut w.d,
                        &mut *rec,
                        &mut pcx,
                        &ev,
                        &[],
                        &[],
                    )
                    .expect("wipe");
                }
                {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                    let mut cx = Ctx::<Full, Rec, St, StoreRng>::new(
                        &mut w.g, &mut w.d, &mut *rec, &mut env,
                    );
                    trigger::hook(&mut cx).expect("hook");
                }
                let mut asked = 0u64;
                let mut o = step_full(&mut w, &mut rec);
                while let Ok(Outcome::Decision(d)) = o {
                    let i = (asked % u64::from(d.count.max(1))) as u16;
                    o = apply_full(&mut w, &mut rec, &d, i);
                    asked += 1;
                }
                assert!(matches!(o, Err(StepError::NoGame)), "placed: {o:?}");
                assert_eq!(armed.disarm(), 0, "the logged wipe allocates nothing");
                Run {
                    w,
                    rec,
                    chunks: asked as u32,
                }
            }

            /// A record of `w` from its decoded blob, `w` first given
            /// `batch_next` = `from`.
            fn record_from(w: &mut World, from: u16) -> Box<Rec> {
                w.g.header.batch_next = from;
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let n = w.g.encode(&mut buf).expect("encode");
                let mut start = Box::new(St::EMPTY);
                start.decode(&buf[..n]).expect("decode");
                assert!(*start == *w.g, "the starting blob decodes to the board");
                Box::new(Record::new(*start))
            }

            /// #486: every path whose batch id replay once guessed, each
            /// followed by `verify`, from a store whose `batch_next` is
            /// 0x8001 (a batch-0 row there made the old guess take 32,768
            /// ids): a reflexive `TriggerPend` (CR 603.12), a state
            /// trigger's (603.8), a `DropTurn` (500.11), a zero-pip
            /// `mana::pay` (601.2h) and, with `kept`, a kept `Chance`
            /// re-emitted by a rollback (734.1). The board's program is
            /// faceless (no card is a creature), so "when you control no
            /// creatures" holds. Returns the step that failed, if any.
            pub fn batch_paths(kept: bool) -> Result<u32, (&'static str, ReplayError)> {
                let mut w = World::blank(N as u8, 0).expect("blank");
                let prog = super::Faceless;
                let slot = 0u32;
                let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                let create = Event::zone_move(0, slot, to, Cause::Create)
                    .with_b(u32::from(tstub::NO_CREATURES));
                {
                    let mut pcx = PullCx::new(&prog, &mut *w.x);
                    act::act::<NoJournal, (), St>(
                        &mut w.g,
                        &mut w.d,
                        &mut (),
                        &mut pcx,
                        &[create],
                        &[],
                        &[],
                    )
                    .expect("create");
                }
                let src = ObjRef {
                    slot: 0,
                    incarnation: w.g.slots[0].incarnation,
                };
                let mut rec = record_from(&mut w, 0x8001);
                let mut steps = 0u32;
                let mut ok = |w: &World, rec: &Rec, at: &'static str| {
                    steps += 1;
                    verify(rec, &w.g).map(|_| ()).map_err(|e| (at, e))
                };
                let full = |w: &mut World,
                            rec: &mut Rec,
                            f: &dyn Fn(
                    &mut Ctx<'_, '_, Full, Rec, St, StoreRng>,
                ) -> Result<(), StepError>| {
                    let mut chance = StoreRng;
                    let mut env = Env::new(&mut chance, &prog, &mut *w.x);
                    let mut cx =
                        Ctx::<Full, Rec, St, StoreRng>::new(&mut w.g, &mut w.d, rec, &mut env);
                    f(&mut cx)
                };
                let (g, d) = (&mut w.g, &mut w.d);
                gx_core::trigger::reflexive::<Full, Rec, St>(g, d, &mut *rec, src.to_u32(), 0, 0)
                    .expect("reflexive");
                ok(&w, &rec, "reflexive")?;
                let pended = {
                    let mut pcx = PullCx::new(&prog, &mut *w.x);
                    let (g, d) = (&mut w.g, &mut w.d);
                    gx_core::trigger::check_state::<Full, Rec, St>(g, d, &mut *rec, &mut pcx)
                        .expect("state trigger")
                };
                assert!(pended > 0, "the state trigger pends");
                ok(&w, &rec, "state trigger")?;
                full(&mut w, &mut rec, &|cx| {
                    let b = cx.batch()?;
                    cx.emit_with(&Event::new(K::AddTurn, b).with_seat(1), &[])?;
                    Ok(())
                })
                .expect("extra turn");
                ok(&w, &rec, "extra turn")?;
                full(&mut w, &mut rec, &|cx| {
                    gx_core::control::turn::drop_extra(cx, 1)
                })
                .expect("drop turn");
                ok(&w, &rec, "drop turn")?;
                full(&mut w, &mut rec, &|cx| {
                    let paid = gx_core::mana::pay(cx, 0, &[0; 8], 0)?;
                    assert!(paid, "a cost with no pip is paid");
                    Ok(())
                })
                .expect("zero-pip pay");
                ok(&w, &rec, "zero-pip pay")?;
                if !kept {
                    return Ok(steps);
                }
                let m = open_mark::<Full, Rec, St>(&mut *w.g, &*rec).expect("mark");
                let b = gx_state::event::next_batch(&mut *w.g).expect("batch");
                let coin = Event::chance(b, Purpose::Coin, 2, 1, SourceFlag::Tape);
                emit::<Full, Rec, St>(&mut *w.g, &mut *w.d, &mut *rec, &coin, &[]).expect("coin");
                assert_eq!(keep(&mut *w.g, &[coin], &[]), Ok(true));
                let mut keeps = [Event::ZERO; 1];
                let n =
                    rollback::<Full, Rec, St>(&mut w.g, &mut w.d, &mut *rec, m, &mut keeps, &[])
                        .expect("rollback");
                assert_eq!(n, 1, "the kept coin is re-emitted");
                ok(&w, &rec, "kept row")?;
                Ok(steps)
            }

            /// #486 (c): a token creation waits on an optional "exile it
            /// instead" (CR 614.1a, 616.1), and the answer drops its only
            /// row (a token in exile is never made, 704.5d): the batch took
            /// its id when it waited, and no row of it is left. Verified
            /// after the answer and after a later batch.
            pub fn dropped_replace() -> Result<u32, (&'static str, ReplayError)> {
                let mut w = World::blank(N as u8, 0).expect("blank");
                w.with::<NoJournal, _>(|cx| cx.push(FrameKind::Melee, 0, &[]))
                    .expect("base frame");
                w.create(0, rstub::MAY_EXILE_ENTERING).expect("create");
                let mut rec = record_from(&mut w, 0x8001);
                let slot = {
                    let r = EmitStore::regions(&mut *w.g);
                    (0..r.slots.len())
                        .find(|&i| zone::bit(r.free, i))
                        .expect("free slot")
                };
                let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                let token = Event::zone_move(0, slot as u32, to, Cause::Create)
                    .with_b(7)
                    .with_flags(1);
                let acted = |w: &mut World, rec: &mut Rec, ev: Event| {
                    let mut pcx = PullCx::new(&w.book, &mut *w.x);
                    act::act::<Full, Rec, St>(&mut w.g, &mut w.d, rec, &mut pcx, &[ev], &[], &[])
                        .expect("act")
                };
                let a = acted(&mut w, &mut rec, token);
                assert!(
                    matches!(a, Acted::Suspended { .. }),
                    "the creation waits: {a:?}"
                );
                let f = w
                    .with::<NoJournal, _>(|cx| cx.top())
                    .expect("the Replace frame");
                let m = rframe::choices(&mut *w.g, f);
                let e = gx_view::repl_index::first(&m).expect("a choice");
                let done = {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                    rframe::answer::<Full, Rec, St, StoreRng>(
                        &mut w.g, &mut w.d, &mut *rec, &mut env, e as u16,
                    )
                    .expect("answer")
                };
                assert!(
                    matches!(done, Acted::Done { emitted: 0, .. }),
                    "the exile drops the token's row: {done:?}"
                );
                verify(&rec, &w.g).map_err(|e| ("answer", e))?;
                acted(
                    &mut w,
                    &mut rec,
                    Event::gain_life(0, 0, 1, ObjRef::NONE.to_u32()),
                );
                verify(&rec, &w.g).map_err(|e| ("later batch", e))?;
                Ok(2)
            }

            /// #487: a cast answered under an outer `Full` mark opens its
            /// own mark (`cast::begin`, CR 601.2a), so `apply`'s guard is
            /// undone back to the outer mark's tail and the answer runs
            /// again. The action is pushed at its commit; a mark taken at
            /// the tail after it and rolled back keeps it, the outer mark's
            /// rollback drops it with its rows, and the record replays to
            /// the live store. Returns the actions after each rollback.
            pub fn cast_under_mark() -> (Vec<u32>, Vec<u32>, Result<u32, ReplayError>) {
                let (mut w, d) = World::at_cast().expect("at cast");
                let mut rec = record_from(&mut w, 0x8001);
                let outer = open_mark::<Full, Rec, St>(&mut *w.g, &*rec).expect("outer");
                let cast = (1..d.count)
                    .find(|&i| {
                        let o = apply_full(&mut w, &mut rec, &d, i);
                        let marks = EmitStore::regions(&mut *w.g).mb.open_marks();
                        o.is_ok() && marks == 2
                    })
                    .expect("a cast opens its own mark under the outer one");
                rec.push_action(u32::from(cast)).expect("action");
                let at = open_mark::<Full, Rec, St>(&mut *w.g, &*rec).expect("mark at the tail");
                rollback::<Full, Rec, St>(&mut w.g, &mut w.d, &mut *rec, at, &mut [], &[])
                    .expect("rollback at the tail");
                let kept = rec.actions().to_vec();
                rollback::<Full, Rec, St>(&mut w.g, &mut w.d, &mut *rec, outer, &mut [], &[])
                    .expect("rollback the outer mark");
                let dropped = rec.actions().to_vec();
                (kept, dropped, verify(&rec, &w.g).map(|r| r.events))
            }

            /// Replays `run`'s record from its start and verifies it. What
            /// can fail is `verify`'s store compare and an `emit` error; the
            /// row and hash comparisons below hold by construction (replay
            /// puts back its own rewrites and hashes the rows it was given),
            /// so they check the harness, not the game.
            pub fn check(run: &Run) -> Result<u32, ReplayError> {
                let mut i = 0u64;
                let mut rows_differ = None;
                // One replay into caller-owned buffers (#488: no store copy on
                // the stack); the log and store checks read its result.
                let mut st = Box::new(St::EMPTY);
                let mut dv = Box::new(gx_bench::transition::$m::Dv::ZERO);
                let f = replay_into(&run.rec, &mut st, &mut dv, |ev: &Event| {
                    if rows_differ.is_none() && run.rec.log.event(i) != Some(*ev) {
                        rows_differ = Some(i);
                    }
                    i += 1;
                })?;
                assert_eq!(rows_differ, None, "harness: replayed rows are the rows");
                assert_eq!(
                    i,
                    run.rec.log.len(),
                    "harness: the replay logged as many rows as the game"
                );
                // `verify_into`'s checks over this one replay: the refolded
                // hash is the log's, and the store is the game's, generator
                // state aside.
                if f.hash != run.rec.log.hash() {
                    return Err(ReplayError::Hash {
                        recorded: run.rec.log.hash(),
                        replayed: f.hash,
                    });
                }
                let replayed = EmitStore::regions(&mut *st).header.rng;
                EmitStore::regions(&mut *st).header.rng = run.w.g.generator();
                let same = *st == *run.w.g;
                EmitStore::regions(&mut *st).header.rng = replayed;
                if !same {
                    return Err(ReplayError::Store);
                }
                Ok(f.events)
            }
        }
    };
}

drive!(n4);
drive!(n8);

/// A program whose every card is faceless: no card is a creature, so a
/// state trigger's "you control no creatures" holds (CR 603.8).
struct Faceless;

impl gx_view::ce::part::Program for Faceless {
    fn face(&self, _card: u16, _face: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<gx_view::ce::part::Part> {
        None
    }
}

/// The seeds of `stream_hash`'s seeded walk.
const SEED4: u32 = 0x5eed;
const SEED8: u32 = 0xfeed;

/// What a walk's log holds: (rows, `Rng` shuffles, frame pushes with a body,
/// pending triggers).
fn census(rows: impl Iterator<Item = gx_state::event::Event>) -> [u32; 4] {
    use gx_state::event::{EventKind as K, SourceFlag, emit::NO_BODY};
    let mut n = [0u32; 4];
    for ev in rows {
        n[0] += 1;
        match ev.event_kind() {
            Some(K::Shuffle) if ev.flags() == SourceFlag::Rng as u8 => n[1] += 1,
            Some(K::FramePush) if ev.a != NO_BODY => n[2] += 1,
            Some(K::TriggerPend) => n[3] += 1,
            _ => {}
        }
    }
    n
}

/// [`census`] of a log's rows.
fn logged(log: &gx_log::log::FullRing) -> [u32; 4] {
    census((0..log.len()).filter_map(|i| log.event(i)))
}

macro_rules! replays {
    ($name:ident, $m:ident, $seed:expr) => {
        #[test]
        fn $name() {
            let (r, chunks, kinds) = big(|| {
                let run = $m::walk(40, $seed, false);
                let kinds = logged(&run.rec.log);
                ($m::check(&run), run.chunks, kinds)
            });
            let events = r.expect("the walk replays from its log");
            assert_eq!(chunks, 40, "the walk ran every chunk");
            assert_eq!(
                u64::from(events),
                u64::from(kinds[0]),
                "harness: every row was applied"
            );
            // The payloads the seam carries are on the path: an `Rng`
            // shuffle's order and frame bodies (pending triggers too, when
            // the walk makes any; `trigger_wipe` covers them below).
            assert!(
                kinds[1] > 0 && kinds[2] > 0,
                "rows, shuffles, bodies, triggers: {kinds:?}"
            );
        }
    };
}

replays!(a_seeded_walk_replays_from_its_log_n4, n4, SEED4);
replays!(a_seeded_walk_replays_from_its_log_n8, n8, SEED8);

/// A wipe's death triggers replay: each `TriggerPend` row's staged record
/// and LKI images reach the record through the seam.
#[test]
fn a_wipe_replays_its_triggers_from_its_log() {
    let (r4, k4, r8, k8) = big(|| {
        let (a, b) = (n4::wipe(4), n8::wipe(4));
        (
            n4::check(&a),
            logged(&a.rec.log),
            n8::check(&b),
            logged(&b.rec.log),
        )
    });
    for (r, k) in [(r4, k4), (r8, k8)] {
        assert_eq!(r.expect("the wipe replays from its log"), k[0]);
        assert!(k[3] > 0, "rows, shuffles, bodies, triggers: {k:?}");
    }
}

/// #486: replay takes exactly the batch ids the rows name, from a store
/// whose `batch_next` is 0x8001, on every path that once took an id no row
/// named or named one no `next_batch` took (red before: the batch-0 rows
/// made replay take 32,768 ids, the zero-pip pay left it one behind).
#[test]
fn every_batch_path_replays_at_every_step() {
    let (r4, r8) = big(|| (n4::batch_paths(false), n8::batch_paths(false)));
    for r in [r4, r8] {
        assert_eq!(r, Ok(5), "every step verifies");
    }
}

/// #486 (b): a kept row re-emitted by a rollback (CR 734.1) takes a fresh
/// id (the rollback gave its old one back), so replay takes the id the row
/// names (red before: the row carried the old id with no `next_batch`, and
/// replay took one live play did not).
#[test]
fn a_kept_row_replays() {
    let (r4, r8) = big(|| (n4::batch_paths(true), n8::batch_paths(true)));
    for r in [r4, r8] {
        assert_eq!(r, Ok(6), "every step verifies");
    }
}

/// #486 (c): a `Replace` batch whose only row is dropped after its choice
/// names the id it took in an `EmptyBatch` row, and the record verifies
/// after the answer and after the next batch (red before: replay ended one
/// id behind the live game).
#[test]
fn a_replace_batch_dropped_whole_replays() {
    let (r4, r8) = big(|| (n4::dropped_replace(), n8::dropped_replace()));
    for r in [r4, r8] {
        assert_eq!(r, Ok(2), "every step verifies");
    }
}

/// #487: a committed action survives a rollback to a mark taken after it,
/// and goes with a rollback to the mark before it; the record replays.
#[test]
fn a_cast_under_an_outer_mark_keeps_its_action() {
    let (r4, r8) = big(|| (n4::cast_under_mark(), n8::cast_under_mark()));
    for (kept, dropped, r) in [r4, r8] {
        assert_eq!(kept.len(), 1, "the committed cast keeps its action");
        assert!(dropped.is_empty(), "the outer rollback drops it");
        assert!(r.is_ok(), "the record replays: {r:?}");
    }
}

/// The gap the undo check admits: every chunk still rolls back to its start
/// (the walk asserts it), yet the replay finds a store the log does not
/// explain.
#[test]
fn a_write_undo_reverses_fails_the_replay_n4() {
    let r = big(|| n4::check(&n4::walk(4, SEED4, true)));
    assert!(
        matches!(r, Err(gx_log::replay::ReplayError::Store)),
        "{r:?}"
    );
}

#[test]
fn a_write_undo_reverses_fails_the_replay_n8() {
    let r = big(|| n8::check(&n8::walk(4, SEED8, true)));
    assert!(
        matches!(r, Err(gx_log::replay::ReplayError::Store)),
        "{r:?}"
    );
}
