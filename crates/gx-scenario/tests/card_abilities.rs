//! Activated abilities, X, modes and divided amounts in the scenario card
//! table, and the expectations that read them (docs/hld/16-scenarios.md,
//! Data: "Card table"; CR 601.2b, 601.2d, 602.1, 605.1a). `CoreEngine`
//! arms the checking allocator around every engine call and refuses an
//! action that allocates, so each pass also proves zero allocations.

gx_alloc::install!();

use gx_scenario::dsl::{self, Expect};
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, CoreEngine, Outcome};

const HEAD: &str = "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n";

/// `activated`, `adds`, `x`, `modes` and `divide` parse into the def.
#[test]
fn ability_and_announce_words_parse() {
    let sc = dsl::parse(&format!(
        "{HEAD}def \"Ember Stone\" artifact activated {{T}} \"ADD_MANA ctx.controller, k0; RET\" adds {{R}}\n\
         def \"Idol\" artifact activated {{2}}{{T}} \"DRAW ctx.controller, #1; RET\"\n\
         def \"Pulse\" sorcery cost {{R}} x modes 2 target player target player divide 3\n[setup]\n"
    ))
    .unwrap();
    let a = &sc.defs[0].item.activated[0];
    assert_eq!((a.cost.as_str(), a.tap, a.adds.len()), ("", true, 1));
    assert_eq!(sc.defs[1].item.activated[0].cost, "{2}");
    let p = &sc.defs[2].item;
    assert_eq!((p.x, p.modes, p.divide), (true, 2, 3));
    for bad in [
        "def \"A\" artifact adds {R}",
        "def \"A\" creature x",
        "def \"A\" instant target player divide 0",
        "def \"A\" instant modes 1",
        "def \"A\" artifact activated {Q} \"RET\"",
    ] {
        assert!(
            dsl::parse(&format!("{HEAD}{bad}\n[setup]\n")).is_err(),
            "{bad}"
        );
    }
}

/// `mode`, `share` and `library` parse with their handles.
#[test]
fn announce_and_library_expectations_parse() {
    let sc = dsl::parse(&format!(
        "{HEAD}[setup]\n[expect]\nmode @s 1\nshare @s 0 2\nlibrary p1 @a @b\n"
    ))
    .unwrap();
    let got: Vec<&Expect> = sc
        .steps
        .iter()
        .filter_map(|s| match &s.item {
            dsl::Step::Expect(e) => Some(e),
            _ => None,
        })
        .collect();
    assert_eq!(got.len(), 3);
    assert!(matches!(got[2], Expect::Library(_, hs) if hs.len() == 2));
}

/// A mana ability with priority skips the stack (CR 605.3b): the pool
/// holds its mana at once and the holder keeps priority; a second
/// activation of the tapped source is not legal.
#[test]
fn a_mana_ability_with_priority_adds_at_once() {
    let text = format!(
        "{HEAD}def \"Ember Stone\" artifact activated {{T}} \"ADD_MANA ctx.controller, k0; RET\" adds {{R}}\n\
         [setup]\ncard p1 battlefield \"Ember Stone\" as @s\ncard p1 library \"Filler\" x 3\n\
         card p2 library \"Filler\" x 3\nturn p1 main1\n\
         [actions]\np1 activate @s\n[expect]\npool p1 1\ncount p1 stack 0\ntapped @s\n\
         decision p1 priority main1\n"
    );
    let sc = dsl::parse(&text).unwrap();
    let pin = Pin::parse("119.5\n");
    assert_eq!(run::run(&sc, &pin, &mut CoreEngine::new()), Outcome::Pass);
    let again = format!("{text}[actions]\np1 activate @s\n[expect]\npool p1 1\n");
    let sc = dsl::parse(&again).unwrap();
    assert!(matches!(
        run::run(&sc, &pin, &mut CoreEngine::new()),
        Outcome::Fail(_)
    ));
}

/// CR 603.2c: reading `event-group` on a subject-less batch trigger (damage,
/// draw) is refused as `not-impl` naming 603.2c; an object-subject batch
/// trigger (`dies batch`) and a single-event trigger (`dies`) run (CR 603.2).
#[test]
fn event_group_on_subjectless_batch_trigger_is_not_impl() {
    let pin = Pin::parse("603.2c\n603.2\n");
    for trig in [
        "triggered combat-damage batch \"COUNT r0, #0; GAIN_LIFE ctx.controller, r0; RET\" filter \"event-group\"",
        "triggered draw batch \"COUNT r0, #0; GAIN_LIFE ctx.controller, r0; RET\" filter \"event-group\"",
    ] {
        let text = format!(
            "scenario t\ncites 603.2c\nsource cr-rule 603.2c\nseats 2\n\
             def \"Bell\" enchantment {trig}\n\
             [setup]\ncard p1 battlefield \"Bell\" as @b\nturn p1 main1\n\
             [expect]\nlife p1 20\n"
        );
        let sc = dsl::parse(&text).unwrap_or_else(|p| panic!("parse {trig}: {p:?}"));
        let o = run::run(&sc, &pin, &mut CoreEngine::new());
        let Outcome::NotImpl(ps) = o else {
            panic!("{trig}: expected NotImpl, got {o:?}");
        };
        assert!(
            ps.iter().any(|p| p.msg.contains("603.2c")),
            "{trig}: expected 603.2c in {ps:?}"
        );
    }
    for trig in [
        "triggered dies batch \"COUNT r0, #0; GAIN_LIFE ctx.controller, r0; RET\" filter \"event-group\"",
        "triggered dies \"COUNT r0, #0; GAIN_LIFE ctx.controller, r0; RET\" filter \"event-group\"",
    ] {
        let text = format!(
            "scenario t\ncites 603.2\nsource cr-rule 603.2\nseats 2\n\
             def \"Bell\" enchantment {trig}\n\
             [setup]\ncard p1 battlefield \"Bell\" as @b\nturn p1 main1\n\
             [expect]\nlife p1 20\n"
        );
        let sc = dsl::parse(&text).unwrap_or_else(|p| panic!("parse {trig}: {p:?}"));
        assert_eq!(run::run(&sc, &pin, &mut CoreEngine::new()), Outcome::Pass);
    }
}
