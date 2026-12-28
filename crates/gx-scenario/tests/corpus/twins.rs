//! What a seat gets never depends on a card it may not look at (CR 401.2, 402.3, 708.5): every
//! scenario of the corpus is played beside a twin of itself with other cards in the libraries, and
//! beside one with other cards in the hands, and each seat that has seen none of them must get the
//! same blob from both after every action (`run::engine::twin`).

use std::fmt::Write;

use super::runs;
use gx_scenario::dsl::{self, Setup, Step, Zone};
use gx_scenario::run::engine::twin::{self, Compared};
use gx_scenario::run::{self, Outcome};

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

#[test]
fn no_seat_can_tell_two_games_apart_that_differ_in_hidden_cards() {
    let (root, _, clean) = runs::clean();
    let jobs: Vec<(&str, Zone)> = clean
        .iter()
        .filter(|r| r.outcome == Outcome::Pass)
        .flat_map(|r| [Zone::Library, Zone::Hand].map(|z| (r.path.as_str(), z)))
        .collect();
    let done = run::par_map(&jobs, run::threads(), |(path, zone)| {
        let text = std::fs::read_to_string(root.join(path)).expect("a scenario");
        let (a, b) = texts(&text, *zone)?;
        let game = |t: &str| dsl::parse(t).unwrap_or_else(|e| panic!("{path}: {e:?}"));
        Some(twin::compare(&game(&a), &game(&b)))
    });
    let (mut games, mut hidden, mut parted, mut leaks) = (0, 0, 0, Vec::new());
    for ((path, zone), c) in jobs.iter().zip(done) {
        let Some(Compared { hidden: h, parted: p, leak, .. }) = c else { continue };
        games += usize::from(h > 0);
        hidden += h;
        parted += usize::from(p);
        if let Some((line, seat, what)) = leak {
            leaks.push(format!("{path}: other cards in {zone:?}, line {line}, p{}: {what}", seat + 1));
        }
    }
    println!("twins: {games} games, {hidden} seat blobs with a hidden card that differs, {parted} games parted");
    assert!(games > 0, "no game had a hidden card that differs");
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
