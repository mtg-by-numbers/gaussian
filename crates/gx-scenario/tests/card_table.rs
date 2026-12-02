//! The scenario card table and the verbs and expectations built on it
//! (docs/hld/16-scenarios.md, Data: "Card table"; CR 104.3a, 208, 601.2c,
//! 601.2h, 603.2c, 704.5f). `CoreEngine` arms the checking allocator around
//! every engine call and refuses an action that allocates, so each pass
//! below also proves zero allocations inside the engine.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, CoreEngine, Outcome};

fn pin() -> Pin {
    Pin::parse("119.5\n")
}

fn go(head: &str, setup: &str, body: &str) -> Outcome {
    let text = format!(
        "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n{head}\n[setup]\n{setup}\n\
         card p1 library \"Filler\" x 3\ncard p2 library \"Filler\" x 3\nturn p1 main1\n{body}"
    );
    let sc = dsl::parse(&text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &pin(), &mut CoreEngine::new())
}

/// A `def` line parses into types, supertypes, P/T, a stub ability and a spell.
#[test]
fn a_def_line_parses() {
    let sc = dsl::parse(
        "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
         def \"Queen of Reeds\" legendary creature 3/4 ability \"Stub Vanilla\"\n\
         def \"Jab\" instant cost {1}{R} target player does \"LOSE_LIFE r0, #3; RET\"\n[setup]\n",
    )
    .unwrap();
    let q = &sc.defs[0].item;
    assert_eq!(
        (q.types, q.supertypes, q.pt),
        (1 << 3, 1 << 1, Some((3, 4)))
    );
    assert_eq!(q.ability.as_deref(), Some("Stub Vanilla"));
    let j = &sc.defs[1].item;
    assert_eq!(j.targets, vec![dsl::TargetKind::Player]);
    for bad in [
        "def \"X\" 2/2\n",
        // A creature with a cost is a permanent spell; an effect is not its own.
        "def \"X\" creature cost {R} does \"RET\"\n",
        "def \"X\" creature does \"RET\"\n",
        "def \"X\" creature target player\n",
        "def \"X\" creature control-enchanted\n",
        "def \"X\" creature wings\n",
    ] {
        let t = format!("scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n{bad}[setup]\n");
        assert!(dsl::parse(&t).is_err(), "{bad}");
    }
}

/// `chars` reads the table: power and toughness (CR 208), and a 0-toughness
/// creature dies at the next check (CR 704.5f); an undefined card does not.
#[test]
fn chars_reads_the_card_table() {
    let o = go(
        "def \"Vole\" creature 2/0",
        "card p1 battlefield \"Vole\" as @v\ncard p1 battlefield \"Rock\" as @r",
        "[expect]\npower @v 2\ntoughness @v 0\n[actions]\np1 pass\n[expect]\nzone @v graveyard\nzone @r battlefield\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// `cast` pays from the scenario's pool and takes its targets (CR 601.2c,
/// 601.2h); `pool` and `decision` observe the result.
#[test]
fn cast_pays_from_the_pool() {
    let o = go(
        "def \"Jab\" instant cost {1}{R} target player does \"LOSE_LIFE r0, #3; RET\"",
        "card p1 hand \"Jab\" as @j\nmana p1 {R}{C}{G}",
        "[actions]\np1 cast @j target p2\n[expect]\npool p1 1\nzone @j stack\ndecision p1 priority main1\n\
         [actions]\np1 pass\np2 pass\n[expect]\nlife p2 17\nzone @j graveyard\n",
    );
    assert_eq!(o, Outcome::Pass);
    // Without the mana the cast is not offered (CR 601.2g: no dead end).
    let o = go(
        "def \"Jab\" instant cost {1}{R} target player does \"LOSE_LIFE r0, #3; RET\"",
        "card p1 hand \"Jab\" as @j",
        "[actions]\np1 cast @j target p2\n[expect]\nlife p2 20\n",
    );
    assert!(matches!(o, Outcome::Fail(_)), "{o:?}");
}

/// `op NAME @a @b` is one batch (03); `concede` leaves at once (CR 104.3a);
/// `decision none` holds once the game is over.
#[test]
fn batch_op_concede_and_no_decision() {
    let o = go(
        "",
        "card p2 battlefield \"Rock\" as @a\ncard p2 battlefield \"Rock\" as @b",
        "[actions]\np1 op DESTROY @a @b\n[expect]\ncount p2 graveyard 2\nevents ZoneMove 2\n\
         [actions]\np2 concede\n[expect]\nlost p2\ndecision none\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// A choice still open at the end that no `decision` expectation asserts
/// fails the run (16 "The run loop"); asserting it passes.
#[test]
fn an_open_choice_must_be_asserted() {
    let head = "def \"Queen\" legendary creature 2/2";
    let setup = "card p1 battlefield \"Queen\" as @a\ncard p1 battlefield \"Queen\" as @b";
    let o = go(
        head,
        setup,
        "[expect]\ndecision p1 choose\n[actions]\np1 op GAIN_LIFE p1 1\n[expect]\nlife p1 21\n",
    );
    assert!(matches!(o, Outcome::Fail(_)), "{o:?}");
    let o = go(head, setup, "[expect]\ndecision p1 choose\n");
    assert_eq!(o, Outcome::Pass);
}

/// `LandwalkAlways` makes landwalkers unblockable even when the defender has
/// no matching land, while leaving non-walkers blockable (CR 702.14c).
#[test]
fn landwalk_always_breaks_only_landwalkers() {
    use gx_scenario::run::engine::Mutation;
    let pin = Pin::parse("702.14c\n");
    let no_swamp = "scenario t\ncites 702.14c\nsource cr-rule 702.14c\nseats 2\n\
        def \"Fen Prowler\" creature 2/2 landwalk Swamp\n\
        def \"Ember Flat\" land subtype Mountain\n\
        def \"Reed Bear\" creature 2/2\n\
        [setup]\n\
        card p1 battlefield \"Fen Prowler\" as @walker\n\
        card p2 battlefield \"Ember Flat\"\n\
        card p2 battlefield \"Reed Bear\" as @bear\n\
        card p1 library \"Filler\" x 3\ncard p2 library \"Filler\" x 3\n\
        turn p1 begin-combat\n\
        [actions]\np1 pass\np2 pass\np1 attack @walker p2\np1 pass\np2 pass\n\
        [expect]\ndecision p2 blockers blockers\noffered block @bear @walker\n";
    let sc = dsl::parse(no_swamp).unwrap();
    assert_eq!(run::run(&sc, &pin, &mut CoreEngine::new()), Outcome::Pass);
    assert!(matches!(
        run::run(&sc, &pin, &mut CoreEngine::mutant(Mutation::LandwalkAlways)),
        Outcome::Fail(_)
    ));

    let with_swamp = "scenario t\ncites 702.14c\nsource cr-rule 702.14c\nseats 2\n\
        def \"Fen Prowler\" creature 2/2 landwalk Swamp\n\
        def \"Field Ox\" creature 2/2\n\
        def \"Murk Flat\" land subtype Swamp\n\
        def \"Reed Bear\" creature 2/2\n\
        [setup]\n\
        card p1 battlefield \"Fen Prowler\" as @walker\n\
        card p1 battlefield \"Field Ox\" as @ox\n\
        card p2 battlefield \"Murk Flat\"\n\
        card p2 battlefield \"Reed Bear\" as @bear\n\
        card p1 library \"Filler\" x 3\ncard p2 library \"Filler\" x 3\n\
        turn p1 begin-combat\n\
        [actions]\np1 pass\np2 pass\np1 attack @walker p2\np1 attack @ox p2\np1 pass\np2 pass\n\
        [expect]\ndecision p2 blockers blockers\nnot-offered block @bear @walker\noffered block @bear @ox\n";
    let sc = dsl::parse(with_swamp).unwrap();
    assert_eq!(
        run::run(&sc, &pin, &mut CoreEngine::mutant(Mutation::LandwalkAlways)),
        Outcome::Pass
    );
}

/// `fortification` and `fortify MANA` parse onto artifact defs and reject
/// non-artifacts, missing `fortification` and bad mana costs (CR 301.6, 702.67a).
#[test]
fn fortification_and_fortify_parse() {
    let head = "scenario t\ncites 702.67a\nsource cr-rule 702.67a\nseats 2\n";
    let sc = dsl::parse(&format!(
        "{head}def \"Stone Bastion\" artifact fortification fortify {{1}}\n[setup]\n"
    ))
    .expect("fortification with fortify parses");
    let a = &sc.defs[0].item.attach;
    assert_eq!(a.kind, 3);
    assert_eq!(a.fortify.as_deref(), Some("{1}"));
    for bad in [
        "def \"X\" land fortification fortify {1}\n",
        "def \"X\" artifact fortify {1}\n",
        "def \"X\" artifact equipment fortify {1}\n",
        "def \"X\" artifact fortification fortify {Q}\n",
    ] {
        let t = format!("{head}{bad}[setup]\n");
        assert!(dsl::parse(&t).is_err(), "{bad}");
    }
}
