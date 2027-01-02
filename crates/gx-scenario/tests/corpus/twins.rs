//! What a seat gets never depends on a card it may not look at (CR 401.2, 402.3, 708.5): every
//! scenario of the corpus is played beside a twin of itself with other cards in the libraries, and
//! beside one with other cards in the hands, and each seat that has seen none of them must get the
//! same blob from both after every action (`run::engine::twin`).

use std::fmt::Write;

use gx_scenario::dsl::{self, Setup, Step, Zone};
use gx_scenario::run::engine::twin::{self, Compared};
use gx_scenario::{ledger, run};

/// The other card: a creature for no mana, so that it can be cast, turned face up and counted
/// where the card it stands for could not. A real one beside real cards, a stub beside stubs.
const REAL: &str = "def \"Twin Card\" oracle 61023b48-0433-4993-9534-308c08cef07e";
const STUB: &str = "def \"Twin Card\" creature 0/1 cost {0}";

/// The two texts to play: the scenario with the twin card defined, and the same with the cards that
/// `zone` starts with and no step names replaced by it. `None` when there is no such card.
fn texts(text: &str, zone: Zone) -> Option<(String, String)> {
    let sc = dsl::parse(text).ok()?;
    let steps: String = (sc.steps.iter())
        .filter(|s| !matches!(s.item, Step::Tape(_)))
        .fold(String::new(), |mut all, s| {
            let _ = write!(all, "{:?}", s.item);
            all
        });
    let lines: Vec<u32> = (sc.setup.iter())
        .filter(|l| match &l.item {
            Setup::Card { zone: z, name, handle, flags, .. } => {
                let named = |w: &String| steps.contains(&format!("{w:?}"));
                *z == zone && flags.is_empty() && !named(name) && !handle.as_ref().is_some_and(named)
            }
            _ => false,
        })
        .map(|l| l.line)
        .collect();
    if lines.is_empty() {
        return None;
    }
    let other = if sc.uses_oracle() { REAL } else { STUB };
    let (mut a, mut b) = (String::new(), String::new());
    for (i, line) in text.lines().enumerate() {
        if line == "[setup]" {
            a += &format!("{other}\n");
            b += &format!("{other}\n");
        }
        a += &format!("{line}\n");
        let mut parts = line.splitn(3, '"');
        match (lines.contains(&(i as u32 + 1)), parts.next(), parts.nth(1)) {
            (true, Some(head), Some(tail)) => b += &format!("{head}\"Twin Card\"{tail}\n"),
            _ => b += &format!("{line}\n"),
        }
    }
    Some((a, b))
}

/// The scenarios are dealt to six parts (`corpus_a` to `corpus_f`) by a hash of their path, so a
/// scenario stays in its part when others are added. Each part is its own process and needs no run
/// of the corpus: every scenario passes (`proves.rs`, in `corpus`), so each is compared, but for
/// those with real cards where there is no card data.
const PARTS: u64 = 6;

fn part_of(path: &str) -> u64 {
    let byte = |h: u64, b: u8| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    path.bytes().fold(0xcbf2_9ce4_8422_2325, byte) % PARTS
}

#[test]
fn every_scenario_is_in_exactly_one_part() {
    let root = ledger::root().expect("repo root");
    let files = run::files(&root);
    let mut held = [0; PARTS as usize];
    for p in &files {
        let path = p.strip_prefix(&root).unwrap_or(p).display().to_string();
        held[part_of(&path) as usize] += 1;
    }
    println!("parts: {held:?} of {} scenarios", files.len());
    assert_eq!(held.iter().sum::<usize>(), files.len());
    assert!(held.iter().all(|&n| n > 0), "a part is empty: {held:?}");
}

#[test]
fn no_seat_can_tell_two_games_apart_that_differ_in_hidden_cards_shard_a() {
    hidden_cards(0);
}

#[test]
fn no_seat_can_tell_two_games_apart_that_differ_in_hidden_cards_shard_b() {
    hidden_cards(1);
}

#[test]
fn no_seat_can_tell_two_games_apart_that_differ_in_hidden_cards_shard_c() {
    hidden_cards(2);
}

#[test]
fn no_seat_can_tell_two_games_apart_that_differ_in_hidden_cards_shard_d() {
    hidden_cards(3);
}

#[test]
fn no_seat_can_tell_two_games_apart_that_differ_in_hidden_cards_shard_e() {
    hidden_cards(4);
}

#[test]
fn no_seat_can_tell_two_games_apart_that_differ_in_hidden_cards_shard_f() {
    hidden_cards(5);
}

fn hidden_cards(part: u64) {
    let root = ledger::root().expect("repo root");
    let cards = gx_front::ogram::default_dir().is_some();
    let paths: Vec<String> = (run::files(&root).iter())
        .map(|p| p.strip_prefix(&root).unwrap_or(p).display().to_string())
        .filter(|p| part_of(p) == part)
        .collect();
    let jobs: Vec<(&str, Zone)> = (paths.iter())
        .flat_map(|p| [Zone::Library, Zone::Hand].map(|z| (p.as_str(), z)))
        .collect();
    let done = run::par_map(&jobs, run::threads(), |(path, zone)| {
        let text = std::fs::read_to_string(root.join(path)).expect("a scenario");
        if !cards && dsl::parse(&text).is_ok_and(|sc| sc.uses_oracle()) {
            return None;
        }
        let game = |t: &str| dsl::parse(t).unwrap_or_else(|e| panic!("{path}: {e:?}"));
        let other = texts(&text, *zone).map(|(a, b)| twin::compare(&game(&a), &game(&b)));
        // The scenario as it is, against itself with its hidden cards reordered and numbered
        // otherwise: once for each scenario.
        let own = (*zone == Zone::Library).then(|| twin::compare_reorders(&game(&text)));
        match (other, own) {
            (Some(mut c), Some(o)) => {
                (c.reorders, c.renumbers) = (o.reorders, o.renumbers);
                c.blobs += o.blobs;
                c.leak = c.leak.or(o.leak);
                Some(c)
            }
            (c, o) => c.or(o),
        }
    });
    let (mut games, mut hidden, mut reorders, mut parted, mut leaks) = (0, 0, 0, 0, Vec::new());
    let mut renumbers = 0;
    for ((path, zone), c) in jobs.iter().zip(done) {
        let Some(Compared {
            hidden: h,
            reorders: r,
            renumbers: n,
            parted: p,
            leak,
            ..
        }) = c
        else {
            continue;
        };
        games += usize::from(h > 0 || r > 0);
        hidden += h;
        reorders += r;
        renumbers += n;
        parted += usize::from(p);
        if let Some((line, seat, what)) = leak {
            leaks.push(format!(
                "{path}: other cards, order or numbers in {zone:?}, line {line}, p{}: {what}",
                seat + 1
            ));
        }
    }
    println!(
        "twins: {} comparisons, {games} games, {hidden} seat blobs with a hidden card that differs, \
         {reorders} seat blob pairs across hidden reorders, {renumbers} across other numbers, \
         {parted} games parted",
        jobs.len()
    );
    assert!(games > 0, "no game had a hidden card that differs");
    assert!(reorders > 0, "no game compared seat blobs across hidden reorders");
    assert!(renumbers > 0, "no game compared seat blobs across other numbers");
    assert!(
        leaks.is_empty(),
        "{} game(s) show a seat something of a card it may not look at:\n{}",
        leaks.len(),
        leaks.join("\n")
    );
}

/// p1 draws, first in the turn, a card with miracle, or another card.
const DRAWN: &str = "scenario drawn
cites 702.94a
source cr-rule 702.94a
seats 4
format commander
def \"Asked\" oracle 78260893-c443-44c8-ab45-ce86ef347d98
def \"Twin Card\" oracle 61023b48-0433-4993-9534-308c08cef07e

[setup]
card p1 library \"$CARD\" as @m
card p1 library \"Filler Card\" x 9
card p2 library \"Filler Card\" x 9
card p3 library \"Filler Card\" x 9
card p4 library \"Filler Card\" x 9
turn p4 end
priority p4

[actions]
p4 pass-to p1 upkeep
p1 pass
p2 pass
p3 pass
p4 pass
";

/// That a player is asked about the card they just drew is theirs alone to know, and once they said
/// no the others have the state of a player who drew any other card (CR 402.3, 702.94a).
#[test]
fn a_question_about_a_drawn_card_is_not_shown_to_the_others() {
    let play = |card: &str, more: &str| {
        let text = format!("{}{more}", DRAWN.replace("$CARD", card));
        twin::seats(&dsl::parse(&text).expect("parses")).expect("plays")
    };
    let asked: Vec<bool> = play("Asked", "").iter().map(|s| s.1).collect();
    assert_eq!(asked, [true, false, false, false], "who sees the open question");
    let (no, other) = (play("Asked", "p1 choose 0\n"), play("Twin Card", ""));
    for seat in 1..4 {
        assert!(no[seat] == other[seat], "p{} can tell the two apart", seat + 1);
    }
}

/// p1 keeps a hand with a card that may begin the game on the battlefield, or with another card.
const OPENING: &str = "scenario opening
cites 103.6
source cr-rule 103.6
seats 4
format duel
start game
def \"Asked\" oracle 492e0e6c-8c27-4376-938b-f8a8b6205810
def \"Twin Card\" oracle 61023b48-0433-4993-9534-308c08cef07e

[setup]
card p1 library \"$CARD\" as @m
card p1 library \"Filler Card\" x 11
card p2 library \"Filler Card\" x 12
card p3 library \"Filler Card\" x 12
card p4 library \"Filler Card\" x 12
tape seating p1
tape shuffle p1 1 2 3 4 5 6 7 8 9 10 11 12
tape shuffle p2 1 2 3 4 5 6 7 8 9 10 11 12
tape shuffle p3 1 2 3 4 5 6 7 8 9 10 11 12
tape shuffle p4 1 2 3 4 5 6 7 8 9 10 11 12

[actions]
p1 keep
p2 keep
p3 keep
p4 keep
";

/// Only a player who holds such a card is asked about their opening hand, so that they are asked is
/// theirs alone to know, and once they said no the others have the state of a game in which nobody
/// was asked (CR 103.6, 400.2).
#[test]
fn a_question_about_an_opening_hand_is_not_shown_to_the_others() {
    let play = |card: &str, more: &str| {
        let text = format!("{}{more}", OPENING.replace("$CARD", card));
        twin::seats(&dsl::parse(&text).expect("parses")).expect("plays")
    };
    let asked: Vec<bool> = play("Asked", "").iter().map(|s| s.1).collect();
    assert_eq!(asked, [true, false, false, false], "who sees the open question");
    let (no, other) = (play("Asked", "p1 choose done\n"), play("Twin Card", ""));
    for seat in 1..4 {
        assert!(no[seat] == other[seat], "p{} can tell the two apart", seat + 1);
    }
}

/// CR 401.2 (#7825): p1 knows `@a`, `@b`, `@c` in p2's library; p2 scries 2
/// and sends `@a` to the bottom in one branch and `@b` in the other. Comparing
/// p1's exported copy before and after reveals nothing about which card went to
/// the bottom: p1's post-scry copies are byte-identical while p2's differ.
#[test]
fn a_scry_to_the_bottom_gives_p1_the_same_exported_copy_whichever_card_went() {
    use gx_blob::StoreCodec as _;
    let root = gx_scenario::ledger::root().expect("repo root");
    let text_a = std::fs::read_to_string(
        root.join("scenarios/401/a-real-scry-that-sends-one-of-two-to-the-bottom-hides-which.scn"),
    )
    .expect("scenario");
    let text_b = text_a.replace("p2 choose @a", "p2 choose @b");
    assert_ne!(text_a, text_b, "the two scry choices differ");
    let before_text = text_a.split("p2 choose @a").next().expect("prefix");
    let before = twin::seats(&dsl::parse(before_text).expect("parses")).expect("before scry");
    let after_a = twin::seats(&dsl::parse(&text_a).expect("parses")).expect("branch a");
    let after_b = twin::seats(&dsl::parse(&text_b).expect("parses")).expect("branch b");
    assert_ne!(before[0].0, after_a[0].0, "scry changed p2's library");
    assert_eq!(
        after_a[0].0, after_b[0].0,
        "p1's exported copy must not distinguish whether @a or @b went to the bottom"
    );
    assert_ne!(after_a[1].0, after_b[1].0, "p2 sees which card went to the bottom");
    // Post-scry copy (L0) decodes cleanly.
    let mut g = Box::new(gx_state::store::n4::Store::EMPTY);
    g.decode(&after_a[0].0).expect("post-scry copy decodes");
}

/// #7825: in `608/a-real-look-exiles-two-cards-for-an-opponent-to-take-one`,
/// `Resolve` registers stay hidden for every seat (including the asked player),
/// `StoreCodec::decode` refuses the mid-resolution redacted copy with
/// `CodecError::Invalid(Invalid::RedactedResolve)`, and `gx-core::control`
/// refuses to play on from it (`StepError::RedactedResolve`) even when loaded
/// via `decode_view`.
#[test]
fn mid_resolution_redacted_copy_hides_registers_and_refuses_to_play_on() {
    use gx_blob::{CodecError, Invalid, StoreCodec as _};
    use gx_core::control::{Env, StepError, StoreRng, apply, control_generation, step};
    use gx_state::event::emit::{DECISION_PENDING, RESOLVE_KIND, frame};
    use gx_state::journal::NoJournal;
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::d04_control_stack::FrameResolve;
    use gx_state::store::n4::{Derived, Store};

    struct EmptyProg;
    impl gx_view::ce::part::Program for EmptyProg {
        fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
            Default::default()
        }
    }

    let root = gx_scenario::ledger::root().expect("repo root");
    let text = std::fs::read_to_string(
        root.join("scenarios/608/a-real-look-exiles-two-cards-for-an-opponent-to-take-one.scn"),
    )
    .expect("scenario");
    let mid = text.split("p3 choose yes").next().expect("mid-resolution prefix");
    let copies = twin::seats(&dsl::parse(mid).expect("parses")).expect("plays to mid-res");
    for (seat, (blob, open)) in copies.iter().enumerate() {
        assert!(*open, "seat {seat}: decision is open mid-resolution");
        let mut store = Box::new(Store::EMPTY);
        assert_eq!(
            store.decode(blob),
            Err(CodecError::Invalid(Invalid::RedactedResolve)),
            "seat {seat}: decode must refuse mid-resolution redacted copy"
        );
        store.decode_view(blob).expect("decode_view");
        let mut at = usize::from(store.control.top);
        let mut saw_resolve = false;
        for _ in 0..store.control.depth {
            let kind = store.frames[at + frame::KIND];
            let below = u16::from_le_bytes([
                store.frames[at + frame::BELOW],
                store.frames[at + frame::BELOW + 1],
            ]);
            if kind == RESOLVE_KIND {
                saw_resolve = true;
                let r0 = at + core::mem::offset_of!(FrameResolve, regs);
                let r1 = at + core::mem::offset_of!(FrameResolve, iter);
                let aux = at + core::mem::offset_of!(FrameResolve, aux);
                assert!(store.frames[r0..r1].iter().all(|&b| b == 0), "seat {seat}: regs");
                assert_eq!(&store.frames[aux..aux + 4], &[0; 4], "seat {seat}: aux");
            }
            if below == frame::NONE_BELOW {
                break;
            }
            at = usize::from(below);
        }
        assert!(saw_resolve, "scenario must be mid-resolution");

        let (mut d, mut x) = (Box::new(Derived::ZERO), Box::new(Scratch::ZERO));
        let tag = control_generation(&mut *d);
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &EmptyProg, &mut *x);
        assert_eq!(
            apply::<NoJournal, (), Store, StoreRng>(&mut *store, &mut *d, &mut (), &mut env, tag, 0),
            Err(StepError::RedactedResolve),
            "seat {seat}: apply must refuse to play on"
        );
        store.control.flags &= !DECISION_PENDING;
        assert_eq!(
            step::<NoJournal, (), Store, StoreRng>(&mut *store, &mut *d, &mut (), &mut env),
            Err(StepError::RedactedResolve),
            "seat {seat}: step must refuse to advance"
        );
    }
}

/// The scenario with a card more in the hand of the player whose `card` starts in `zone`, set up before it in one
/// text and behind it in the other: the two games differ in which of two slots holds `card`.
fn beside(text: &str, card: &str, zone: Zone) -> Option<(String, String)> {
    let sc = dsl::parse(text).ok()?;
    let line = sc.setup.iter().find_map(|l| match &l.item {
        Setup::Card { zone: z, handle: Some(h), .. } if h == card && *z == zone => Some(l.line),
        _ => None,
    })?;
    let own = text.lines().nth(line as usize - 1)?;
    let player = own.split_whitespace().nth(1)?;
    let more = format!("card {player} hand \"Twin Card\"");
    let of = |first: &str, then: &str| {
        text.lines()
            .enumerate()
            .map(|(i, l)| match l {
                "[setup]" => format!("{}\n{l}\n", if sc.uses_oracle() { REAL } else { STUB }),
                _ if i as u32 + 1 == line => format!("{first}\n{then}\n"),
                _ => format!("{l}\n"),
            })
            .collect::<String>()
    };
    Some((of(&more, own), of(own, &more)))
}

/// CR 708.5, 400.2 (#7825): which of the cards of a hand lies face down is told by no number in the
/// copy of a seat that may not look at it, whatever names the card. Every scenario that casts a card
/// face down, foretells or plots one is played with it in one slot of the hand and in the next.
#[test]
fn no_seat_can_tell_which_card_of_a_hand_lies_face_down() {
    let root = ledger::root().expect("repo root");
    let cards = gx_front::ogram::default_dir().is_some();
    let mut jobs: Vec<(String, String, String)> = Vec::new();
    for p in run::files(&root) {
        let text = std::fs::read_to_string(&p).expect("a scenario");
        let mut down: Vec<&str> = (text.lines())
            .filter(|l| l.contains(" as face-down") || l.ends_with(" foretell"))
            .filter_map(|l| l.split_whitespace().nth(2)?.strip_prefix('@'))
            .collect();
        down.sort_unstable();
        down.dedup();
        if !cards && dsl::parse(&text).is_ok_and(|sc| sc.uses_oracle()) {
            continue;
        }
        let path = p.strip_prefix(&root).unwrap_or(&p).display().to_string();
        for (a, b) in down.iter().filter_map(|h| beside(&text, h, Zone::Hand)) {
            jobs.push((path.clone(), a, b));
        }
    }
    let done = run::par_map(&jobs, run::threads(), |(path, a, b)| {
        let game = |t: &str| dsl::parse(t).unwrap_or_else(|e| panic!("{path}: {e:?}"));
        twin::compare(&game(a), &game(b))
    });
    let (mut hidden, mut leaks) = (0, Vec::new());
    for ((path, ..), c) in jobs.iter().zip(done) {
        hidden += c.hidden;
        if let Some((line, seat, what)) = c.leak {
            leaks.push(format!("{path}: line {line}, p{}: {what}", seat + 1));
        }
    }
    println!("face down: {} games, {hidden} seat blobs", jobs.len());
    assert!(jobs.len() >= 40 && hidden > 200, "{} games, {hidden} seat blobs", jobs.len());
    assert!(leaks.is_empty(), "{} leak(s):\n{}", leaks.len(), leaks.join("\n"));
}

/// p1 shuffles four equal cards and manifests two of them, one after the other; `$THEN` follows.
const TWO_MANIFESTS: &str = "scenario two-manifests
cites 701.40e
source cr-rule 701.40e
seats 4
format commander
tag token
def \"Twin Veil\" sorcery cost {0} does \"SHUFFLE ctx.controller; MANIFEST r0, ctx.controller, #0; \
MANIFEST r1, ctx.controller, #0$THEN; RET\"
def \"Hidden Drake\" creature 3/3

[setup]
card p1 hand \"Twin Veil\" as @veil
$WATCH
card p1 library \"Hidden Drake\" x 4
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 main1
priority p1
tape shuffle p1 $TAPE

[actions]
p1 cast @veil
p1 pass
p2 pass
p3 pass
p4 pass
";

/// CR 701.40e, 708.6 (#7825): two cards manifested one right after the other came in an order that all saw, and a seat
/// that may not look at them may tell them apart by it and by whatever happened to one. Which hidden cards of the
/// library they are is told by none of that: whichever of the cards of the library the shuffle put on top and second,
/// every other seat gets one copy. The controller, who may look (708.5), gets another for each.
#[test]
fn two_cards_manifested_one_after_the_other_tell_nothing_of_their_slots() {
    let watch = "card p1 battlefield \"Stub Batch Enter Watch\" as @watch";
    let thens = [
        "",
        "; ADD_COUNTERS r0, #1, #1",
        "; ADD_COUNTERS r1, #1, #1",
        "; TAP r0",
        "; TAP r1",
        "; LINK r0, #0",
        "; LINK r0, #0; LINK r1, #0",
    ];
    for (then, watch) in thens.iter().flat_map(|t| [(t, ""), (t, watch)]) {
        let play = |tape: &str| {
            let text = TWO_MANIFESTS.replace("$THEN", then).replace("$WATCH", watch).replace("$TAPE", tape);
            twin::seats(&dsl::parse(&text).expect("parses")).expect("plays")
        };
        let one = play("1 2 3 4");
        for tape in ["2 1 3 4", "3 4 1 2", "4 3 2 1"] {
            let other = play(tape);
            assert!(one[0] != other[0], "{then} {watch} {tape}: p1 knows which cards they are");
            for seat in 1..4 {
                assert!(one[seat] == other[seat], "{then} {watch} {tape}: p{} can tell", seat + 1);
            }
        }
    }
}

/// CR 401.2, 708.5 (#7825): p2 scries two cards that p1 knew, and puts the top one face down onto
/// the battlefield. p1 knew both slots, and their copy does not tell which of the two lies there.
#[test]
fn a_scried_card_put_face_down_gives_p1_the_same_copy_whichever_it_is() {
    let root = ledger::root().expect("repo root");
    let board = "scenarios/401/a-real-scry-that-sends-one-of-two-to-the-bottom-hides-which.scn";
    let text = std::fs::read_to_string(root.join(board)).expect("scenario");
    let setup = "def \"Swap Shard\" oracle 70dc830e-d05b-4fc7-88dd-879e140b3fbf\n\n[setup]\n\
                 card p2 battlefield \"Moss Bear\" as @bear\ncard p1 hand \"Swap Shard\" as @shard\n\
                 mana p1 {U}{U}{U}\n";
    let more = "\n[actions]\np1 cast @shard target @bear\np1 pass\np2 pass\np3 pass\np4 pass\n";
    let play = |went: &str| {
        let text = text.replace("[setup]\n", setup).replace("p2 choose @a", went) + more;
        // Which one p2 knows is theirs.
        let text = text.split("[expect]").map(|part| match part.split_once("[actions]") {
            Some((_, acts)) if !part.contains("[setup]") => format!("[actions]{acts}"),
            Some(_) => part.to_owned(),
            None => String::new(),
        });
        twin::seats(&dsl::parse(&text.collect::<String>()).expect("parses")).expect("plays")
    };
    let (a, b) = (play("p2 choose @a"), play("p2 choose @b"));
    assert!(a[0] == b[0], "p1 can tell which card lies face down");
    assert!(a[1] != b[1], "p2 knows which");
}

/// CR 402.3, 702.94a (#7825): in the middle of the draws that take the place of one, the batch keeps a row about the
/// card just drawn, as it was in the library. No copy of a seat that may not look at the card tells by it which one it
/// is.
#[test]
fn no_seat_can_tell_which_card_a_replaced_draw_drew() {
    let root = ledger::root().expect("repo root");
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let boards = [
        "a-real-miracle-card-from-a-replaced-draw-is-not-discarded",
        "a-real-miracle-question-stands-between-the-two-draws-a-replacement-made",
        "a-real-miracle-question-stands-before-dredge-for-the-second-of-two-draws",
        "a-player-who-leaves-at-a-miracle-question-takes-the-draw-after-it-with-them",
    ];
    for board in boards {
        let file = root.join(format!("scenarios/702/{board}.scn"));
        let text = std::fs::read_to_string(file).expect("scenario");
        // What is left of the cards of a player who left is another matter.
        let text = text.split("[actions]\np1 concede").next().expect("the start");
        let (a, b) = beside(text, "m", Zone::Library).expect("a card in the library");
        let game = |t: &str| dsl::parse(t).unwrap_or_else(|e| panic!("{board}: {e:?}"));
        let c = twin::compare(&game(&a), &game(&b));
        println!("{board}: {} of {} seat blobs, {:?}", c.hidden, c.blobs, c.leak);
        assert!(c.hidden > 9, "{board}: {} seat blobs", c.hidden);
        assert!(c.leak.is_none(), "{board}: {:?}", c.leak);
    }
}

/// CR 402.3, 614.11 (#7825): a card is drawn and a later draw of the same batch has its player discard. Only that player
/// can tell whether the discarded card is the one just drawn or one held before: the copies of the others are the same.
#[test]
fn no_seat_can_tell_that_the_discarded_card_was_just_drawn() {
    let root = ledger::root().expect("repo root");
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let board = "a-real-card-drawn-and-then-discarded-by-one-replaced-draw";
    let text = std::fs::read_to_string(root.join(format!("scenarios/121/{board}.scn"))).expect("scenario");
    // Both cards start in the library. One goes to the hand first and the other is drawn: `@l0`, which is discarded,
    // is the one just drawn in the first game and the one held before in the second.
    let from = "card p1 hand \"Filler Card\" as @h2\n";
    let top = "card p1 library \"Filler Card\" as @l0\n";
    assert!(text.contains(from) && text.contains(top));
    let game = |held: &str| {
        let start = text.split("[expect]").next().unwrap_or_default();
        let start = start.replace(from, "").replace(top, &(from.replace(" hand ", " library ") + top));
        let start = start.replace("p1 activate @bell", &format!("p1 op MOVE {held} hand\np1 activate @bell"));
        dsl::parse(&start).unwrap_or_else(|e| panic!("{e:?}"))
    };
    let told = twin::told(&game("@h2"), &game("@l0")).expect("plays");
    for (seat, what) in told.iter().enumerate().skip(1) {
        assert!(what.is_empty(), "p{} can tell that the discarded card was just drawn: {what}", seat + 1);
    }
    assert!(!told[0].is_empty(), "p1 knows which of the two is in the hand");
}

/// CR 800.4g: p3 leaves while asked, p1 names p4, and p4 chooses for p3. p4 alone can tell two such numbers apart, not
/// p3, whose number it counts as.
#[test]
fn the_number_chosen_for_a_player_who_left_is_known_to_who_chose_it() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");
    let board = "scenarios/101/a-real-secret-number-chosen-for-a-player-who-left-counts-as-that-players.scn";
    let text = std::fs::read_to_string(root.join(board)).expect("scenario");
    let (before, _) = text
        .split_once("p4 choose 0\n")
        .expect("p4's answer for p3");
    let play = |n: u8| {
        let text = format!("{before}p4 choose {n}\n");
        twin::seats(&dsl::parse(&text).expect("parses")).expect("plays")
    };
    let apart = |a: Vec<_>, b: Vec<_>| [0, 1, 2, 3].map(|s: usize| a[s] != b[s]);
    assert_eq!(apart(play(0), play(200)), [false, false, false, true]);
}

/// CR 101.4: two games that differ only in the number p2 chose secretly. Right behind that answer, and until the last
/// player has answered, p2 alone can tell them apart; with the reveal everybody can.
#[test]
fn no_seat_can_tell_what_another_chose_secretly_before_all_is_revealed() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");
    let board = "scenarios/101/a-real-secret-number-that-all-choose-is-the-highest-and-the-lowest.scn";
    let text = std::fs::read_to_string(root.join(board)).expect("scenario");
    let (before, after) = text.split_once("p2 choose 3\n").expect("p2's answer");
    let after = after.split("[expect]").next().unwrap_or_default();
    let rest: Vec<&str> = after.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(rest, ["p3 choose 3", "p4 choose 3"]);
    for told in 0..=rest.len() {
        let play = |n: u8| {
            let more = rest[..told].join("\n");
            let text = format!("{before}p2 choose {n}\n{more}\n");
            twin::seats(&dsl::parse(&text).expect("parses")).expect("plays")
        };
        let (a, b) = (play(0), play(200));
        for seat in 0..4 {
            let same = a[seat] == b[seat];
            assert_eq!(same, seat != 1 && told < rest.len(), "p{}, {told} more answers", seat + 1);
        }
    }
}

/// CR 402.3, 400.7: p1 holds two equal cards, puts one of them back on top of the library, takes it back into the hand and
/// discards one. Only p1 can tell whether that is the one that was put back.
#[test]
fn no_seat_can_tell_that_the_discarded_card_had_been_put_back() {
    let game = |back: &str| {
        let text = format!(
            "scenario put-back-and-discarded\ncites 402.3\nsource cr-rule 402.3\nseats 4\nformat commander\ntag draw\n\n\
             [setup]\ncard p1 hand \"Filler Card\" as @a\ncard p1 hand \"Filler Card\" as @b\n\
             card p1 library \"Filler Card\" x 8\ncard p2 library \"Filler Card\" x 8\n\
             card p3 library \"Filler Card\" x 8\ncard p4 library \"Filler Card\" x 8\nturn p1 main1\npriority p1\n\n\
             [actions]\np1 op MOVE {back} library\np1 op MOVE {back} hand\np1 op DISCARD p1 1 0\np1 choose @a\n\n\
             [expect]\nzone @a graveyard\nzone @b hand\n"
        );
        dsl::parse(&text).unwrap_or_else(|e| panic!("{e:?}"))
    };
    let told = twin::told(&game("@a"), &game("@b")).expect("plays");
    for (seat, what) in told.iter().enumerate() {
        println!("p{}: {what}", seat + 1);
    }
    assert!(!told[0].is_empty(), "p1 knows which card was put back");
    assert!(told[1..].iter().all(String::is_empty), "{told:?}");
    if gx_state::mutant::LIVE {
        let wrong = twin::told_with_true_incarnation(&game("@a"), &game("@b")).expect("plays");
        for (i, what) in wrong[1..].iter().enumerate() {
            assert!(
                what.contains("INCARNATION") && what.contains("4 vs 2"),
                "wrong engine should leak incarnation to p{}, got: {what:?}",
                i + 2
            );
        }
    }
}

/// CR 402.3, 400.7 (#7953): one card is cycled twice with the first ability still on the stack,
/// moving between hand and library in between in one game and another card moving in the other.
/// Numbering by publicly observable links (not raw numeric neighbours) gives p2..p4 identical
/// copies; preserving raw numeric neighbours leaks `5 vs 4`.
#[test]
fn no_seat_can_tell_hidden_moves_between_two_cycles_of_one_card() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let game = |moved: &str| {
        let text = format!(
            "scenario twin-cycle\ncites 402.3\nsource cr-rule 402.3\nseats 4\nformat commander\n\
             tag oracle multiplayer\ndef \"Cyc\" oracle 07237694-b5d5-4c92-a429-55e343b8dd1c\n\n\
             [setup]\nautopay\ncard p1 hand \"Cyc\" as @a\ncard p1 hand \"Cyc\" as @b\nmana p1 {{4}}\n\
             card p1 library \"Filler Card\" x 8\ncard p2 library \"Filler Card\" x 8\n\
             card p3 library \"Filler Card\" x 8\ncard p4 library \"Filler Card\" x 8\n\
             turn p1 main1\npriority p1\n\n\
             [actions]\np1 activate @a discard @a\np1 op MOVE @a hand\n\
             p1 op MOVE {moved} library\np1 op MOVE {moved} hand\np1 activate @a discard @a\n\n\
             [expect]\nzone @a graveyard\n"
        );
        dsl::parse(&text).unwrap_or_else(|e| panic!("{e:?}"))
    };
    let (a, b) = (game("@a"), game("@b"));
    let told = twin::told(&a, &b).expect("plays");
    assert!(told[1..].iter().all(String::is_empty), "{told:?}");
    if gx_state::mutant::LIVE {
        let wrong =
            twin::told_with_mutant("seat-copy-keeps-raw-incarnation-neighbours", &a, &b)
                .expect("plays");
        for (i, what) in wrong[1..].iter().enumerate() {
            assert!(
                what.contains("INCARNATION") && what.contains("5 vs 4"),
                "wrong engine should leak gap to p{}, got: {what:?}",
                i + 2
            );
        }
    }
}

/// Two games that differ only in which of two equal cards, `@a` or `@b` for each `{moved}` in `play`, made a trip that
/// only p1 sees: no other player can tell them apart, and under the wrong engine each of them can.
fn a_hidden_trip_is_told_to_nobody_else(defs: &str, setup: &str, play: &str, wrong: &'static str) {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let library: String = (1..5)
        .map(|p| format!("card p{p} library \"Filler Card\" x 8\n"))
        .collect();
    let game = |moved: &str| {
        let text = format!(
            "scenario twin-hidden-trip\ncites 402.3\nsource cr-rule 402.3\nseats 4\nformat commander\n\
             tag oracle multiplayer\n{defs}\n[setup]\n{setup}{library}turn p1 main1\npriority p1\n\n\
             [actions]\n{}",
            play.replace("{moved}", moved)
        );
        dsl::parse(&text).unwrap_or_else(|e| panic!("{e:?}"))
    };
    let (a, b) = (game("@a"), game("@b"));
    let told = twin::told(&a, &b).expect("plays");
    assert!(told[1..].iter().all(String::is_empty), "{play}: {told:?}");
    if gx_state::mutant::LIVE {
        let told = twin::told_with_mutant(wrong, &a, &b).expect("plays");
        let all = told[1..].iter().all(|w| !w.is_empty());
        assert!(all, "{play}: {wrong} is not seen: {told:?}");
    }
}

/// CR 402.3, 400.7 (#7953): a permanent whose ability is on the stack goes to the hand. Then it, or another card with the
/// same name, goes into the library and comes back, and in the end the first one is discarded, put onto the battlefield or
/// still in the hand.
#[test]
fn no_seat_can_tell_what_a_returned_permanent_did_in_the_hand() {
    let defs = "def \"Ping\" oracle 5e961d15-5972-4e4b-9385-1cd7cd7c6bbe\n";
    let setup = "card p1 battlefield \"Ping\" as @a\ncard p1 hand \"Ping\" as @b\n";
    let ends = [
        "p1 op DISCARD p1 1 0\np1 choose @a\n",
        "p1 op MOVE @a battlefield\n",
        "",
    ];
    for end in ends {
        let play = format!(
            "p1 activate @a target p2\np1 op MOVE @a hand\np1 op MOVE {{moved}} library\np1 op MOVE {{moved}} hand\n{end}"
        );
        a_hidden_trip_is_told_to_nobody_else(defs, setup, &play, "seat-copy-names-what-was-in-a-hand");
    }
}

/// CR 402.3, 608.2h (#7953): an Aura that was cast from the hand is attached to a creature that leaves. When nothing asks
/// any more what the creature last was, the copy says nothing of the Aura that was on it.
#[test]
fn no_seat_can_tell_from_a_freed_last_known_row_what_an_aura_did_in_the_hand() {
    let defs = "def \"Host\" oracle 41129dc1-be88-4198-94f9-032817a79bc7\n\
                def \"Aura\" oracle 0b633017-bfdf-47cd-a60f-c93816b47e9c\n\
                def \"Door\" oracle 0214805d-d207-42da-a25f-2a8e1990904e\n";
    let setup = "card p1 battlefield \"Host\" as @g\ncard p1 hand \"Aura\" as @a\ncard p1 hand \"Aura\" as @b\n\
                 card p1 hand \"Door\" as @door\nautopay\nmana p1 {R}{R}{R}{W}{W}{W}{W}{W}\n";
    let pass = "p1 pass\np2 pass\np3 pass\np4 pass\n";
    let play = format!(
        "p1 op MOVE {{moved}} library\np1 op MOVE {{moved}} hand\np1 cast @a target @g\n{pass}\
         p1 activate @g target p2\np1 cast @door target @g\n{pass}{pass}"
    );
    a_hidden_trip_is_told_to_nobody_else(defs, setup, &play, "seat-copy-keeps-freed-spill");
}

/// CR 402.3, 614.6 (#7953): a creature that came from the hand explores, and another text is run in place of that. While
/// that text asks something, the event that waits names the creature by the number that the copy gives it.
#[test]
fn no_seat_can_tell_from_an_event_that_waits_what_its_creature_did_in_the_hand() {
    let defs = "def \"Warden\" oracle d80562c2-cf90-43a4-9721-28da40fdfeed\n\
                def \"Scout\" oracle ec3911c0-686f-4c78-838d-a683eed6c01c\n\
                def \"Twice\" oracle 0171861e-98d5-4e58-834f-899d8ad7acea\n";
    let setup = "card p1 battlefield \"Warden\"\ncard p1 hand \"Scout\" as @a\ncard p1 hand \"Scout\" as @b\n\
                 card p1 hand \"Twice\" as @c\nmana p1 {1}\n";
    let pass = "p1 pass\np2 pass\np3 pass\np4 pass\n";
    let play = format!(
        "p1 op MOVE {{moved}} library\np1 op MOVE {{moved}} hand\np1 op MOVE @c battlefield\n{pass}\
         p1 op MOVE @a battlefield\n{pass}\n[expect]\ndecision p1 choose\n"
    );
    a_hidden_trip_is_told_to_nobody_else(defs, setup, &play, "seat-copy-keeps-the-replaced-object");
}

/// The scenario with the hand and the library of player `p` last in the setup, and with the two the other way round: the
/// two games differ only in which of the same slots hold which of that player's cards.
fn other_slots(text: &str, p: u8) -> (String, String) {
    let (hand, library) = (format!("card p{p} hand "), format!("card p{p} library "));
    let of = |zone: &str| text.lines().filter(|l| l.starts_with(zone)).fold(String::new(), |all, l| all + l + "\n");
    let rest = |own: String| {
        let mut own = Some(own);
        text.lines()
            .filter(|l| !l.starts_with(&hand) && !l.starts_with(&library))
            .fold(String::new(), |all, l| {
                let before = own.take_if(|_| l.starts_with("turn ")).unwrap_or_default();
                all + &before + l + "\n"
            })
    };
    let (h, l) = (of(&hand), of(&library));
    (rest(h.clone() + &l), rest(l + &h))
}

/// CR 402.3, 800.4a (#7825): a player leaves while cards of their hand are picked or could be. The question that is open
/// does not say to the others which slots of theirs were in the hand.
#[test]
fn no_seat_can_tell_from_an_open_question_what_a_player_who_left_had_in_hand() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");
    for (board, left) in [
        ("101/a-real-offer-goes-on-without-an-opponent-who-leaves-when-asked", 3),
        ("800/a-choice-from-a-shown-hand-forgets-a-card-whose-owner-left", 3),
        ("800/a-target-who-leaves-at-the-choice-of-a-discard-leaves-it-undone", 2),
    ] {
        let text = std::fs::read_to_string(root.join(format!("scenarios/{board}.scn"))).expect("a scenario");
        let (a, b) = other_slots(&text, left);
        let (a, b) = (dsl::parse(&a).expect("parses"), dsl::parse(&b).expect("parses"));
        let apart = 1 << (left - 1);
        let c = twin::compare_but(&a, &b, apart);
        assert!(c.leak.is_none() && c.hidden > 0, "{board}: {c:?}");
        if gx_state::mutant::LIVE {
            let wrong = "seat-copy-keeps-the-picks-of-who-left";
            let c = twin::compare_but_with_mutant(wrong, &a, &b, apart);
            assert!(c.leak.is_some(), "{board}: the wrong engine is not seen");
        }
    }
}

/// CR 402.3, 601.2a (#7825): a player is asked which of two permissions they cast a card of their hand with. The card is
/// still in the hand, so nobody else can tell which one it is.
#[test]
fn no_seat_can_tell_which_card_a_question_about_permissions_is_for() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");
    let board = "scenarios/601/a-real-permission-is-named-before-a-free-cast-from-the-hand.scn";
    let text = std::fs::read_to_string(root.join(board)).expect("a scenario");
    let own = "card p1 hand \"C divination\" as @x\n";
    let (setup, _) = text.split_once("[expect]").expect("a check");
    let setup = setup.replace(own, &format!("{own}{}", own.replace("@x", "@z")));
    let game = |card: &str| {
        let text = setup.replace("cast @x ", &format!("cast {card} ")) + "[expect]\ndecision p1 choose\n";
        dsl::parse(&text).expect("parses")
    };
    let told = twin::told(&game("@x"), &game("@z")).expect("plays");
    assert!(!told[0].is_empty(), "p1 knows which");
    assert!(told[1..].iter().all(String::is_empty), "{told:?}");
}

/// Checks one live-play class for #7825: (1) twin stores with the source in different hidden slots
/// give every seat byte-identical copies at the split point after the source is shuffled into a
/// library; (2) the class's wrong engine leaks on every seat; (3) the seat's redacted copy loads
/// via `StoreCodec::decode` and plays on to the same final state as the full game.
fn check_hidden_ref_class(
    name: &str,
    full_text: &str,
    split_marker: &str,
    split_actions: usize,
    wrong: &'static str,
) {
    let split_text = full_text
        .split(split_marker)
        .next()
        .unwrap_or_else(|| panic!("{name}: missing split marker {split_marker:?}"));
    let (a_text, b_text) = other_slots(split_text, 1);
    let (a, b) = (
        dsl::parse(&a_text).unwrap_or_else(|e| panic!("{name} twin a: {e:?}")),
        dsl::parse(&b_text).unwrap_or_else(|e| panic!("{name} twin b: {e:?}")),
    );
    let told = twin::told(&a, &b).unwrap_or_else(|e| panic!("{name} told: {e}"));
    assert!(
        told.iter().all(String::is_empty),
        "{name}: hidden slot leaked at split point: {told:?}"
    );
    if gx_state::mutant::LIVE {
        let leaked = twin::told_with_mutant(wrong, &a, &b)
            .unwrap_or_else(|e| panic!("{name} mutant {wrong}: {e}"));
        assert!(
            leaked.iter().all(|w| !w.is_empty()),
            "{name}: wrong engine {wrong} must leak on every seat: {leaked:?}"
        );
    }
    // The same board against itself, numbered otherwise: the check that runs over the corpus.
    let one = dsl::parse(split_text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let c = twin::compare_reorders(&one);
    assert!(c.leak.is_none() && c.renumbers > 0, "{name}: {c:?}");
    if gx_state::mutant::LIVE {
        let c = twin::compare_reorders_with_mutant(wrong, &one);
        let by_numbers = c.leak.is_some() && c.renumbers > 0;
        println!("{name}: {by_numbers} {:?}", c.leak);
        assert!(by_numbers, "{name}: {wrong} is not seen: {c:?}");
    }
    let full = dsl::parse(full_text).unwrap_or_else(|e| panic!("{name} full: {e:?}"));
    twin::play_on_from_seat_copy(&full, split_actions, 1)
        .unwrap_or_else(|e| panic!("{name}: play-on from p2's seat copy failed: {e}"));
}

/// CR 400.2, 400.7, 401.2 (#7825): live-play proof for all five reference classes — waiting
/// trigger (`Pending`), stack ability (`Slot::stack_source` + `Lki::old`), delayed trigger
/// (`Delayed`), prevention shield (`Shield`), and lasting effect (`CeRecord`).
#[test]
fn hidden_pile_refs_across_all_classes_hide_slots_and_play_on() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");

    // 1. Waiting trigger (Pending::subject / Pending::source)
    let pending_scn = std::fs::read_to_string(root.join(
        "scenarios/701/a-discarded-creature-revealed-and-shuffled-away-is-still-a-creature-card.scn",
    ))
    .expect("pending scenario");
    check_hidden_ref_class(
        "pending",
        &pending_scn,
        "\n[expect]\nzone @big library",
        1,
        "seat-copy-skips-hidden-pending",
    );

    // 2. Stack ability (Slot::stack_source + Lki::old)
    let stack_scn = r#"scenario stack-source-shuffled-away
cites 400.2
source cr-rule 400.2
seats 4
format commander
def "Pinger" oracle 5e961d15-5972-4e4b-9385-1cd7cd7c6bbe
def "Haster" oracle 399770b9-eab7-4512-aa1d-65c5bd81094f

[setup]
card p1 hand "Pinger" as @src
card p1 battlefield "Haster" as @haste
tape shuffle p1 9 8 7 6 5 4 3 2 1
card p1 library "Filler Card" x 8
card p2 library "Filler Card" x 8
card p3 library "Filler Card" x 8
card p4 library "Filler Card" x 8
turn p1 main1
priority p1

[actions]
p1 op MOVE @src battlefield
p1 activate @haste target @src
p1 pass
p2 pass
p3 pass
p4 pass
p1 activate @src target p2
p1 op MOVE @src library
p1 op SHUFFLE p1

[expect]
zone @src library

[actions]
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
life p2 39
"#;
    check_hidden_ref_class(
        "stack_source",
        stack_scn,
        "\n[expect]\nzone @src library",
        9,
        "seat-copy-skips-hidden-stack-source",
    );

    // 3. Delayed trigger (Delayed::source)
    let delayed_scn = r#"scenario delayed-source-shuffled-away
cites 400.2
source cr-rule 400.2
seats 4
format commander
def "Copier" oracle a34b7416-cfe3-4a1e-a8c1-a3056b747519
def "Bear" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 hand "Copier" as @src
card p1 battlefield "Bear" as @bear
tape shuffle p1 9 8 7 6 5 4 3 2 1
card p1 library "Filler Card" x 8
card p2 library "Filler Card" x 8
card p3 library "Filler Card" x 8
card p4 library "Filler Card" x 8
turn p1 main2
priority p1

[actions]
p1 op MOVE @src battlefield
p1 activate @src target @bear
p1 pass
p2 pass
p3 pass
p4 pass
p1 op MOVE @src library
p1 op SHUFFLE p1

[expect]
tokens p1 1 creature

[actions]
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
tokens p1 0 creature
"#;
    check_hidden_ref_class(
        "delayed",
        delayed_scn,
        "\n[expect]\ntokens p1 1 creature",
        8,
        "seat-copy-skips-hidden-delayed",
    );

    // 4. Shield (Shield::source)
    let shield_scn = r#"scenario shield-source-shuffled-away
cites 400.2
source cr-rule 400.2
seats 4
format commander
def "Preventer" oracle 4d979fbf-5009-47a1-8d77-b1ce80bbe90d
def "Pinger" oracle 5e961d15-5972-4e4b-9385-1cd7cd7c6bbe
def "Haster" oracle 399770b9-eab7-4512-aa1d-65c5bd81094f

[setup]
card p1 hand "Preventer" as @src
card p1 battlefield "Pinger" as @ping
card p1 battlefield "Haster" as @haste
tape shuffle p1 9 8 7 6 5 4 3 2 1
card p1 library "Filler Card" x 8
card p2 library "Filler Card" x 8
card p3 library "Filler Card" x 8
card p4 library "Filler Card" x 8
turn p1 main1
priority p1

[actions]
p1 op MOVE @src battlefield
p1 activate @haste target @src
p1 pass
p2 pass
p3 pass
p4 pass
p1 activate @src target p2
p1 pass
p2 pass
p3 pass
p4 pass
p1 op MOVE @src library
p1 op SHUFFLE p1

[expect]
zone @src library

[actions]
p1 activate @ping target p2
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
life p2 40
"#;
    check_hidden_ref_class(
        "shield",
        shield_scn,
        "\n[expect]\nzone @src library",
        13,
        "seat-copy-skips-hidden-shield",
    );

    // 5. Lasting continuous effect (CeRecord::src)
    let ce_scn = r#"scenario ce-source-shuffled-away
cites 400.2
source cr-rule 400.2
seats 4
format commander
def "Switcher" oracle 019d0013-52fd-4261-9cc8-7efcee5a4616
def "Body" oracle b5aae2f9-ced6-41d3-9121-418831ef5b8f
def "Haster" oracle 399770b9-eab7-4512-aa1d-65c5bd81094f

[setup]
card p1 hand "Switcher" as @src
card p1 battlefield "Haster" as @haste
card p2 battlefield "Body" as @body
tape shuffle p1 9 8 7 6 5 4 3 2 1
card p1 library "Filler Card" x 8
card p2 library "Filler Card" x 8
card p3 library "Filler Card" x 8
card p4 library "Filler Card" x 8
turn p1 main1
priority p1

[actions]
p1 op MOVE @src battlefield
p1 activate @haste target @src
p1 pass
p2 pass
p3 pass
p4 pass
p1 activate @src target @body
p1 pass
p2 pass
p3 pass
p4 pass
p1 op MOVE @src library
p1 op SHUFFLE p1

[expect]
zone @src library

[actions]
p1 pass

[expect]
stats @body 5 4
"#;
    check_hidden_ref_class(
        "ce",
        ce_scn,
        "\n[expect]\nzone @src library",
        13,
        "seat-copy-skips-hidden-ce",
    );
}

/// CR 400.7, 607.2a, 708.5 (#7825): a card goes face down, and a row still names what it was before by the number all
/// saw. The row says no more than an earlier copy of the seat did, and the number is of the old object alone.
#[test]
fn a_name_of_what_a_face_down_card_was_is_one_the_seat_saw() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");
    for board in [
        "101/a-noncreature-card-in-a-graveyard-returns-face-down-as-a-land-under-a-creature-ban",
        "608/no-question-to-return-face-down-land-when-permanents-cannot-enter",
        "701/a-real-monk-and-the-top-card-come-back-as-two-unseen-creatures",
        "702/a-real-borrowed-creature-that-deals-damage-is-foretold-for-its-owner",
        "702/a-real-creature-that-deals-damage-becomes-foretold",
    ] {
        let text = std::fs::read_to_string(root.join(format!("scenarios/{board}.scn"))).expect("a scenario");
        let held = twin::past_names(&dsl::parse(&text).expect("parses"));
        assert!(matches!(held, Ok(n) if n > 0), "{board}: {held:?}");
    }
}

/// CR 406.3, 708.5 (#7825): cards that are put face down together are named by rows written in the order of their
/// slots. A seat that saw both cards gets the same copy whichever of the two had the lower slot, so neither their
/// numbers nor the order of the rows says which is which.
#[test]
fn rows_of_cards_put_face_down_together_do_not_say_which_is_which() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");
    let path = "scenarios/406/a-hand-exiled-face-down-for-a-turn-comes-back-with-a-card-at-the-end-step.scn";
    let text = std::fs::read_to_string(root.join(path)).expect("a scenario");
    let text = text.split("\n[expect]").next().expect("the actions until the hand is gone");
    let (bear, other) = ("card p1 hand \"Bear\" as @b\n", "card p1 hand \"Filler Card\" as @c\n");
    let was = "card p1 hand \"Bear\" as @b\ncard p1 hand \"Bear\" as @c\n";
    assert!(text.contains(was), "the board has changed");
    let play = |first: &str, second: &str| {
        let text = text.replace(was, &format!("{first}{second}"));
        twin::seats(&dsl::parse(&text).expect("parses")).expect("plays")
    };
    let (a, b) = (play(bear, other), play(other, bear));
    for (seat, (a, b)) in a.iter().zip(&b).enumerate() {
        assert!(a == b, "p{} can tell the two apart", seat + 1);
    }
}

/// CR 111.7, 701.24c (#7825): creatures and a token are shuffled into a library, and the token is no more. A card is in
/// the slot of the place it came to, so the slot that is free then says where in the library the token fell. The copies
/// say nothing else: two shuffles that put the token in one place give every seat one copy, whichever way the cards
/// went. The places of the others do not depend on the token's.
#[test]
fn a_token_shuffled_away_leaves_a_free_slot_that_tells_of_no_card() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = ledger::root().expect("repo root");
    let path = "scenarios/701/a-real-angel-shuffles-the-creature-it-fights-into-its-owners-library.scn";
    let text = std::fs::read_to_string(root.join(path)).expect("a scenario");
    let was = "tape shuffle p2 12 11 10 9 8 7 6 5 4 3 2 1";
    assert!(text.contains(was), "the board has changed");
    let base: Vec<u8> = (1..=12).rev().collect();
    let play = |tape: &[u8]| {
        let line = tape.iter().fold(String::from("tape shuffle p2"), |line, n| format!("{line} {n}"));
        twin::seats(&dsl::parse(&text.replace(was, &line)).expect("parses")).expect("plays")
    };
    let one = play(&base);
    // The entry of the tape that is the token's.
    let token = 10;
    for i in 0..base.len() {
        for j in i + 1..base.len() {
            let mut tape = base.clone();
            tape.swap(i, j);
            assert_eq!(play(&tape) == one, i != token && j != token, "entries {i} and {j}");
        }
    }
}

/// CR 400.2, 400.7: the sixth class, a link's 16-bit tag: what crewed a Vehicle, noted on each creature
/// as the tag of the Vehicle, which is then shuffled away. The Vehicle starts in the hand, so the twins give it
/// different slots. A program notes what crewed only if a card of it asks, as the unused third def does.
#[test]
fn a_link_tag_of_a_shuffled_card_hides_its_slot_and_plays_on() {
    let crew_scn = r#"scenario crewer-shuffled-away
cites 400.2
source cr-rule 400.2
seats 4
format commander
def "Old Crewed Barge" oracle 544c9ad2-86f9-483e-a53c-f64c8602c393
def "Crew Hand" oracle 05425f2f-7228-4bf5-8fe1-6fe99107e8e0
def "Stand-in Beaver" oracle 2a4b42b3-6a95-41e1-9741-b35723d8da73

[setup]
card p1 hand "Old Crewed Barge" as @hull
card p1 battlefield "Crew Hand" as @w
tape shuffle p1 9 8 7 6 5 4 3 2 1
card p1 library "Filler Card" x 8
card p2 library "Filler Card" x 8
card p3 library "Filler Card" x 8
card p4 library "Filler Card" x 8
turn p1 main1
priority p1

[actions]
p1 op MOVE @hull battlefield
p1 activate @hull
p1 choose @w
p1 pass
p2 pass
p3 pass
p4 pass
p1 op MOVE @hull library
p1 op SHUFFLE p1

[expect]
zone @hull library

[actions]
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
tapped @w
"#;
    check_hidden_ref_class(
        "link_tag",
        crew_scn,
        "\n[expect]\nzone @hull library",
        9,
        "seat-copy-skips-hidden-links",
    );
}

/// p1 cloaks a creature all have seen and the top two cards of the library, out of a shuffled pile; `$TAPE` draws.
const PILE: &str = "scenario shuffled-pile
cites 701.24a
source cr-rule 701.24a
seats 4
format commander
tag token oracle
def \"Curtain Trick\" oracle bac0fcee-9c1a-46b7-86c8-ffbfcc1e96de
def \"Ash Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
def \"Hidden Drake\" oracle 4caa8e68-e599-416f-b839-3d009569ff29
def \"Snap Back\" oracle 837182db-1bf3-4a2c-bd01-1af9d9873561

[setup]
card p1 hand \"Curtain Trick\" as @s
mana p1 {2}{U}{U}{G}{C}
card p1 battlefield \"Ash Bear\" as @g
card p1 library \"Hidden Drake\" as @a
card p1 library \"Snap Back\" as @b
card p1 library \"Filler Card\" x 6
card p2 library \"Filler Card\" x 6
card p3 library \"Filler Card\" x 6
card p4 library \"Filler Card\" x 6
turn p1 main1
priority p1
$TAPE
[actions]
p1 cast @s target @g
p1 pass
p2 pass
p3 pass
p4 pass
";

/// The cards of the battlefield, as the store holds them, in the order of the zone.
fn arrived(engine: &mut run::CoreEngine) -> Vec<u16> {
    let read = engine.inspect(|r, _| {
        let zone = gx_state::zone::battlefield(r.n);
        let header = gx_state::zone::header_of(r.index, zone).and_then(|h| r.zones.get(h));
        let header = header.expect("a battlefield");
        let (from, len) = (usize::from(header.start), usize::from(header.len));
        r.order[from..from + len]
            .iter()
            .map(|&s| r.slots[usize::from(s)].card)
            .collect()
    });
    read.expect("a game")
}

/// The order in which the pile of [`PILE`] arrives, its draws from `tape` or, without them, from `engine`.
fn pile_order(mut engine: run::CoreEngine, tape: &str) -> Vec<u16> {
    use gx_scenario::run::Engine;
    let sc = dsl::parse(&PILE.replace("$TAPE", tape)).expect("parses");
    engine.setup(&sc).map_err(|r| format!("{r:?}")).expect("sets up");
    for step in &sc.steps {
        if let Step::Act(act) = &step.item {
            engine.apply(act).map_err(|r| format!("{r:?}")).expect("plays");
        }
    }
    arrived(&mut engine)
}

/// CR 701.24a, 708.6 (#8145): the cards of a shuffled face-down pile arrive in the order drawn, not in that of their
/// old places: each of the six draws gives another order, no seat that may not look at them can tell one from
/// another, and the controller, who may (708.5), can.
#[test]
fn a_shuffled_pile_arrives_in_the_drawn_order_and_only_its_controller_can_tell() {
    if gx_front::ogram::default_dir().is_none() {
        println!("shuffled pile: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    }
    let tapes: Vec<String> = [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)]
        .iter()
        .map(|(a, b)| format!("tape pick 3 {a}\ntape pick 2 {b}\n"))
        .collect();
    let mut orders: Vec<Vec<u16>> = (tapes.iter())
        .map(|t| pile_order(run::CoreEngine::new(), t))
        .collect();
    orders.sort_unstable();
    orders.dedup();
    assert_eq!(orders.len(), 6, "every order of the three is reached: {orders:?}");
    let blobs = |t: &str| {
        twin::seats(&dsl::parse(&PILE.replace("$TAPE", t)).expect("parses")).expect("plays")
    };
    let one = blobs(&tapes[0]);
    for tape in &tapes[1..] {
        let other = blobs(tape);
        assert!(one[0] != other[0], "{tape}: p1 may look at them");
        for seat in 1..4 {
            assert!(one[seat] == other[seat], "{tape}: p{} can tell", seat + 1);
        }
    }
}

/// CR 701.24a (#8145): without scripted draws the order comes from the game's own chance: it varies with the seed,
/// and one seed gives it again.
#[test]
fn a_shuffled_pile_takes_its_order_from_the_seed() {
    if gx_front::ogram::default_dir().is_none() {
        println!("shuffled pile: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    }
    let of = |seed| pile_order(run::CoreEngine::with_rng_fallback(seed), "");
    let mut all: Vec<Vec<u16>> = (0..64).map(of).collect();
    assert!((0..8).all(|seed| of(seed) == all[seed as usize]), "one seed, one order");
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 6, "every order of the three comes up");
}
