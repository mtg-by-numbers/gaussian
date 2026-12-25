//! A real game replays from its own `Full` log at every decision (#438; 03
//! "Invariants and verify", 12 "Replication"). Four seats of real cards play
//! `real_game`'s fixed policy (mulligans, lands, casts, combat) with a
//! `gx_log::replay::Record` as the game's `Full` log, and at every decision,
//! an open undo mark included (#437), the record is replayed from its start
//! blob and compared with the live store: the byte-equal store and the chain
//! hash (the row and hash checks hold by construction, since replay folds the
//! rows it is given; the store compare is what can fail).
//!
//! The kind census asserts a floor on the distinct event kinds the log holds
//! (`KIND_FLOOR`) and pins, in `NEVER_LOGGED`, the kinds this game never
//! logs (no counters, attachments, damage marks, activated abilities,
//! continuous effects, delayed or pending triggers, shields or extra turns):
//! the staged branches among them are covered one by one in
//! `replay_branches.rs`, the pending triggers by the wipe in `replay.rs`,
//! and every other folded one in `replay_kinds.rs`, whose exactness test
//! names any folded kind with no replay test.
//!
//! A decision posed mid-cast holds an open undo mark: under `Full` the mark's
//! open and close (`MarkOpen`, `MarkClose`) and the guard savepoint's line
//! (`SaveLine`) are logged (#437), so those decisions are verified too, and
//! the pin test at the end checks the first of them.

gx_alloc::install!();

use gx_bench::real::{self, Real};
use gx_bench::transition::n4::{Dv, N, St};
use gx_blob::StoreCodec;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id as stepid;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_log::replay::{Record, ReplayError, verify};
use gx_state::event::{EmitStore, EventKind};
use gx_state::journal::{Full, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;

type Rec = Record<St>;

/// Turns the game plays (ten rounds of four seats, as the bench's).
const TURNS: u32 = 40;

/// The distinct event kinds the game's log holds, measured (#438). A floor,
/// not a ceiling: a game that logs fewer kinds than this no longer covers
/// what the replay claims.
const KIND_FLOOR: usize = 30;

/// Folded kinds (defined, not deferred) that this game never logs, in
/// ordinal order, by name. The census test asserts the list is exact, so a
/// kind the game starts to log must leave it. `Act` left it with the
/// blockers-declared point (CR 509.3e, 509.3g, PB-3a, #2090); `Tally` left
/// it when `act` began writing the died and entered tallies (D-M1P-TALLY2).
const NEVER_LOGGED: &[&str] = &[
    "LibraryOrder",
    "Reveal",
    "LookAt",
    "Conceal",
    "PhaseOut",
    "PhaseIn",
    "TurnFaceUp",
    "TurnFaceDown",
    "SetFace",
    "Attach",
    "Unattach",
    "ControlChange",
    "AddCounters",
    "RemoveCounters",
    "MarkDamage",
    "ClearDamage",
    "EmptyPool",
    "PushAbility",
    "PopStack",
    "AddTurn",
    "SkipNext",
    "DeclareBlocker",
    "CeAdd",
    "CeEnd",
    "ShieldUse",
    "DelayedAdd",
    "DelayedEnd",
    "TriggerPend",
    "TriggerPut",
    "Restart",
    "StackWord",
    "DropTurn",
    "CopyStack",
    "ShieldEnd",
    "SbaChecked",
    "EmptyBatch",
    "TailOwed",
    "DeathtouchSeen",
    "PendingLki",
    "ShieldAdd",
    "TargetLki",
    "LibraryRandomBottom",
    "GroupLki",
    "SourceLki",
    "ReselectAttack",
    "PatchAdd",
    "PatchRef",
    "BandJoin",
    "SetLki",
    "StopBlock",
];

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

/// The real game with its record.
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
    /// The four real decks seated and stepped to the first decision, the
    /// record started from the decoded blob of the empty seeded store.
    fn start() -> (Self, Decision) {
        let real = match real::load() {
            Ok(r) => r,
            Err(e) => panic!("the card data is required: {e:?}"),
        };
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(3));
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
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &w.real.book, &mut *w.x);
            let mut cx =
                Ctx::<Full, Rec, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.rec, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(&mut cx, &setup, game::Options::DEFAULT).expect("start");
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

    /// `real_game`'s policy: keep, one land at the first precombat main,
    /// cast the first castable spell at the postcombat main with an empty
    /// stack, pay in listed order, target an opponent, attack with
    /// everything, block nothing.
    fn choose(&mut self, d: &Decision) -> u16 {
        let mut codes = [0u32; 512];
        let n = self.list(d, &mut codes);
        let codes = &codes[..n];
        let find = |c: u8| codes.iter().position(|&x| class_of(x) == c);
        let at = |i: Option<usize>| i.map_or(0, |i| i as u16);
        match d.kind {
            DecisionKind::Mulligan => at(find(class::KEEP)),
            DecisionKind::Priority => {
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
            DecisionKind::DeclareAttackers => match find(class::ATTACK) {
                Some(i) => i as u16,
                None => at(find(class::DONE)),
            },
            DecisionKind::DeclareBlockers => at(find(class::DONE)),
            DecisionKind::Choose => {
                if let Some(i) = find(class::DONE) {
                    i as u16
                } else if let Some(i) = find(class::MANA) {
                    i as u16
                } else {
                    let seat = d.seat;
                    let opp_seat = codes.iter().position(|&x| {
                        class_of(x) == class::CHOOSE
                            && arg_of(x) < 16
                            && arg_of(x) != u32::from(seat)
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
            }
            DecisionKind::TriggerOrder => 0,
        }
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

/// What a checked game did.
struct Checked {
    decisions: u32,
    /// Decisions whose replay was compared with the live store.
    verified: u32,
    /// Decisions skipped for an open undo mark: none since #437.
    marked: u32,
    /// Verified decisions posed under an open undo mark (#437).
    under_mark: u32,
    rows: u64,
    /// Distinct kinds in the log, and the folded kinds it lacks, by name.
    kinds: usize,
    absent: Vec<&'static str>,
    casts: u32,
    mulligans: u32,
}

fn census(g: &Game) -> (usize, Vec<&'static str>) {
    let mut seen = 0u128;
    for i in 0..g.rec.log.len() {
        if let Some(k) = g.rec.log.event(i).and_then(|e| e.event_kind()) {
            seen |= k.mask();
        }
    }
    let kinds = seen.count_ones() as usize;
    let absent = EventKind::ALL
        .iter()
        .filter(|k| !k.is_deferred() && seen & k.mask() == 0)
        .map(|k| k.name())
        .collect();
    (kinds, absent)
}

fn play_checked() -> Checked {
    let (mut g, mut d) = Game::start();
    let mut c = Checked {
        decisions: 0,
        verified: 0,
        marked: 0,
        under_mark: 0,
        rows: 0,
        kinds: 0,
        absent: Vec::new(),
        casts: 0,
        mulligans: 0,
    };
    loop {
        if g.turns() > TURNS {
            break;
        }
        c.decisions += 1;
        if d.kind == DecisionKind::Mulligan {
            c.mulligans += 1;
        }
        let r = g.verify();
        assert!(
            r.is_ok(),
            "decision {} ({:?}, topic {:?}, {} marks open): the replay differs from the live store: {r:?}",
            c.decisions,
            d.kind,
            d.topic,
            g.open_marks()
        );
        c.verified += 1;
        if g.open_marks() > 0 {
            c.under_mark += 1;
        }
        let before = g.rec.log.len();
        match g.play(&d) {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
        let after = g.rec.log.len();
        assert!(after >= before);
    }
    c.rows = g.rec.log.len();
    assert_eq!(g.rec.log.oldest(), 0, "the ring did not wrap");
    (c.kinds, c.absent) = census(&g);
    c.casts = g
        .rec
        .log
        .rows()
        .filter(|r| {
            gx_state::event::Event::from_bytes(r).event_kind() == Some(EventKind::PushSpell)
        })
        .count() as u32;
    c
}

#[test]
fn a_real_game_replays_at_every_decision() {
    let c = big(play_checked);
    println!(
        "replay_game: decisions={} verified={} marked={} under_mark={} rows={} kinds={} casts={} mulligans={}",
        c.decisions, c.verified, c.marked, c.under_mark, c.rows, c.kinds, c.casts, c.mulligans
    );
    assert_eq!(
        c.marked, 0,
        "no decision is skipped for an open mark (#437)"
    );
    assert!(
        c.under_mark > 0 && c.verified == c.decisions,
        "every decision is verified, {} of them under an open mark",
        c.under_mark
    );
    println!("replay_game: never logged: {:?}", c.absent);
    assert!(
        c.verified > 100,
        "the game verified {} decisions",
        c.verified
    );
    assert!(
        c.casts > 0 && c.mulligans > 0,
        "casts and mulligans are in the game"
    );
    assert!(
        c.kinds >= KIND_FLOOR,
        "{} distinct kinds, floor {KIND_FLOOR}",
        c.kinds
    );
    assert_eq!(c.absent, NEVER_LOGGED, "the kinds the game never logs");
}

/// #437: a decision posed mid-cast holds an open undo mark. The record logs
/// the mark's open (`MarkOpen`) under `Full`, so its replay holds the same
/// mark and the store compare holds; before #437 it held none (`Err(Store)`).
#[test]
fn a_decision_mid_cast_replays() {
    let r = big(|| {
        let (mut g, mut d) = Game::start();
        let mut posed = 0u32;
        loop {
            assert!(
                g.turns() <= TURNS,
                "no decision under an open mark in the game"
            );
            if g.open_marks() > 0 {
                posed += 1;
                return (g.verify(), d.kind, d.topic == Topic::Mana, posed);
            }
            match g.play(&d) {
                Outcome::Decision(next) => d = next,
                o => panic!("the game ended before a mid-cast decision: {o:?}"),
            }
        }
    });
    assert!(
        r.0.is_ok(),
        "mid-cast decision ({:?}, mana window {}): {:?}",
        r.1,
        r.2,
        r.0
    );
}
