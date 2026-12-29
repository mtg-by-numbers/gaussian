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

/// The scenarios are dealt to three parts (`corpus_a` to `corpus_c`) by a hash of their path, so a
/// scenario stays in its part when others are added. Each part is its own process and needs no run
/// of the corpus: every scenario passes (`proves.rs`, in `corpus`), so each is compared, but for
/// those with real cards where there is no card data.
const PARTS: u64 = 3;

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
        match texts(&text, *zone) {
            Some((a, b)) => Some(twin::compare_with_reorders(
                &game(&a),
                &game(&b),
                *zone == Zone::Library,
            )),
            // A library-only scenario whose library cards are all named still gets the
            // two-copy hidden reorder check.
            None if *zone == Zone::Library => Some(twin::compare_reorders(&game(&text))),
            None => None,
        }
    });
    let (mut games, mut hidden, mut reorders, mut parted, mut leaks) = (0, 0, 0, 0, Vec::new());
    for ((path, zone), c) in jobs.iter().zip(done) {
        let Some(Compared {
            hidden: h,
            reorders: r,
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
        parted += usize::from(p);
        if let Some((line, seat, what)) = leak {
            leaks.push(format!(
                "{path}: other cards or reorder in {zone:?}, line {line}, p{}: {what}",
                seat + 1
            ));
        }
    }
    println!(
        "twins: {} comparisons, {games} games, {hidden} seat blobs with a hidden card that differs, \
         {reorders} seat blob pairs across hidden reorders, {parted} games parted",
        jobs.len()
    );
    assert!(games > 0, "no game had a hidden card that differs");
    assert!(reorders > 0, "no game compared seat blobs across hidden reorders");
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
