//! Many tokens that each ask as they enter (`gx-core::control::replace::packed`; CR 614.12a,
//! 702.136a): the batch is packed only where its plain frame has no room, every answer stays with
//! its token through an undo, a save and a departure, and a damaged frame is refused.

use super::undo_tests::{four, held};
use super::*;
use gx_blob::StoreCodec as _;
use gx_core::control as ctl;
use gx_core::control::{FrameKind, frame_at};
use gx_state::event::{open_mark, rollback};
use gx_state::journal::Capacity;

/// Player 1 copies each of the `n` creatures with riot of player 4.
fn board(n: usize) -> String {
    format!(
        "scenario many-riot-tokens
cites 614.12a
source cr-rule 614.12a
seats 4
format commander
def \"Card C\" oracle 690bd111-5b32-4156-b650-9afad3d6ef3d
def \"Card R\" oracle 1003304f-af01-4235-af82-6ef901bd00bf

[setup]
card p4 battlefield \"Card R\" x {n}
card p1 hand \"Card C\" as @spell
mana p1 {{7}}{{U}}{{U}}
turn p1 main1
priority p1

[actions]
p1 cast @spell target p4
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 0
p4 concede
"
    )
}

type G = Game<n4::Store>;

/// The game with all but the last pass of the spell taken; `None` with no card data in this checkout.
fn start(sc: &dsl::Scenario) -> Option<CoreEngine> {
    let mut e = CoreEngine::new();
    match e.setup(sc) {
        Err(Lined {
            item: Refusal::NotImpl(m),
            ..
        }) => {
            eprintln!("skipped: {m}");
            return None;
        }
        r => r.expect("setup"),
    }
    for i in 0..4 {
        act(&mut e, sc, i).expect("an action");
    }
    Some(e)
}

fn act(e: &mut CoreEngine, sc: &dsl::Scenario, i: usize) -> Result<(), Refusal> {
    let mut acts = sc.steps.iter().filter_map(|s| match &s.item {
        dsl::Step::Act(a) => Some(a),
        _ => None,
    });
    e.apply(acts.nth(i).expect("an action")).map(|_| ())
}

fn take(g: &mut G, k: u16) -> Result<ctl::Outcome, Refusal> {
    let tag = g.pending()?.expect("a question").tag;
    g.control(|g, d, log, env| {
        ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, tag, k)
    })
}

/// The header flags and place of the batch under the open question, if there is one.
fn batch(g: &mut G) -> Option<ctl::FrameRef> {
    let r = g.g.regions();
    let mut at = r.control.top;
    while let Some(f) = frame_at(r.frames, r.control.used, at) {
        if f.kind == FrameKind::Replace {
            return Some(f);
        }
        at = f.below;
    }
    None
}

/// The tokens of player 1: all, those with a counter, and those whose record says haste.
fn tokens(g: &mut G) -> (usize, usize, usize) {
    let bf = gx_state::zone::battlefield(4);
    let mine = |s: &&StoreSlot| s.zone == bf && s.controller() == 0;
    let r = g.g.regions();
    let all: Vec<&StoreSlot> = r.slots.iter().filter(mine).collect();
    let with = all
        .iter()
        .filter(|s| gx_view::sba_cand::counter::counters_total(r.counter_spill, s) == 1);
    let haste = r.links.iter().filter(|l| {
        l.link == gx_core::chosen::RIOT_LINK
            && l.owner != 0
            && l.value == gx_core::chosen::RIOT_HASTE
    });
    (all.len(), with.count(), haste.count())
}

/// Writes the game out and reads it back.
fn reload(g: &mut G) {
    let mut b = vec![0u8; n4::Store::MAX_BYTES];
    let n = g.g.encode(&mut b).expect("the save");
    let mut into = Box::new(n4::Store::EMPTY);
    into.decode(&b[..n]).expect("the load");
    (g.g, g.d) = (into, Box::new(n4::Derived::ZERO));
}

/// `n` tokens, each asked once: `answer(i)` is the `i`th answer (0 a counter, 1 haste). Every
/// `each`th answer is first taken back, and the game saved and loaded; player 4 leaves before
/// answer `leaves`. Returns the questions asked over packed rows.
fn play(n: usize, answer: fn(usize) -> u16, each: usize, leaves: Option<usize>) -> Option<usize> {
    let sc = dsl::parse(&board(n)).expect("the scenario parses");
    let mut e = start(&sc)?;
    act(&mut e, &sc, 4).expect("the spell resolves up to the first question");
    let mut packed = 0;
    for i in 0..n {
        if leaves == Some(i) {
            act(&mut e, &sc, 6).expect("player 4 leaves");
        }
        let g = four(&mut e);
        let f = batch(g).unwrap_or_else(|| panic!("question {i} of {n}"));
        packed += usize::from(f.flags != 0);
        if i % each == 0 {
            let before = held(&mut g.g);
            let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
            take(g, answer(i)).expect("the answer to take back");
            rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
                .expect("rollback");
            assert!(held(&mut g.g) == before, "the store after undo {i} of {n}");
            reload(g);
            assert!(held(&mut g.g) == before, "the store after load {i} of {n}");
        }
        take(g, answer(i)).unwrap_or_else(|why| panic!("answer {i} of {n}: {why:?}"));
    }
    let g = four(&mut e);
    let haste = (0..n).filter(|&i| answer(i) == 1).count();
    assert!(batch(g).is_none(), "{n} answers are enough");
    assert_eq!(tokens(g), (n, n - haste, haste), "{n} tokens");
    Some(packed)
}

#[test]
fn every_riot_token_keeps_its_own_answer() {
    let Some(packed) = play(72, |_| 0, 24, None) else {
        return;
    };
    assert_eq!(packed, 0, "a batch that fits is written as it always was");
    assert!(play(73, |_| 0, 24, None).expect("card data") > 0);
    assert!(play(75, |i| (i % 3 == 1) as u16, 25, None).expect("card data") > 0);
}

#[test]
fn a_departure_between_the_questions_takes_no_answer_away() {
    let Some(packed) = play(80, |i| (i % 2) as u16, 27, Some(9)) else {
        return;
    };
    assert!(packed > 9, "the batch was packed when the player left");
}

#[test]
fn the_most_tokens_that_ask_are_128() {
    let Some(packed) = play(128, |_| 0, 64, None) else {
        return;
    };
    assert_eq!(packed, 128);
    // One more: the working rows of a batch are full, and the game says so with nothing changed.
    let sc = dsl::parse(&board(129)).expect("the scenario parses");
    let mut e = start(&sc).expect("card data");
    let g = four(&mut e);
    let before = held(&mut g.g);
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    let why = take(g, 0).expect_err("no room");
    let full = format!("{:?}", Capacity::ReplStaging);
    assert!(format!("{why:?}").contains(&full), "{why:?}");
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    assert!(held(&mut g.g) == before, "the store after the undo");
    // The game taken back goes on.
    act(&mut e, &sc, 6).expect("player 4 leaves instead");
}

#[test]
fn a_damaged_packed_frame_is_refused() {
    let sc = dsl::parse(&board(75)).expect("the scenario parses");
    let Some(mut e) = start(&sc) else {
        return;
    };
    act(&mut e, &sc, 4).expect("the first question");
    let g = four(&mut e);
    let f = batch(g).expect("a batch");
    assert_eq!(f.flags, 1, "packed");
    let kept = g.g.clone();
    let mut go = |at: usize, x: u8| {
        g.g = kept.clone();
        g.g.frames[at] ^= x;
        *g.d = n4::Derived::ZERO;
        take(g, 0)
    };
    let at = usize::from(f.at);
    // A form no engine writes.
    for x in [2u8, 4, 8] {
        let r = go(at + gx_state::event::emit::frame::FLAGS, x);
        assert!(r.is_err(), "flag {x}: {r:?}");
    }
    // The head after the fixed fields and the first records.
    for i in 64..64 + 8 {
        assert!(go(at + i, 0x40).is_err(), "head byte {i}");
    }
    for i in (64 + 8 + 48..usize::from(f.size)).step_by(7) {
        // Whatever it does, it does not panic.
        let _ = go(at + i, 0xff);
    }
}
