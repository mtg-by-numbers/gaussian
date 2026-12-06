//! The behaviour census (`gx_run::pair::census`, nets G2) on real four-seat
//! games: what a replay counts equals what was counted live while the game
//! was played and recorded, the pool counted from mana events equals the
//! store's at every settle point. The card data must be present.

gx_alloc::install!();

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gx_core::control::Decision;
use gx_core::legal::operand::{Action, decode};
use gx_log::game::read;
use gx_policy::{Ctx as PolCtx, Policies};
use gx_run::pair::arm::{self, Arm, Pos};
use gx_run::pair::census::{self, Counts};
use gx_run::pair::game;
use gx_run::pair::record;
use gx_state::store::d13_multiplayer::SeatHeader;

const CAP: u64 = 3000;
const COMMIT: &str = "test-commit";
const ACTIVE: usize = core::mem::offset_of!(SeatHeader, active);
const STEPS: [&str; 12] = [
    "untap",
    "upkeep",
    "draw",
    "main1",
    "combat",
    "attackers",
    "blockers",
    "damage",
    "endcombat",
    "main2",
    "end",
    "cleanup",
];

/// Counts by seat, from the answers as they were given.
type Live = Rc<RefCell<[BTreeMap<String, u64>; 4]>>;

/// An arm that counts its own chosen casts by whose turn and step, and its
/// land plays, from the store it answers from.
struct Counting<'p> {
    inner: Box<dyn Arm + 'p>,
    live: Live,
}

impl Arm for Counting<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed, seat);
    }
    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        let i = self.inner.answer(pos, dec, codes, cx);
        let seat = dec.answerer;
        let whose = if pos.g.header.seat_fields[ACTIVE] == seat {
            "own"
        } else {
            "other"
        };
        let step = STEPS[usize::from(pos.g.turn_plan.cursor)];
        let key = match codes.get(usize::from(i)).map(|&c| decode(c)) {
            Some(Action::Cast { .. }) => format!("cast.{whose}.{step}"),
            Some(Action::PlayLand { .. }) => "land.drops".to_owned(),
            _ => return i,
        };
        *self.live.borrow_mut()[usize::from(seat)]
            .entry(key)
            .or_insert(0) += 1;
        i
    }
}

/// The census counters folded to the live keys: casts by whose turn and
/// step, any stack, any class; land drops.
fn folded(c: &Counts) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for (k, &n) in c {
        let parts: Vec<&str> = k.split('.').collect();
        let key = match parts.as_slice() {
            ["cast", whose, step, _, _] => format!("cast.{whose}.{step}"),
            ["land", "drops"] => k.clone(),
            _ => continue,
        };
        *out.entry(key).or_insert(0) += n;
    }
    out
}

fn path(name: &str) -> std::path::PathBuf {
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    dir.join(format!("gx-run-{name}-{}.gxgame", std::process::id()))
}

#[test]
fn a_replay_counts_what_the_live_game_did() {
    let t = game::fixed().expect("the pinned card release is present");
    let p = Policies::builtin();
    let labels = ["hbot", "heuristic", "heuristic", "heuristic"].map(String::from);
    let file = path("census");
    let mut w = record::Writer::create(&file, &record::header(&t, COMMIT, labels, CAP)).unwrap();
    let mut lives = Vec::new();
    for seed in 1..=2u64 {
        let rot = (seed % 4) as usize;
        let live: Live = Rc::default();
        let inner = arm::table(&p, "hbot", "heuristic", rot, &t.book, &t.facts).expect("arms");
        let mut arms = inner.map(|inner| {
            Box::new(Counting {
                inner,
                live: Rc::clone(&live),
            }) as Box<dyn Arm + '_>
        });
        record::play(&t, seed, rot, &mut arms, CAP, Some(&mut w)).expect("no stall");
        lives.push(live);
    }
    w.finish().expect("written");
    let r = read(&std::fs::read(&file).expect("read back")).expect("gxgame/1");
    let _ = std::fs::remove_file(&file);
    let (mut casts, mut lands) = (0, 0);
    for (g, live) in r.games.iter().zip(&lives) {
        let counted = census::count(&t, &r.header, g).expect("replays");
        for (s, c) in counted.iter().enumerate() {
            let want = &live.borrow()[s];
            assert_eq!(&folded(c), want, "seed {} seat {s}", g.seed);
            assert_eq!(c.get("check.pool"), None, "seed {} seat {s}", g.seed);
            assert_eq!(c.get("games"), Some(&1));
            casts += want.iter().filter(|(k, _)| k.starts_with("cast.")).count();
            lands += want.get("land.drops").copied().unwrap_or(0);
        }
    }
    assert!(
        casts > 4 && lands > 8,
        "{casts} cast keys, {lands} land drops"
    );
}
