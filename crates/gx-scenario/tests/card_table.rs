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
    assert_eq!(a.fortify, ["{1}"]);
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

/// A `replacement` word fills one `ReplDef` the way the stub table fills its
/// own: a named definition (the two the M1 cards carry) or the general form
/// `KIND ROUTINE ARG affected=WORD [combat]`, and it refuses a zone move
/// (which names zone-move classes the form does not carry) and `combat` on a
/// kind that is not damage (CR 614.1, 615.1).
#[test]
fn a_replacement_word_parses() {
    use gx_view::repl_index::{filter, flags, qual, routine};
    let head = "scenario t\ncites 615.1\nsource cr-rule 615.1\nseats 2\n";
    let sc = dsl::parse(&format!(
        "{head}def \"Wall\" creature 3/3 replacement prevent-combat-damage-to-self\n\
         def \"Cleric\" creature 1/1 replacement gain-life-plus-one\n\
         def \"Well\" creature 0/4 replacement damage prevent all affected=source combat\n\
         def \"Pact\" creature 1/1 replacement gain-life add 2 affected=controller\n[setup]\n"
    ))
    .expect("replacement words parse");
    let wall = &sc.defs[0].item.repl.defs;
    assert_eq!(wall.len(), 1);
    assert_eq!(wall[0].flags, flags::PREVENTION);
    assert_eq!(wall[0].qualifier, qual::COMBAT);
    assert_eq!(wall[0].affected, filter::SELF);
    assert_eq!(
        (
            routine::form(wall[0].routine),
            routine::arg(wall[0].routine)
        ),
        (routine::PREVENT, routine::ALL)
    );
    let (cleric, well, pact) = (
        &sc.defs[1].item.repl.defs,
        &sc.defs[2].item.repl.defs,
        &sc.defs[3].item.repl.defs,
    );
    assert_eq!(cleric[0].affected, filter::YOU);
    assert_eq!(routine::form(cleric[0].routine), routine::ADD);
    assert_eq!(well[0].kind, gx_state::event::EventKind::DamageDealt);
    assert_eq!(well[0].qualifier, qual::COMBAT);
    assert_eq!(pact[0].qualifier, qual::ANY);
    assert_eq!(routine::arg(pact[0].routine), 2);
    for bad in [
        "replacement zone-move drop all affected=any",
        "replacement win-the-game drop all affected=any",
        "replacement gain-life add 2 controller",
        "replacement gain-life add 9999 affected=any",
        "replacement gain-life add 2 affected=any combat",
    ] {
        let t = format!("{head}def \"X\" creature 1/1 {bad}\n[setup]\n");
        assert!(dsl::parse(&t).is_err(), "{bad}");
    }
}

/// `replacement-routine` after `activated` or `triggered` binds to that
/// ability's routine id in `ScenarioProgram` without requiring a spell `cost`
/// (CR 615.1, 602.2, 603.3).
#[test]
fn replacement_routine_serves_activated_and_triggered_abilities() {
    use gx_scenario::run::engine::{Mutation, ScenarioProgram};
    use gx_view::ce::part::Program;
    use gx_view::repl_index::{filter, flags, qual};
    let head = "scenario t\ncites 615.1\nsource cr-rule 615.1\nseats 2\n";
    let text = format!(
        "{head}\
         def \"Sage\" creature 1/1 \
         activated {{0}} \"SHIELD #0, #65535, #0; RET\" replacement-routine damage prevent all affected=any combat \
         triggered enters this \"SHIELD #0, #65535, #0; RET\" replacement-routine damage prevent all affected=any combat\n\
         [setup]\n"
    );
    let sc = dsl::parse(&text).expect("ability replacement-routine parses");
    let defs: Vec<_> = sc.defs.iter().map(|s| &s.item).collect();
    let mut prog = ScenarioProgram::new(&defs, Mutation::None).expect("program builds");
    prog.bind(1, 0).expect("binds");
    assert!(prog.has_repl_routines());
    let ab = prog.ability(1, 0, 0).expect("activated ability");
    let tr = prog.trigger(1, 0, 0).expect("triggered ability");
    for r in [ab.effect.routine, tr.effect.routine] {
        let def = prog.repl_routine(r).expect("served by routine id");
        assert_eq!(def.qualifier, qual::COMBAT);
        assert_eq!(def.flags, flags::PREVENTION);
        assert_eq!(def.affected, filter::ANY);
        assert_eq!(def.source, filter::ANY);
    }
    assert!(prog.repl_routine(1).is_none(), "spell id has none");
    let pair = format!(
        "{head}def \"Pair\" creature 1/1 activated {{0}} \"SHIELD #0, #65535, #0; SHIELD #0, #65535, #1; RET\" \
         replacement-routine damage prevent all affected=source combat \
         replacement-routine damage prevent all affected=any combat from-recorded\n[setup]\n"
    );
    let sc = dsl::parse(&pair).expect("two created defs on one routine parse");
    let defs: Vec<_> = sc.defs.iter().map(|s| &s.item).collect();
    let mut prog = ScenarioProgram::new(&defs, Mutation::None).expect("program builds");
    prog.bind(1, 0).expect("binds");
    let r = prog.ability(1, 0, 0).expect("activated").effect.routine;
    let d0 = prog.repl_routine_at(r, 0).expect("def 0");
    let d1 = prog.repl_routine_at(r, 1).expect("def 1");
    assert_eq!((d0.affected, d0.source), (filter::SELF, filter::ANY));
    assert_eq!((d1.affected, d1.source), (filter::ANY, filter::SELF));
    assert!(prog.repl_routine_at(r, 2).is_none());
}

/// A def whose op text reads a this-turn tally with `GET_TALLY` keeps that
/// tally whole in the program's loop cap, whatever it is compared with; a def
/// without one masks it (CR 104.4b, 733.4, 500.4).
#[test]
fn a_def_reading_a_tally_keeps_it_whole() {
    use gx_scenario::run::engine::{Mutation, ScenarioProgram};
    use gx_view::ce::part::Program;
    let head = "scenario t\ncites 500.4\nsource cr-rule 500.4\nseats 2\n";
    let build = |does: &str| {
        let text = format!(
            "{head}def \"Counter\" creature 1/1 activated {{0}} \"{does}RET\"\n[setup]\n"
        );
        let sc = dsl::parse(&text).expect("parses");
        let defs: Vec<_> = sc.defs.iter().map(|s| &s.item).collect();
        *ScenarioProgram::new(&defs, Mutation::None)
            .expect("program builds")
            .tally_clamp()
    };
    let read = build("GET_TALLY r1, ctx.controller, #3; ");
    assert_eq!(read.of(3), u16::MAX);
    assert_eq!(read.of(2), 0);
    assert_eq!(build("").of(3), 0);
}
