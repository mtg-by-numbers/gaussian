//! The rad ability resolves once and leaves the stack (CR 122.1i, 608.2n; #6683), over generated
//! cases: the rad seat is each of four (so each pass order and each seat before it), it holds 1 to
//! 4 rad counters, the top of its library is one of five fixed rows of lands, creatures and
//! instants (one shorter than the counters, CR 701.17b), and none, one or two permanents exile an
//! instant card that would go to a graveyard. With two, the card's owner picks which applies to
//! each milled instant (CR 616.1), so the mill batch waits on a choice and the resolution comes
//! back after it; with none or one it ends at once. Another seat holds two rad counters, which do
//! nothing on this seat's turn.
//!
//! Each case's numbers come from [`model`], written from the rules and never from the engine: the
//! top min(counters, library) cards are milled; each nonland one among them, an instant exiled
//! instead included (a milled card is found where it went, CR 701.17c), costs 1 life and one rad
//! counter (122.1i). After the resolution the stack is empty and the active seat holds priority
//! in the same main phase (117.3b); one more round of passes changes nothing (608.2n). The wrong
//! engine `ResolvedObjectStaysOnStack` (the one exit of a resolution leaves the object on the
//! stack) fails every case on an `[expect]` fact.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::{self, engine::Mutation};
use gx_scenario::template::{Case, Verdict, judge};

/// The libraries' tops below the drawn card, top first: `L` a land, `C` a creature, `I` an
/// instant.
const TOPS: [&str; 5] = ["CLICL", "LLLLL", "IICCI", "ILCLI", "CI"];

/// What one case must end with, from the rules.
#[derive(Debug, PartialEq, Eq)]
struct Want {
    life: u32,
    rad: u32,
    graveyard: usize,
    exile: usize,
    library: usize,
    /// One replacement choice per milled instant when two replacements apply (CR 616.1).
    choices: usize,
}

/// The rules model (CR 122.1i, 701.17a, 701.17b, 701.17c, 614.1a, 616.1).
fn model(rad: u32, top: &str, pyres: u8) -> Want {
    let milled = &top.as_bytes()[..top.len().min(rad as usize)];
    let nonland = milled.iter().filter(|&&c| c != b'L').count() as u32;
    let instants = milled.iter().filter(|&&c| c == b'I').count();
    let exile = if pyres > 0 { instants } else { 0 };
    Want {
        life: 20 - nonland,
        rad: rad - nonland,
        graveyard: milled.len() - exile,
        exile,
        library: top.len() - milled.len(),
        choices: if pyres >= 2 { instants } else { 0 },
    }
}

fn card(c: u8) -> &'static str {
    match c {
        b'L' => "Filler Land",
        b'C' => "Field Hound",
        _ => "Quick Charm",
    }
}

/// One round of passes from seat `s` (four seats).
fn round(s: u8) -> String {
    (0..4)
        .map(|k| format!("p{} pass", (s - 1 + k) % 4 + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The case: seat `s` holds `rad` counters at its precombat main phase, its library's top is
/// `top`, and `pyres` permanents exile instant cards bound for a graveyard.
fn case(s: u8, rad: u32, top: &str, pyres: u8) -> (Case, Want) {
    let want = model(rad, top, pyres);
    let (prev, other) = ((s + 2) % 4 + 1, s % 4 + 1);
    let name = format!("rad-resolves-once-s{s}-r{rad}-{}-p{pyres}", top.to_lowercase());
    let mut setup = vec![format!("rad p{s} {rad}"), format!("rad p{other} 2")];
    // The first on the other seat, the second on the rad seat.
    for (i, seat) in [other, s].into_iter().take(usize::from(pyres)).enumerate() {
        setup.push(format!("card p{seat} battlefield \"Stand-in Pyre\" as @pyre{}", i + 1));
    }
    setup.push(format!("card p{s} library \"Field Hound\" as @drawn"));
    setup.extend(top.bytes().map(|c| format!("card p{s} library \"{}\"", card(c))));
    for p in (1..=4u8).filter(|&p| p != s) {
        setup.push(format!("card p{p} library \"Filler Land\" x 5"));
    }
    let picks = format!("\n\n[expect]\ndecision p{s} choose\n\n[actions]\np{s} choose @pyre1").repeat(want.choices);
    let facts = format!(
        "count p{s} stack 0\nlife p{s} {}\nrad p{s} {}\ncount p{s} graveyard {}\ncount p{s} exile {}\n\
         count p{s} library {}\nrad p{other} 2\ncount p{other} graveyard 0",
        want.life, want.rad, want.graveyard, want.exile, want.library
    );
    let text = format!(
        "# generated\nscenario {name}\ncites 122.1i 608.2n\nsource cr-rule 608.2n\nseats 4\nformat duel\n\
         tag counters mill\ndef \"Field Hound\" creature 2/2\ndef \"Filler Land\" land\n\
         def \"Quick Charm\" instant\n\
         def \"Stand-in Pyre\" enchantment replacement spell-cards-to-exile-instead\n\n\
         [setup]\n{}\nturn p{prev} end\npriority p{prev}\n\n\
         [actions]\np{s} pass-to p{s} main1\n\n\
         [expect]\ncount p{s} stack 1\nlife p{s} 20\nrad p{s} {rad}\ncount p{s} library {}\n\n\
         [actions]\n{}{picks}\n\n\
         [expect]\ndecision p{s} priority main1\n{facts}\n\n\
         [actions]\n{}\n\n\
         [expect]\n{facts}\n",
        setup.join("\n"),
        top.len(),
        round(s),
        round(s),
    );
    let case = Case {
        template: "rad-resolves-once".into(),
        name,
        text,
    };
    (case, want)
}

fn cases() -> Vec<(Case, Want)> {
    let mut out = Vec::new();
    for s in 1..=4 {
        for rad in 1..=4 {
            for top in TOPS {
                for pyres in 0..=2 {
                    out.push(case(s, rad, top, pyres));
                }
            }
        }
    }
    out
}

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    ledger::inputs(&root).expect("ledger inputs").pin
}

#[test]
fn the_model_reads_the_rule() {
    // Two counters over a creature then a land: one nonland, 1 life and one counter.
    let w = model(2, "CLICL", 0);
    assert_eq!((w.life, w.rad, w.graveyard, w.exile, w.library), (19, 1, 2, 0, 3));
    // Four over a library of two: both are milled (701.17b), both nonland.
    let w = model(4, "CI", 2);
    assert_eq!((w.life, w.rad, w.graveyard, w.exile, w.library, w.choices), (18, 2, 1, 1, 0, 1));
    // Lands only: nothing paid, nothing removed (122.1i).
    let w = model(3, "LLLLL", 1);
    assert_eq!((w.life, w.rad, w.graveyard, w.exile), (20, 3, 3, 0));
}

#[test]
fn every_case_resolves_once_and_leaves_the_stack() {
    let pin = pin();
    let all = cases();
    assert_eq!(all.len(), 4 * 4 * TOPS.len() * 3);
    assert!(all.iter().any(|(_, w)| w.choices > 0), "some case waits on a replacement choice");
    let bad: Vec<String> = all
        .iter()
        .filter_map(|(c, _)| match judge(c, &pin, &mut run::CoreEngine::new()) {
            Verdict::Pass => None,
            v => Some(format!("{}: {v:?}", c.name)),
        })
        .collect();
    assert!(bad.is_empty(), "{} of {} cases:\n{}", bad.len(), all.len(), bad.join("\n"));
}

#[test]
fn the_wrong_exit_fails_every_case() {
    if !gx_state::mutant::LIVE {
        return;
    }
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "ResolvedObjectStaysOnStack")
        .expect("the engine point is registered");
    let pin = pin();
    let all = cases();
    let survived: Vec<String> = all
        .iter()
        .filter_map(|(c, _)| match judge(c, &pin, &mut run::CoreEngine::mutant(m)) {
            Verdict::Finding(_) => None,
            v => Some(format!("{}: {v:?}", c.name)),
        })
        .collect();
    assert!(survived.is_empty(), "{} of {} cases:\n{}", survived.len(), all.len(), survived.join("\n"));
}
