//! Four-seat Commander games of real cards replay from their `Full` log
//! (CR 903, 104; 03 "Invariants and verify", 12 "Replication"). Four seats
//! start at Commander life (CR 903.7) with each seat's commander in the
//! command zone (CR 903.6) and a `gx_log::replay::Record` as the `Full` log.
//! At every Nth decision whose store holds no open undo mark (#437), and once
//! at the end if none is open, the record is replayed from its decoded start
//! blob (or last verified checkpoint) and compared byte-for-byte with the live
//! store. Once the current window reaches half the ring or buffer capacity on
//! an unmarked decision, the record is verified and checkpointed
//! (`Record::checkpoint`, #439) so games longer than `RING_ROWS` replay
//! without wrapping.
//!
//! Prints counts only (never card names); skips with a SKIP line when the
//! card release is absent.

gx_alloc::install!();

use std::path::{Path, PathBuf};

use gx_bench::real::{Missing, Real};
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Section};
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_bench::transition::n4::{Dv, N, St};
use gx_blob::StoreCodec;
use gx_core::control::commander;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id as stepid;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_log::log::RING_ROWS;
use gx_log::replay::{BODY_WORDS, Record, ReplayError, TAPE_WORDS, verify};
use gx_state::event::EmitStore;
use gx_state::journal::{Full, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;

type Rec = Record<St>;

/// Turns a game may take before the test calls it stuck.
const TURNS: u32 = 240;
/// Replay-verify cadence on unmarked decisions.
const VERIFY_EVERY: u32 = 16;
/// Checkpoint a record on an unmarked decision once its window reaches half
/// capacity, leaving headroom for any open mark before the ring wraps or the
/// staged/tape buffers fill (03 "`Full` journal ring", #439).
const CHECKPOINT_ROWS: u64 = (RING_ROWS / 2) as u64;
const CHECKPOINT_BODIES: usize = BODY_WORDS / 2;
const CHECKPOINT_TAPE: usize = TAPE_WORDS / 2;
/// The four M1 deck list stems (numbers only, never names).
const M1_LISTS: [&str; 4] = ["001", "002", "004", "005"];
const M1_SEEDS: [u64; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `f` on a thread with room for several four-seat stores by value.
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

fn skip() {
    println!("replay_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
}

/// The Commander game with its `Full` replay record.
struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    real: Real,
    rec: Box<Rec>,
    land_turn: [u32; N],
    turn: u32,
    active: u8,
}

impl Game {
    /// Four Commander decks seated at Commander starting life (CR 903.7)
    /// with each seat's commander in the command zone (CR 903.6), stepped to
    /// the first decision. The record starts from the decoded start blob.
    fn start(real: Real, commanders: [u16; 4], seed: u64) -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
        let n = g.encode(&mut buf).expect("encode");
        let mut from_blob = Box::new(St::EMPTY);
        from_blob.decode(&buf[..n]).expect("decode");
        assert!(*from_blob == *g, "the start blob decodes to the start");
        let rec = Box::new(Record::new(*from_blob));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            real,
            rec,
            land_turn: [u32::MAX; N],
            turn: 0,
            active: u8::MAX,
        };
        let libs: [Vec<u16>; N] = core::array::from_fn(|i| w.real.decks[i % 4].clone());
        let decks: [&[u16]; N] = core::array::from_fn(|i| libs[i].as_slice());
        let cmdrs: [Option<u16>; N] = core::array::from_fn(|i| Some(commanders[i % 4]));
        let lists: [&[u16]; N] = core::array::from_fn(|i| cmdrs[i].as_slice());
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &w.real.book, &mut *w.x);
            let mut cx =
                Ctx::<Full, Rec, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.rec, &mut env);
            let life = commander::starting_life(0, N).unwrap_or(20);
            let setup = Setup {
                decks: &decks,
                life,
                format: 0,
            };
            commander::start_with(&mut cx, &setup, &lists, game::Options::DEFAULT).expect("start");
        }
        let o = w.step();
        let Outcome::Decision(d) = o else {
            panic!("the first step poses a decision: {o:?}")
        };
        (w, d)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        step::<Full, Rec, St, StoreRng>(&mut self.g, &mut self.d, &mut self.rec, &mut env)
            .expect("step")
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        apply::<Full, Rec, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.rec,
            &mut env,
            d.tag,
            i,
        )
        .expect("apply")
    }

    fn cursor(&mut self) -> u8 {
        EmitStore::regions(&mut *self.g).turn_plan.cursor
    }

    fn turns(&mut self) -> u32 {
        EmitStore::regions(&mut *self.g).turn_plan.turn_no
    }

    /// Open undo marks in the live store.
    fn open_marks(&mut self) -> usize {
        EmitStore::regions(&mut *self.g).mb.open_marks()
    }

    fn list(&mut self, d: &Decision, out: &mut [u32; 512]) -> usize {
        if let Some(codes) = legal::posed(&*self.x, &*self.g, d)
            && let Some(dst) = out.get_mut(..codes.len())
        {
            dst.copy_from_slice(codes);
            return codes.len();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else { return 0 };
        let n = (u32::from(d.count) as usize).min(out.len());
        let mut sink = legal::Sink::all(&mut out[..n]);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        n
    }

    fn owner_of(&mut self, slot: u32) -> u8 {
        let r = EmitStore::regions(&mut *self.g);
        r.slots.get(slot as usize).map_or(u8::MAX, |s| s.owner())
    }

    fn stack_empty(&mut self) -> bool {
        let r = EmitStore::regions(&mut *self.g);
        zone::segment(r.order, r.zones, r.index, zone::stack(N)).is_empty()
    }

    /// `replay_game`'s fixed policy: keep, one land at the first precombat
    /// main, cast the first castable spell at the postcombat main with an
    /// empty stack, pay in listed order, target an opponent, attack with
    /// everything, block nothing.
    fn choose(&mut self, d: &Decision) -> u16 {
        let mut codes = [0u32; 512];
        let n = self.list(d, &mut codes);
        let codes = &codes[..n];
        let find = |c: u8| codes.iter().position(|&x| class_of(x) == c);
        let at = |i: Option<usize>| i.map_or(0, |i| i as u16);
        match d.kind {
            DecisionKind::Mulligan => at(find(class::KEEP)),
            DecisionKind::Priority => self.choose_priority(d, &find, &at),
            DecisionKind::DeclareAttackers => match find(class::ATTACK) {
                Some(i) => i as u16,
                None => at(find(class::DONE)),
            },
            DecisionKind::DeclareBlockers => at(find(class::DONE)),
            DecisionKind::Choose => self.choose_other(d, codes, &find, &at),
            DecisionKind::TriggerOrder => 0,
        }
    }

    fn choose_priority(
        &mut self,
        d: &Decision,
        find: &impl Fn(u8) -> Option<usize>,
        at: &impl Fn(Option<usize>) -> u16,
    ) -> u16 {
        let active = self.g.header.seat_fields[2];
        let empty = self.stack_empty();
        let c = self.cursor();
        if d.seat == active
            && empty
            && c == stepid::MAIN1
            && self.land_turn[usize::from(d.seat)] != self.turn
        {
            self.land_turn[usize::from(d.seat)] = self.turn;
            at(find(class::SPECIAL))
        } else if d.seat == active && empty && c == stepid::MAIN2 {
            at(find(class::CAST))
        } else {
            0
        }
    }

    fn choose_other(
        &mut self,
        d: &Decision,
        codes: &[u32],
        find: &impl Fn(u8) -> Option<usize>,
        at: &impl Fn(Option<usize>) -> u16,
    ) -> u16 {
        if let Some(i) = find(class::DONE) {
            return i as u16;
        }
        let slots = &EmitStore::regions(&mut *self.g).slots;
        if let Some(i) = (self.real.book.answer_past_mana(slots, d.topic, codes))
            .or_else(|| find(class::MANA))
        {
            return i as u16;
        }
        let seat = d.seat;
        let opp_seat = codes.iter().position(|&x| {
            class_of(x) == class::CHOOSE && arg_of(x) < 16 && arg_of(x) != u32::from(seat)
        });
        let opp_obj = || {
            codes.iter().position(|&x| {
                class_of(x) == class::CHOOSE && arg_of(x) >= 16 && {
                    let o = arg_of(x) - 16;
                    o < 0xffff && self.owner_of(o) != seat
                }
            })
        };
        at(opp_seat.or_else(opp_obj))
    }

    /// One policy step: answers `d`, returns the next outcome.
    fn play(&mut self, d: &Decision) -> Outcome {
        let active = self.g.header.seat_fields[2];
        if active != self.active {
            self.active = active;
            self.turn += 1;
        }
        let i = self.choose(d);
        self.apply(d, i)
    }

    /// Replays the record and compares it with the live store.
    fn verify(&self) -> Result<u32, ReplayError> {
        verify(&self.rec, &self.g).map(|r| r.events)
    }
}

/// What a checked Commander game did.
struct Checked {
    decisions: u32,
    verified: u32,
    marked: u32,
    checkpoints: u32,
    turns: u32,
    rows: u64,
}

fn needs_checkpoint(rec: &Rec, base_tail: u64) -> bool {
    rec.log.len().saturating_sub(base_tail) >= CHECKPOINT_ROWS
        || rec.bodies().len() >= CHECKPOINT_BODIES
        || rec.tape().len() >= CHECKPOINT_TAPE
}

fn from_cmdr(c: RealCmdr) -> (Real, [u16; 4]) {
    let colours: [u8; 4] = core::array::from_fn(|k| {
        c.facts
            .get(usize::from(c.commanders[k]))
            .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
    });
    let real = Real {
        lowerable: c.book.len(),
        book: c.book,
        decks: c.decks,
        names: c.names,
        colours,
        spells: [real_cmdr::SPELLS; 4],
        facts: c.facts,
    };
    (real, c.commanders)
}

fn from_linked(l: link::Linked) -> (Real, [u16; 4]) {
    let libraries: [Vec<u16>; 4] =
        core::array::from_fn(|k| l.decks.get(k).cloned().unwrap_or_default());
    let commanders: [u16; 4] = core::array::from_fn(|k| {
        let list = l
            .commanders
            .get(k)
            .unwrap_or_else(|| panic!("deck {k}: missing commander list"));
        assert_eq!(
            list.len(),
            1,
            "deck {k}: expected 1 commander, found {}",
            list.len()
        );
        list[0]
    });
    let colours: [u8; 4] = core::array::from_fn(|k| {
        l.facts
            .get(usize::from(commanders[k]))
            .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
    });
    let real = Real {
        lowerable: l.book.len(),
        book: l.book,
        decks: libraries,
        names: l.names,
        colours,
        spells: [real_cmdr::SPELLS; 4],
        facts: l.facts,
    };
    (real, commanders)
}

fn play_game(
    real: Real,
    commanders: [u16; 4],
    seed: u64,
    verify_every: Option<u32>,
) -> (Game, Checked) {
    let (mut g, mut d) = Game::start(real, commanders, seed);
    let mut c = Checked {
        decisions: 0,
        verified: 0,
        marked: 0,
        checkpoints: 0,
        turns: 0,
        rows: 0,
    };
    let mut unmarked = 0u32;
    let mut base_tail = 0u64;
    loop {
        let t = g.turns();
        assert!(
            t < TURNS,
            "seed {seed}: game reached {t} turns without ending (decisions={})",
            c.decisions
        );
        c.decisions += 1;
        if g.open_marks() == 0 {
            unmarked += 1;
            let checkpoint = needs_checkpoint(&g.rec, base_tail);
            if let Some(cadence) = verify_every
                && (unmarked.is_multiple_of(cadence) || checkpoint)
            {
                let r = g.verify();
                assert!(
                    r.is_ok(),
                    "seed {seed} decision {} ({:?}, topic {:?}): replay differs from live store: {r:?}",
                    c.decisions,
                    d.kind,
                    d.topic
                );
                c.verified += 1;
            }
            if checkpoint {
                let r = g.rec.checkpoint();
                assert!(
                    r.is_ok(),
                    "seed {seed} decision {} ({:?}, topic {:?}): checkpoint failed: {r:?}",
                    c.decisions,
                    d.kind,
                    d.topic
                );
                base_tail = g.rec.log.len();
                c.checkpoints += 1;
            }
        } else {
            c.marked += 1;
        }
        let before = g.rec.log.len();
        match g.play(&d) {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
        assert!(g.rec.log.len() >= before);
    }
    c.turns = g.turns();
    c.rows = g.rec.log.len();
    assert_eq!(
        g.rec.log.oldest(),
        base_tail,
        "seed {seed}: the ring wrapped past its checkpoint at row {base_tail}"
    );
    if verify_every.is_some() {
        if g.open_marks() == 0 {
            let r = g.verify();
            assert!(
                r.is_ok(),
                "seed {seed} end (decisions={}): replay differs from live store: {r:?}",
                c.decisions
            );
            c.verified += 1;
        }
        assert!(
            c.verified > 0,
            "seed {seed}: at least one replay verify must run"
        );
    }
    (g, c)
}

fn run(real: Real, commanders: [u16; 4], seed: u64) -> Checked {
    play_game(real, commanders, seed, Some(VERIFY_EVERY)).1
}

fn load_cmdr() -> Option<(Real, [u16; 4])> {
    match real_cmdr::load() {
        Ok(c) => Some(from_cmdr(c)),
        Err(Missing::Absent) => {
            skip();
            None
        }
        Err(Missing::Broken(e)) => panic!("{e}"),
    }
}

fn has_all_lists(dir: &Path) -> bool {
    M1_LISTS
        .iter()
        .all(|stem| dir.join(format!("{stem}.ids.tsv")).is_file())
}

fn lists_dir() -> Option<PathBuf> {
    let committed = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m1");
    if has_all_lists(&committed) {
        return Some(committed);
    }
    std::env::var_os("GX_DECKS_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn list_from_tsv(text: &str) -> List {
    let mut list = List::default();
    for (count, id, section) in names::ids_tsv(text) {
        match section {
            Section::Commander => {
                let copies = count.min(link::MAX_DECK + 1) as usize;
                list.commanders.extend(core::iter::repeat_n(id, copies));
            }
            Section::Main => list.main.push((id, count)),
        }
    }
    list
}

fn load_m1_lists() -> Result<Vec<List>, String> {
    let dir = lists_dir().ok_or_else(|| "no deck lists: set GX_DECKS_DIR".to_owned())?;
    if !has_all_lists(&dir) {
        return Err("no deck lists: set GX_DECKS_DIR".to_owned());
    }
    let mut out = Vec::with_capacity(M1_LISTS.len());
    for stem in M1_LISTS {
        let path = dir.join(format!("{stem}.ids.tsv"));
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(list_from_tsv(&text));
    }
    Ok(out)
}

#[test]
fn a_commander_game_replays_from_its_log() {
    big(|| {
        let Some((real, commanders)) = load_cmdr() else {
            return;
        };
        let c = run(real, commanders, 1);
        println!(
            "replay_cmdr: seed=1 turns={} decisions={} verified={} marked={} checkpoints={} rows={}",
            c.turns, c.decisions, c.verified, c.marked, c.checkpoints, c.rows
        );
    });
}

#[test]
fn a_long_commander_game_past_ring_rows_replays_through_checkpoints() {
    big(|| {
        let Some((mut real, mut commanders)) = load_cmdr() else {
            return;
        };
        // Build four 40-card basic-land decks paired with off-colour commanders
        // so the game runs to deck-out (> RING_ROWS events) regardless of which
        // spells currently compile into `real_cmdr`.
        for deck in &mut real.decks {
            let land = *deck.last().expect("deck has a basic land");
            deck.clear();
            deck.resize(40, land);
        }
        commanders.rotate_left(1);
        let c = run(real, commanders, 1);
        assert!(
            c.rows > RING_ROWS as u64,
            "expected game longer than RING_ROWS ({RING_ROWS}), got {} rows",
            c.rows
        );
        assert!(
            c.checkpoints > 0,
            "expected at least one checkpoint for {} rows",
            c.rows
        );
        println!(
            "replay_cmdr: long seed=1 turns={} decisions={} verified={} marked={} checkpoints={} rows={}",
            c.turns, c.decisions, c.verified, c.marked, c.checkpoints, c.rows
        );
    });
}

#[test]
fn the_same_commander_seed_gives_the_same_game() {
    big(|| {
        let Some((real_a, cmdrs_a)) = load_cmdr() else {
            return;
        };
        let Some((real_b, cmdrs_b)) = load_cmdr() else {
            return;
        };
        let (a, ca) = play_game(real_a, cmdrs_a, 3, None);
        let (b, cb) = play_game(real_b, cmdrs_b, 3, None);
        assert!(*a.g == *b.g, "seed 3: final stores differ between two runs");
        assert_eq!(
            a.rec.log.len(),
            b.rec.log.len(),
            "seed 3: event counts differ ({} vs {})",
            a.rec.log.len(),
            b.rec.log.len()
        );
        println!(
            "replay_cmdr: seed=3 turns={} decisions={} rows={} (again: turns={} decisions={} rows={})",
            ca.turns, ca.decisions, ca.rows, cb.turns, cb.decisions, cb.rows
        );
    });
}

#[test]
#[ignore = "M1 verdict: needs the card release and the M1 deck lists"]
fn m1_lists_replay() {
    big(|| {
        let pool = match Pool::load() {
            Ok(p) => p,
            Err(Missing::Absent) => return skip(),
            Err(Missing::Broken(e)) => panic!("{e}"),
        };
        let lists = load_m1_lists().unwrap_or_else(|why| {
            println!("M1-replay: NOT MET: {why}");
            panic!("M1-replay: {why}");
        });
        if let Err(r) = link::link(&pool, &lists) {
            let n = r.cards.len();
            println!("M1-replay: NOT MET: lists do not link ({n} cards blocked)");
            panic!("M1-replay: lists do not link ({n} cards blocked)");
        }
        let mut total_verified = 0u32;
        for seed in M1_SEEDS {
            let linked = link::link(&pool, &lists).expect("lists already linked");
            let (real, commanders) = from_linked(linked);
            let c = run(real, commanders, seed);
            total_verified += c.verified;
        }
        println!(
            "M1-replay: MET seeds={} verified={total_verified}",
            M1_SEEDS.len()
        );
    });
}
