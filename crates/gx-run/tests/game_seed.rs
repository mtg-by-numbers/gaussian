//! Game numbers and game seeds (`docs/seeding.md`, issue #6238): game `n` is
//! seeded `game_seed(NUMBERED, n)`, never `n`, so no two seats of a numbered
//! series share a stream; and `pair`, `inspect` and the leaf screen's replay
//! play the same game for the same number. The card data must be present.

gx_alloc::install!();

use std::cell::RefCell;
use std::rc::Rc;

use gx_core::control::Decision;
use gx_policy::seed::{NUMBERED, decision_seed, game_seed, seat_seed};
use gx_policy::{Ctx as PolCtx, Policies};
use gx_run::inspect;
use gx_run::judge;
use gx_run::pair::arm::{self, Arm, Pos};
use gx_run::pair::game::{self, Live, Tables};
use gx_run::pair::record;

/// What one seat was given: its reset seed and each decision seed it saw.
#[derive(Default)]
struct Seen {
    reset: Option<u64>,
    asked: Vec<(u32, u64)>,
}

/// An arm that writes down the seeds its inner arm is given.
struct Spy<'p> {
    inner: Box<dyn Arm + 'p>,
    seen: Rc<RefCell<Seen>>,
}

impl Arm for Spy<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        *self.seen.borrow_mut() = Seen {
            reset: Some(seed),
            asked: Vec::new(),
        };
        self.inner.reset(seed, seat);
    }
    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        self.seen.borrow_mut().asked.push((cx.ordinal, cx.seed));
        self.inner.answer(pos, dec, codes, cx)
    }
}

fn tables() -> Tables {
    game::fixed().expect("the pinned card release is present")
}

#[test]
fn no_two_seats_of_numbered_games_share_a_stream() {
    const GAMES: u64 = 8;
    let t = tables();
    let p = Policies::builtin();
    let (mut streams, mut resets) = (Vec::new(), Vec::new());
    for n in 0..GAMES {
        let seen: [Rc<RefCell<Seen>>; 4] = Default::default();
        let mut arms: Vec<Box<dyn Arm + '_>> = arm::table(&p, "random", "random", 0, &t.book, &t.facts)
            .expect("arms")
            .into_iter()
            .zip(&seen)
            .map(|(inner, s)| Box::new(Spy { inner, seen: Rc::clone(s) }) as Box<dyn Arm + '_>)
            .collect();
        game::play(&t, n, &mut arms, 40).expect("plays");
        for (s, seen) in seen.iter().enumerate() {
            let seen = seen.borrow();
            let reset = seen.reset.expect("every seat is reset");
            for &(ordinal, got) in &seen.asked {
                assert_eq!(got, decision_seed(reset, s as u8, u64::from(ordinal)), "game {n} seat {s}");
            }
            streams.push(seat_seed(reset, s as u8));
            resets.push((n, reset));
        }
    }
    let all = streams.len();
    streams.sort_unstable();
    streams.dedup();
    assert_eq!(streams.len(), all, "a seat stream is shared between games 0..{GAMES}");
    for (n, reset) in resets {
        assert_eq!(reset, game_seed(NUMBERED, n), "game {n}: the hashed number");
    }
}

#[test]
fn pair_inspect_and_the_leaf_screen_play_one_game_per_number() {
    const N: u64 = 5;
    const CAP: u64 = 400;
    let t = tables();
    let p = Policies::builtin();
    // `pair`: game N recorded with the random baseline at every seat.
    let h = record::header(&t, "test-commit", ["random"; 4].map(String::from), CAP);
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    let path = dir.join(format!("gx-run-game-seed-{}.gxgame", std::process::id()));
    let mut s = record::Sinks::game(record::Writer::create(&path, &h).expect("file"));
    let mut arms = arm::table(&p, "random", "random", 0, &t.book, &t.facts).expect("arms");
    record::play(&t, N, 0, &mut arms, CAP, &mut s).expect("plays");
    s.finish().expect("written");
    let bytes = std::fs::read(&path).expect("read back");
    let _ = std::fs::remove_file(&path);
    let r = gx_log::game::read(&bytes).expect("a gxgame/1 file");
    let g = r.games.first().expect("one game");
    assert_eq!(g.seed, N, "the record names the game by its number");
    assert!(g.choices.len() > 20 && g.marks.len() > 1, "{} decisions", g.choices.len());

    // `inspect`: the game opened from its number has every turn hash equal.
    let (_, ck) = inspect::open(&t, &r.header, g, g.choices.len() as u64).expect("opens");
    assert_eq!(ck.first_bad, None, "{}", ck.line());
    assert_eq!(ck.compared, g.marks.len());

    // The leaf screen: game N begun from its number, fresh seats of the same
    // policy asked with the game's seed, answers every recorded choice.
    let mut live = Live::begin(&t, N).expect("begins");
    assert_eq!(live.seed, game_seed(NUMBERED, N));
    let mut pols = judge::seats("random", &t, live.seed).expect("seats");
    for (k, &want) in g.choices.iter().enumerate() {
        let codes = live.codes(&t);
        let seat = usize::from(live.dec.answerer);
        let got = live.ask(&t, live.seed, &mut *pols[seat], &codes);
        assert_eq!(got, want, "decision {k}");
        if !live.apply(&t, got).expect("applies") {
            break;
        }
    }
}
