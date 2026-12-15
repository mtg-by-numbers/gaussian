//! A relation test of CR 707.2: on a four-seat board, a permanent that entered as a copy of card X
//! has what X itself has there. The board with the copier and the board with X in its place give
//! the same characteristics, the same replacement and trigger indexes and the same legal actions at
//! every seat's priority. Needs the pinned release (`.cards/oracle-grammar`).

gx_alloc::install!();

use gx_core::legal::operand::OBJECT_BASE;
use gx_scenario::dsl::{self, Action, Arg, Seat, Step, Verb, Zone};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{CoreEngine, Engine};
use std::collections::BTreeSet;
use gx_scenario::run::engine::views::RelationView;
use std::fmt::Write as _;

/// The copiers: a clone of a creature and a clone of an artifact or an enchantment, with their
/// mana (the compiled ones; "any permanent" has none yet).
const COPIERS: [(&str, &str); 2] = [
    ("42226b87-0746-4ebf-9fd0-108d508462af", "{3}{U}"),
    ("79a71fe5-38ce-4bb5-aea0-c9b9a856d397", "{1}{U}{U}"),
];

/// The scenario text: seat 1 holds the copier in hand (or `X` itself in play when `copier` is
/// false), seat 2 has `x`, seats 3 and 4 a bystander each, and seat 1 a plain creature (a lord's
/// "other creatures you control" needs one).
fn text(x: &str, by: [&str; 2], copier: Option<(&str, &str)>) -> String {
    let mut s = String::from("scenario t\ncites 707.2\nsource cr-rule 707.2\nseats 4\nformat commander\n");
    for (i, id) in [copier.map_or(x, |c| c.0), x, by[0], by[1]].iter().enumerate() {
        let _ = writeln!(s, "def \"Stand-in {i}\" oracle {id}");
    }
    // A plain creature of seat 1's own, for a lord's "other creatures you control".
    let _ = writeln!(s, "def \"Stand-in 4\" oracle {BEAR}");
    s.push_str("[setup]\n");
    if let Some((_, mana)) = copier {
        let _ = writeln!(s, "card p1 hand \"Stand-in 0\" as @new\nmana p1 {mana}");
    } else {
        s.push_str("card p1 hand \"Stand-in 1\" as @new\nmana p1 {9}{W}{W}{U}{U}{B}{B}{R}{R}{G}{G}\n");
    }
    s.push_str("card p2 battlefield \"Stand-in 1\" as @x\ncard p3 battlefield \"Stand-in 2\"\n");
    s.push_str("card p4 battlefield \"Stand-in 3\"\ncard p1 battlefield \"Stand-in 4\"\nturn p1 main1\npriority p1\n[actions]\n");
    // The card enters by the same road as the copier, so what an entry does (tapped, counters,
    // sickness) is the same on both boards.
    s.push_str("p1 cast @new\np1 pass\np2 pass\np3 pass\np4 pass\n");
    s
}

/// How a board went.
enum Built {
    /// The setup or an action was refused (not a permanent, say).
    Refused,
    /// The copier was not offered the card.
    NotOffered,
    /// The entry of the copy did something of its own.
    Noisy,
    /// The views at each seat's priority.
    Views(Vec<RelationView>),
}

/// Builds the board and reads each seat's priority; `x_slot` is the slot of the copied card.
fn build(src: &str, copier: bool, mutation: Option<Mutation>) -> Built {
    let sc = dsl::parse(src).expect("parses");
    let mut eng = mutation.map_or_else(CoreEngine::new, CoreEngine::mutant);
    if eng.setup(&sc).is_err() {
        return Built::Refused;
    }
    for step in &sc.steps {
        let Step::Act(a) = &step.item else { continue };
        if eng.apply(a).is_err() {
            return Built::Refused;
        }
    }
    if copier {
        let Some(Ok(p)) = eng.pending_choice() else { return Built::Refused };
        // The card in slot 1 (seat 2's, set up second) is the one the answer names.
        let want = OBJECT_BASE + 1;
        if !p.choices.contains(&want) {
            return Built::NotOffered;
        }
        let a = Action { seat: Seat(0), verb: Verb::Choose, args: vec![Arg::Int(i64::from(want))] };
        if eng.apply(&a).is_err() {
            return Built::Refused;
        }
    }
    if matches!(eng.pending_choice(), Some(Ok(_))) {
        return Built::Refused;
    }
    {
        // A card whose entry does something (a trigger on the stack, a card gone to a graveyard)
        // has no board to compare: setting X up on the battlefield skips that entry.
        let Some(Ok(r)) = eng.read() else { return Built::Refused };
        let quiet = r.zones.iter().all(|(z, _, objs)| {
            !matches!(z, Zone::Stack | Zone::Graveyard | Zone::Exile) || objs.is_empty()
        });
        if !quiet {
            return Built::Noisy;
        }
    }
    // The step ends: the mana pools empty (CR 500.5), whatever each card cost.
    for seat in 0..4u8 {
        let pass = Action { seat: Seat(seat), verb: Verb::Pass, args: vec![] };
        if eng.apply(&pass).is_err() {
            return Built::Refused;
        }
    }
    let mut out = Vec::new();
    for seat in 0..4u8 {
        match eng.relation_view() {
            Some(Ok(mut v)) => {
                // The five permanents only: a copier's entry also leaves its own stack objects.
                v.chars.truncate(5);
                // An entry names its source by slot and generation; the generation counts the
                // zones the card went through, the cast and the setup differ in it (CR 400.7).
                for e in v.trig_index.chunks_mut(16).take(v.s / 2) {
                    e[2..4].fill(0);
                }
                for e in v.repl_index.chunks_mut(16).take(v.s / 2) {
                    e[2..4].fill(0);
                }
                out.push(v);
            }
            _ => return Built::Refused,
        }
        if seat < 3 {
            let pass = Action { seat: Seat(seat), verb: Verb::Pass, args: vec![] };
            if eng.apply(&pass).is_err() {
                return Built::Refused;
            }
        }
    }
    Built::Views(out)
}

/// The oracle ids the corpus's scenarios define, sorted: real cards, each under a stand-in name.
fn ids(root: &std::path::Path) -> Vec<String> {
    let mut set = BTreeSet::new();
    let mut dirs = vec![root.join("scenarios")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "scn") {
                let t = std::fs::read_to_string(&p).unwrap_or_default();
                for l in t.lines().filter(|l| l.starts_with("def ")) {
                    if let Some((_, id)) = l.rsplit_once(" oracle ") {
                        set.insert(id.trim().to_string());
                    }
                }
            }
        }
    }
    set.into_iter().collect()
}

/// Cards whose static ability reaches other permanents, which the sample's cards may not have:
/// the lords the copy scenarios copy (the sample is every seventh card of a corpus that changes).
const LORDS: &[&str] = &["e3886fe8-9b76-4613-8891-4ec74657c087", "d236b3fc-0d3f-4d99-875d-e32a33fe5767"];

/// Cards that failed the comparison once, compared first whatever the sample reaches: a card with
/// subtypes and a static that reduces its boast cost (#5540: the two boards numbered its subtypes
/// differently, which the comparison read as a difference), and a card that enters with counters
/// if it was cast from a hand (the copier was cast, but its own program did not read where, so
/// the copy entered without them; CR 614.12, 601.2a).
const FIXED: &[&str] = &["06b77a80-4968-4385-960a-fb66bb4faa94", "0b7e950a-89e1-4ec4-94af-5af2f1252b12"];

/// Whether the sample takes the card: one in seven by a hash of its Oracle id (FNV-1a), so a card
/// that newly compiles or a scenario that is added moves no other card in or out.
fn sampled(id: &str) -> bool {
    let h = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    (h >> 32) % 7 == 0
}

/// A plain creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

/// How many cards the sample takes.
const SAMPLE: usize = 40;

/// Compares the sample on the engine (a wrong one when `mutation` is set): the cards compared and
/// the differences, each naming the card, its bystanders and the seat.
fn compare(mutation: Option<Mutation>, first: &[&str]) -> (usize, Vec<String>) {
    let root = ledger::root().expect("repo root");
    let all = ids(&root);
    // The cards `first` names are compared before the sample, whatever the corpus holds.
    let order: Vec<(usize, &String)> = first
        .iter()
        .filter_map(|f| all.iter().position(|a| a == f).map(|i| (i, &all[i])))
        .chain(all.iter().enumerate().filter(|(_, a)| sampled(a) && !first.contains(&a.as_str())))
        .collect();
    // Cards that do not set up on a battlefield, or that no copier is offered, are passed over.
    let (mut checked, mut diffs, mut seen) = (0, Vec::new(), 0);
    let (mut with_triggers, mut with_replacements) = (0, 0);
    for (i, x) in order {
        if checked >= SAMPLE {
            break;
        }
        let by = [&all[(i + 1) % all.len()], &all[(i + 2) % all.len()]];
        let real = build(&text(x, [by[0], by[1]], None), false, mutation);
        // The first copier that offers the card.
        let mut copy = Built::NotOffered;
        for c in COPIERS {
            copy = build(&text(x, [by[0], by[1]], Some(c)), true, mutation);
            if !matches!(copy, Built::NotOffered | Built::Noisy | Built::Refused) {
                break;
            }
        }
        seen += 1;
        let (Built::Views(r), Built::Views(c)) = (real, copy) else { continue };
        checked += 1;
        let live = |v: &RelationView, f: fn(&RelationView) -> &[u8]| {
            f(v).chunks(16).take(v.s / 2).any(|e| e[4..].iter().any(|&b| b != 0))
        };
        with_triggers += usize::from(live(&r[0], |v| &v.trig_index));
        with_replacements += usize::from(live(&r[0], |v| &v.repl_index));
        for (seat, (r, c)) in r.iter().zip(&c).enumerate() {
            if r != c {
                diffs.push(format!("{x} (bystanders {} {}) seat {}", by[0], by[1], seat + 1));
            }
        }
    }
    eprintln!("seen {seen}, compared {checked}, triggered {with_triggers}, replacing {with_replacements}");
    (checked, diffs)
}

fn has_cards() -> bool {
    let some = gx_front::ogram::default_dir().is_some();
    if !some {
        eprintln!("copy_relation: no .cards/oracle-grammar; skipped");
    }
    some
}

#[test]
fn a_copy_of_a_card_matches_the_card_on_a_four_seat_board() {
    if !has_cards() {
        return;
    }
    let (checked, diffs) = compare(None, FIXED);
    assert!(checked >= SAMPLE, "only {checked} cards were comparable");
    assert!(diffs.is_empty(), "{} differences:\n{}", diffs.len(), diffs.join("\n"));
}

/// The wrong engine that gives a copy the printed card's statics is caught by the same comparison.
#[test]
fn a_copy_that_has_the_printed_statics_differs_from_the_card() {
    if !has_cards() {
        return;
    }
    let m = Mutation::all()
        .map(|(m, _)| m)
        .chain(Mutation::scoped().map(|(m, _, _)| m))
        .find(|m| format!("{m:?}").contains("PrintedStatics"))
        .expect("the printed-statics mutation");
    let (_, diffs) = compare(Some(m), LORDS);
    assert!(!diffs.is_empty(), "the wrong engine was not told apart");
}
