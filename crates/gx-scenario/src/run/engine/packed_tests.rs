//! Many tokens that each ask as they enter (`gx-core::control::replace::packed`; CR 614.12a,
//! 702.136a): the batch is packed only where its plain frame has no room, every answer stays with
//! its token through an undo, a save and a departure, and a damaged frame is refused.

use super::undo_tests::{four, held};
use super::*;
use gx_blob::StoreCodec as _;
use gx_core::control as ctl;
use gx_core::control::{FrameKind, frame_at};
use gx_state::event::{open_mark, rollback};

/// Player 1 copies each of the `n` creatures with riot of player 4.
pub(super) fn board(n: usize) -> String {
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
/// answer `leaves`, with the rows packed. Returns the questions asked over packed rows.
fn play(n: usize, answer: fn(usize) -> u16, each: usize, leaves: Option<usize>) -> Option<usize> {
    let sc = dsl::parse(&board(n)).expect("the scenario parses");
    let mut e = start(&sc)?;
    act(&mut e, &sc, 4).expect("the spell resolves up to the first question");
    let mut packed = 0;
    for i in 0..n {
        if leaves == Some(i) {
            assert_eq!(batch(four(&mut e)).expect("a batch").flags, 1, "packed");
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
    assert!(play(75, |_| 0, 25, None).expect("card data") > 0);
    assert!(play(120, |i| (i % 5 == 1) as u16, 40, None).expect("card data") > 0);
}

#[test]
fn a_departure_between_the_questions_takes_no_answer_away() {
    play(120, |i| (i % 7 == 3) as u16, 60, Some(100));
}

/// Limit (CR 614.12a): at four seats the undo record of the last answer, which creates every token, is
/// full before the working rows of the batch are. 200 tokens are each asked; 220 are a counted stop,
/// and no token enters unasked.
#[test]
fn very_many_tokens_are_each_asked_or_the_game_stops() {
    let Some(packed) = play(200, |_| 0, 100, None) else {
        return;
    };
    assert!(packed > 0);
    let sc = dsl::parse(&board(220)).expect("the scenario parses");
    let mut e = start(&sc).expect("card data");
    let g = four(&mut e);
    take(g, 0).expect("the last pass");
    for i in 0..219 {
        take(g, 0).unwrap_or_else(|why| panic!("answer {i}: {why:?}"));
    }
    let why = format!("{:?}", take(g, 0).expect_err("a counted stop"));
    assert!(why.contains("CapacityExceeded { what: Undo"), "{why}");
}

/// Answers `k`, first under an open mark as a search does and taken back, then for good.
fn both_ways(g: &mut G, k: u16) {
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    take(g, k).expect("an offered answer under a mark");
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    take(g, k).expect("an offered answer");
}

/// The last option of a question.
const LAST: u16 = u16::MAX;

/// `n` creatures with amplify are copied beside `doublers`, with `hand` creature cards of their type in
/// hand; every reveal question is answered with `k` (0: reveal, [`LAST`]: no more). Returns the questions asked, when `tokens` enter.
fn amplify((n, doublers, hand): (usize, usize, usize), k: u16, tokens: usize) -> Option<usize> {
    let text = board(n)
        .replace(
            "1003304f-af01-4235-af82-6ef901bd00bf",
            "377177f3-65e5-4909-bf12-48a473b1861d",
        )
        .replace(
            "\n[setup]",
            "def \"Card D\" oracle 84dc94b2-95fb-4d53-aaa2-191cb645639f
def \"Card H\" oracle 5cee3505-0291-4f1b-9e5f-2909a31acd8e\n\n[setup]",
        )
        .replace(
            "card p1 hand",
            &format!(
                "card p1 battlefield \"Card D\" x {doublers}\n{}card p1 hand",
                "card p1 hand \"Card H\"\n".repeat(hand)
            ),
        );
    let sc = dsl::parse(&text).expect("the scenario parses");
    let mut e = start(&sc)?;
    let g = four(&mut e);
    take(g, 0).expect("the last pass");
    let mut asked = 0;
    while batch(g).is_some() {
        let dec = g.pending().expect("a step").expect("a question");
        both_ways(g, k.min(dec.count - 1));
        asked += 1;
    }
    let r = g.g.regions();
    let bf = gx_state::zone::battlefield(4);
    let mine = r
        .slots
        .iter()
        .filter(|s| s.zone == bf && s.controller() == 0);
    assert_eq!(mine.count(), tokens + doublers, "{n} creatures, answer {k}");
    Some(asked)
}

/// Amplify leaves no mark (CR 702.38a): when the last of very many tokens is settled, revealing or not,
/// or with nothing to reveal, the packed frame still names a row. Every offered answer is taken.
#[test]
fn a_packed_batch_goes_on_after_the_last_amplify() {
    if amplify((38, 1, 1), 0, 76).is_none() {
        return;
    }
    amplify((38, 1, 1), LAST, 76);
    amplify((60, 2, 0), 0, 240);
    // Each reveal is a row of the batch as well: the game goes on where they no longer fit.
    amplify((32, 2, 1), 0, 128);
    amplify((32, 2, 1), LAST, 128);
    amplify((32, 2, 4), 0, 128);
}

/// `n` creatures with devour are copied beside one doubler and `more` other permanents that create more
/// tokens; `own` creatures may be sacrificed. The first option is taken at each question, each first under a mark.
/// Returns the picks asked and the permanents player 1 has in the end.
fn devour((n, more, own): (usize, &str, usize)) -> Option<(usize, usize)> {
    let text = board(n)
        .replace(
            "1003304f-af01-4235-af82-6ef901bd00bf",
            "5797684a-a022-45d2-aa2e-4d375b33017e",
        )
        .replace(
            "\n[setup]",
            &format!(
                "def \"Card D\" oracle 84dc94b2-95fb-4d53-aaa2-191cb645639f
def \"Card M\" oracle {more}
def \"Card B\" oracle 0994d596-0b15-4156-8e94-5b566dcad6cd\n\n[setup]"
            ),
        )
        .replace(
            "card p1 hand",
            &format!(
                "card p1 battlefield \"Card D\"\ncard p1 battlefield \"Card M\"\n{}card p1 hand",
                "card p1 battlefield \"Card B\"\n".repeat(own)
            ),
        );
    let sc = dsl::parse(&text).expect("the scenario parses");
    let mut e = start(&sc)?;
    let g = four(&mut e);
    both_ways(g, 0);
    let mut lists = 0;
    while batch(g).is_some() {
        let dec = g.pending().expect("a step").expect("a question");
        lists += usize::from(dec.topic != ctl::Topic::Replacement);
        both_ways(g, 0);
    }
    let r = g.g.regions();
    let bf = gx_state::zone::battlefield(4);
    let mine = r
        .slots
        .iter()
        .filter(|s| s.zone == bf && s.controller() == 0);
    Some((lists, mine.count()))
}

/// A token with devour and nothing to sacrifice is not asked (CR 702.82a, 614.12a): one answer that settles
/// many of them suspends the batch once, not once for each, and fits the record of one undo mark.
#[test]
fn tokens_with_nothing_to_devour_are_settled_together() {
    let tripler = "486bb9a5-73f1-4cec-b097-fb07ac80b72e";
    let doubler = "84dc94b2-95fb-4d53-aaa2-191cb645639f";
    // The tripler is a creature: the first of the 18 tokens devours it, the others have nothing.
    let Some((lists, left)) = devour((3, tripler, 0)) else {
        return;
    };
    assert!(lists > 0);
    assert_eq!(left, 18 + 1);
    assert_eq!(devour((12, doubler, 0)), Some((0, 48 + 2)));
    assert_eq!(devour((32, doubler, 0)), Some((0, 128 + 2)));
    let (lists, left) = devour((8, doubler, 1)).expect("card data");
    assert!(lists > 0);
    assert_eq!(left, 32 + 2);
}

/// A creation with room for each question and answer is asked in full (CR 614.12a, 702.82a), however many
/// permanents the players have: `n` creatures with devour enter among 100 that ask nothing, each list
/// offers the caster's 3 creatures, another player has `other`, and every token devours nothing.
#[test]
fn every_token_with_devour_is_asked_beside_a_full_board() {
    for (n, other) in [(1, 120), (30, 0)] {
        let text = board(100)
            .replace(
                "1003304f-af01-4235-af82-6ef901bd00bf",
                "02079e18-ac14-4255-95c4-741eb76c4799",
            )
            .replace(
                "\n[setup]",
                "def \"Card V\" oracle 5797684a-a022-45d2-aa2e-4d375b33017e
def \"Card B\" oracle 000d5588-5a4c-434e-988d-396632ade42c\n\n[setup]",
            )
            .replace(
                "card p1 hand",
                &format!(
                    "card p4 battlefield \"Card V\" x {n}\ncard p1 battlefield \"Card B\" x 3\n{}card p1 hand",
                    "card p2 battlefield \"Card B\"\n".repeat(other)
                ),
            );
        let sc = dsl::parse(&text).expect("the scenario parses");
        let Some(mut e) = start(&sc) else {
            return;
        };
        let g = four(&mut e);
        both_ways(g, 0);
        let mut asked = 0;
        while batch(g).is_some() {
            let dec = g.pending().expect("a step").expect("a question");
            assert_eq!(dec.count, 4, "three creatures and none");
            both_ways(g, dec.count - 1);
            asked += 1;
        }
        assert_eq!(asked, n);
    }
}

#[test]
fn a_damaged_packed_frame_is_refused() {
    let sc = dsl::parse(&board(80)).expect("the scenario parses");
    let Some(mut e) = start(&sc) else {
        return;
    };
    let g = four(&mut e);
    take(g, 0).expect("the last pass");
    let f = loop {
        let f = batch(g).expect("a batch with packed rows");
        if f.flags != 0 {
            break f;
        }
        take(g, 0).expect("an answer");
    };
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
    // The head after the fixed fields: a place, a count or a length that the frame can't have. (The
    // low byte of the place names another row, as a changed row of a plain frame does.)
    for i in 65..64 + 8 {
        assert!(go(at + i, 0x40).is_err(), "head byte {i}");
    }
    for i in (64 + 8..usize::from(f.size)).step_by(7) {
        // Whatever it does, it does not panic.
        let _ = go(at + i, 0xff);
    }
}

/// No seat's copy holds a packed row, run or payload word (CR 402.3): they are blanked before anything is
/// renumbered, and the copy is none to play on from. The canonical order refuses the open frame.
#[test]
fn an_open_packed_batch_is_blank_in_every_seats_copy() {
    use gx_blob::{CodecError, Invalid, canon};
    let sc = dsl::parse(&board(120)).expect("the scenario parses");
    let Some(mut e) = start(&sc) else {
        return;
    };
    let g = four(&mut e);
    take(g, 0).expect("the last pass");
    while batch(g).expect("a batch with packed rows").flags == 0 {
        take(g, 0).expect("an answer");
    }
    let f = batch(g).expect("a batch");
    // The rows follow 64 bytes of fixed fields at four seats.
    let rows = usize::from(f.at) + 64..usize::from(f.at) + usize::from(f.size);
    assert!(g.g.frames[rows.clone()].iter().any(|&b| b != 0));
    let mut whole = vec![0u8; n4::Store::MAX_BYTES];
    let n = g.g.encode(&mut whole).expect("the save");
    let mut back = Box::new(n4::Store::EMPTY);
    for seat in 0..4 {
        let copy = super::undo_tests::seat_copy::copy_of(&whole[..n], seat);
        let refused = Err(CodecError::Invalid(Invalid::RedactedResolve));
        assert_eq!(back.decode(&copy), refused, "seat {seat}");
        back.decode_view(&copy).expect("a copy to look at");
        assert!(
            back.frames[rows.clone()].iter().all(|&b| b == 0),
            "seat {seat}"
        );
    }
    let mut work = Box::new(canon::n4::Work::ZERO);
    let order = canon::n4::canon(&g.g, &mut work, &mut back);
    assert!(matches!(order, Err(canon::CanonError::Frames)));
}
