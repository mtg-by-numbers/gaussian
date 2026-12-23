//! The scenario language: what the card table refuses, what it compiles, and
//! the mutant that breaks CR 115.5 (docs/hld/16-scenarios.md, "Card table",
//! "Failure modes").

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::engine::{Mutation, ScenarioProgram};
use gx_scenario::run::{self, CoreEngine, Outcome};

const SETUP: &str = "card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\n";

/// A two-seat scenario citing `cite`, with `defs`, `setup` and `body`.
fn text(cite: &str, defs: &str, setup: &str, body: &str) -> String {
    format!(
        "scenario t\ncites {cite}\nsource cr-rule {cite}\nseats 2\nformat duel\n{defs}\n\
         [setup]\n{setup}{SETUP}turn p1 main1\npriority p1\n{body}"
    )
}

fn go(cite: &str, defs: &str, setup: &str, body: &str, m: Mutation) -> Outcome {
    let t = text(cite, defs, setup, body);
    let sc = dsl::parse(&t).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(
        &sc,
        &Pin::parse(&format!("{cite}\n")),
        &mut CoreEngine::mutant(m),
    )
}

/// The parse error of a scenario with these `def` lines.
fn refused(defs: &str) -> String {
    match dsl::parse(&text("115.1c", defs, "", "")) {
        Ok(_) => panic!("{defs}: parsed"),
        Err(p) => p.msg,
    }
}

const WARD: &str = "def \"Hush Ward\" instant cost {U} target spell does \"EXILE r0; RET\"\n\
     def \"Spark Jab\" instant cost {R} target player does \"LOSE_LIFE r0, #3; RET\"";

/// CR 115.5: with another spell on the stack, the instant's target
/// decision lists that spell and not the instant itself (`offered target`,
/// `not-offered target`); the opposite expectation fails. The scenario
/// crate has no mutant for the engine's own self check (the ledger marks
/// 115.5 partial), so this is what keeps the word honest.
#[test]
fn a_spell_is_not_its_own_target() {
    let setup = "card p1 hand \"Hush Ward\" as @ward\ncard p2 hand \"Spark Jab\" as @jab\n\
                 mana p1 {U}\nmana p2 {R}\n";
    let body = |ward: &str| {
        format!(
            "[actions]\np1 pass\np2 cast @jab target p1\np2 pass\n\
             [actions]\np1 cast @ward\n[expect]\noffered target @jab\n{ward} target @ward\n\
             [actions]\np1 choose target @jab\n[expect]\ndecision p1 priority main1\n"
        )
    };
    let o = go("115.5", WARD, setup, &body("not-offered"), Mutation::None);
    assert_eq!(o, Outcome::Pass, "{o:?}");
    let o = go("115.5", WARD, setup, &body("offered"), Mutation::None);
    assert!(refusal(&o).contains("offered"), "{o:?}");
}

/// The first problem of a failed run.
fn refusal(o: &Outcome) -> String {
    match o {
        Outcome::Fail(ps) => ps.first().map(|p| p.msg.clone()).unwrap_or_default(),
        other => format!("{other:?}"),
    }
}

/// An `activate` resolves the face the engine resolves (CR 712.6d): a
/// transformed permanent whose front has no ability runs its back's, and an
/// index past the card's one ability is the engine's refusal, not a dry stop.
#[test]
fn activate_reads_the_face_shown() {
    let defs = "def \"Dusk Herald\" creature 1/1 back \"Night Herald\" layout transforming\n\
         def \"Night Herald\" creature 3/3 activated {T} \"GAIN_LIFE ctx.controller, #2; RET\"\n\
         def \"Moon Rite\" sorcery cost {G} target creature does \"SET_FACE r0, #1, #0; RET\"";
    let setup = "card p1 battlefield \"Dusk Herald\" as @h\ncard p1 hand \"Moon Rite\" as @rite\n\
                 mana p1 {G}\n";
    let cast = "[actions]\np1 cast @rite target @h\np1 pass\np2 pass\n";
    let body = format!("{cast}[actions]\np1 activate @h\np1 pass\np2 pass\n[expect]\nlife p1 22\n");
    assert_eq!(
        go("712.6d", defs, setup, &body, Mutation::None),
        Outcome::Pass
    );
    let body = format!("{cast}[actions]\np1 activate @h ability 5\n[expect]\nlife p1 22\n");
    let o = go("712.6d", defs, setup, &body, Mutation::None);
    assert!(refusal(&o).contains("not legal"), "{o:?}");
    let one =
        "def \"Spark Adept\" creature 1/4 activated {1} \"GAIN_LIFE ctx.controller, #1; RET\"";
    let setup = "card p1 battlefield \"Spark Adept\" as @adept\nmana p1 {1}\n";
    let body = "[actions]\np1 activate @adept ability 5\n[expect]\nlife p1 21\n";
    let o = go("602.2", one, setup, body, Mutation::None);
    assert!(refusal(&o).contains("not legal"), "{o:?}");
}

/// 16 "Handles": a handle follows its card to a hand, the stack, exile or the
/// battlefield only; a target naming a card that moved elsewhere is refused
/// (CR 400.7), and `choose target` takes exactly one argument.
#[test]
fn targets_name_live_objects_and_one_argument() {
    let defs = "def \"Spark Jab\" instant cost {R} target player does \"LOSE_LIFE r0, #3; RET\"";
    let setup = "card p1 battlefield \"Bramble Cub\" as @cub\ncard p1 hand \"Spark Jab\" as @jab\n\
                 mana p1 {R}\n";
    let gone = "[actions]\np1 op MOVE @cub graveyard\n[expect]\nzone @cub graveyard\n";
    let body = format!("{gone}[actions]\np1 cast @jab target @cub\n");
    let o = go("400.7", defs, setup, &body, Mutation::None);
    assert!(refusal(&o).contains("@cub is gone"), "{o:?}");
    let body =
        format!("{gone}[actions]\np1 cast @jab target p2\n[expect]\ndecision p1 priority main1\n");
    let o = go("400.7", defs, setup, &body, Mutation::None);
    assert_eq!(o, Outcome::Pass, "{o:?}");
    for rest in ["p2 p2", "@jab @jab", "@jab p2"] {
        let body =
            format!("[actions]\np1 cast @jab\np1 choose target {rest}\n[expect]\nlife p2 20\n");
        let o = go("115.1", defs, setup, &body, Mutation::None);
        assert!(refusal(&o).contains("choose target"), "{rest}: {o:?}");
    }
}

/// A cost part chooses 1 to 15 objects, and an ability has at most 15
/// cost parts (the Activate frame's 4-bit counts).
#[test]
fn cost_counts_fit_the_engine() {
    let base = "def \"Pit Idol\" artifact activated {1} \"RET\"";
    let m = refused(&format!("{base} cost sacrifice 16 \"creature\""));
    assert!(m.contains("1 to 15"), "{m}");
    let m = refused(&format!("{base} cost discard 0"));
    assert!(m.contains("1 to 15"), "{m}");
    let legs = " cost pay life 1".repeat(16);
    let m = refused(&format!("{base}{legs}"));
    assert!(m.contains("at most 15 cost parts"), "{m}");
    let legs = " cost pay life 1".repeat(15);
    assert!(dsl::parse(&text("115.1c", &format!("{base}{legs}"), "", "")).is_ok());
}

/// A filter refuses more residual atoms than it holds (one kept free
/// on an ability's target) and a second context patch word.
#[test]
fn filters_refuse_what_they_cannot_hold() {
    let four = "where power<=3 where subtype Elf where subtype Elk where not-subtype Orc";
    let spell = format!("def \"Bog Snare\" instant cost {{B}} target creature {four}");
    assert!(dsl::parse(&text("115.1c", &spell, "", "")).is_ok());
    let m = refused(&format!("{spell} where another"));
    assert!(m.contains("holds 4"), "{m}");
    let ability =
        format!("def \"Spark Adept\" creature 1/1 activated {{1}} \"RET\" target creature {four}");
    let m = refused(&ability);
    assert!(m.contains("holds 3"), "{m}");
    let m = refused(
        "def \"Bog Snare\" instant cost {B} target creature where you-control where you-own",
    );
    assert!(m.contains("one of you-control"), "{m}");
    let m = refused(
        "def \"Dust Gale\" sorcery cost {1} does \"RET\" filter \"creature you-control opponent-controls\"",
    );
    assert!(m.contains("one of you-control"), "{m}");
}

/// Each pool filter takes `MAX_WORDS` words, so the second filter is
/// `#65` (`MAX_WORDS`) and `FilterResidualIgnored`, which shortens the first, leaves it
/// where it was.
#[test]
fn pool_filters_keep_their_offsets() {
    let defs = "def \"Dust Gale\" sorcery cost {1} does \"BATCH_OPEN; FOR_EACH_OBJ r0, #65, #4; DESTROY r0; NEXT #1; BATCH_CLOSE; RET\" filter \"creature power<=1\" filter \"creature opponent-controls\"\n\
                def \"Field Hound\" creature 2/2";
    let setup = "card p1 hand \"Dust Gale\" as @gale\ncard p1 battlefield \"Field Hound\" as @mine\n\
                 card p2 battlefield \"Field Hound\" as @a\nmana p1 {1}\n";
    let body = "[actions]\np1 cast @gale\np1 pass\np2 pass\n[expect]\nzone @a graveyard\nzone @mine battlefield\n";
    for m in [Mutation::None, Mutation::FilterResidualIgnored] {
        assert_eq!(go("109.5", defs, setup, body, m), Outcome::Pass, "{m}");
    }
}

/// F7: `choose target @h` follows the card to the stack, so a cast trigger
/// may target the spell that was cast.
#[test]
fn a_trigger_may_target_a_spell() {
    let defs = "def \"Rune Listener\" creature 1/1 triggered cast \"EXILE r0; RET\" target spell\n\
                def \"Spark Jab\" instant cost {R} target player does \"LOSE_LIFE r0, #3; RET\"";
    let setup = "card p1 battlefield \"Rune Listener\" as @l\ncard p1 hand \"Spark Jab\" as @jab\nmana p1 {R}\n";
    let body = "[actions]\np1 cast @jab target p2\n[expect]\ndecision p1 choose\n\
                [actions]\np1 choose target @jab\np1 pass\np2 pass\n\
                [expect]\nzone @jab exile\nlife p2 20\ndecision p1 priority main1\n";
    assert_eq!(
        go("601.2i", defs, setup, body, Mutation::None),
        Outcome::Pass
    );
}

/// The routine bands hold 1,024 rows each; one def more is refused.
#[test]
fn routine_bands_refuse_one_row_too_many() {
    let defs: String = (0..1025)
        .map(|i| format!("def \"Card {i}\" creature 1/1 activated {{1}} \"RET\"\n"))
        .collect();
    let sc = dsl::parse(&text("115.1c", &defs, "", "")).unwrap_or_else(|p| panic!("{p:?}"));
    let all: Vec<&dsl::Def> = sc.defs.iter().map(|d| &d.item).collect();
    let Err((i, msg)) = ScenarioProgram::new(&all, Mutation::None) else {
        panic!("1,025 defs built")
    };
    assert_eq!(i, 1024);
    assert!(msg.contains("1024"), "{msg}");
    assert!(ScenarioProgram::new(&all[..1024], Mutation::None).is_ok());
}

/// A transformed permanent has its back face's statics, not its front
/// face's (CR 712.6d).
#[test]
fn statics_follow_the_face() {
    let defs = "def \"Dusk Herald\" creature 1/1 back \"Night Herald\" layout transforming static pump +1/+1 this\n\
                def \"Night Herald\" creature 3/3\n\
                def \"Moon Rite\" sorcery cost {G} target creature does \"SET_FACE r0, #1, #0; RET\"";
    let setup = "card p1 battlefield \"Dusk Herald\" as @h\ncard p1 hand \"Moon Rite\" as @rite\nmana p1 {G}\n";
    let body = "[expect]\npower @h 2\n[actions]\np1 cast @rite target @h\np1 pass\np2 pass\n[expect]\npower @h 3\n";
    assert_eq!(
        go("712.6d", defs, setup, body, Mutation::None),
        Outcome::Pass
    );
}

/// A triggered ability's routine gets its set registers.
#[test]
fn a_trigger_gets_its_set_registers() {
    let defs = "def \"Herd Caller\" creature 1/1 triggered enters this \"SET_ADD s0, ctx.self, #0; COUNT_SET r3, s0, #0; GAIN_LIFE ctx.controller, r3; RET\"";
    let setup = "card p1 hand \"Herd Caller\" as @c\n";
    let body = "[actions]\np1 op MOVE @c battlefield\np1 pass\np2 pass\n[expect]\nlife p1 21\n";
    assert_eq!(
        go("603.2", defs, setup, body, Mutation::None),
        Outcome::Pass
    );
}

/// An ability index past a byte is refused, never wrapped to 0.
#[test]
fn an_ability_index_past_a_byte_is_refused() {
    let defs =
        "def \"Spark Adept\" creature 1/4 activated {1} \"GAIN_LIFE ctx.controller, #1; RET\"";
    let setup = "card p1 battlefield \"Spark Adept\" as @adept\nmana p1 {1}\n";
    let body = "[actions]\np1 activate @adept ability 256\n[expect]\nlife p1 21\n";
    let o = go("602.2", defs, setup, body, Mutation::None);
    let Outcome::Fail(ps) = o else {
        panic!("{o:?}")
    };
    assert!(ps.iter().any(|p| p.msg.contains("ability 256")), "{ps:?}");
}

/// F20: `adds` belongs to the open activated ability; after a `triggered`
/// word it is refused.
#[test]
fn adds_follows_the_open_ability() {
    let m = refused("def \"Ore Idol\" artifact adds {R}");
    assert!(
        m.contains("adds follows an activated or triggered ability"),
        "{m}"
    );
}

/// CR 702.1d: `with KEYWORD` compiles to a signature keyword literal (no
/// residual atom), rejects unknown keywords, and fails on
/// `FilterKeywordIgnored`.
#[test]
fn with_keyword_filter_uses_clause_literal() {
    let four = "where power<=3 where subtype Elf where subtype Elk where not-subtype Orc";
    let ok =
        format!("def \"Bog Snare\" instant cost {{B}} target creature {four} where with flying");
    assert!(dsl::parse(&text("702.1d", &ok, "", "")).is_ok());
    let m = refused(
        "def \"Sky Sweep\" sorcery cost {1} does \"RET\" filter \"creature with not-a-keyword\"",
    );
    assert!(m.contains("unknown keyword"), "{m}");
    let defs = "def \"Sky Sweep\" sorcery cost {1} does \"BATCH_OPEN; FOR_EACH_OBJ r0, #0, #4; DESTROY r0; NEXT #1; BATCH_CLOSE; RET\" filter \"creature opponent-controls with flying\"\n\
                def \"Ridge Hawk\" creature 1/1 keywords flying\n\
                def \"Burrow Mole\" creature 1/1";
    let setup = "card p1 hand \"Sky Sweep\" as @sweep\ncard p2 battlefield \"Ridge Hawk\" as @hawk\n\
                 card p2 battlefield \"Burrow Mole\" as @mole\nmana p1 {1}\n";
    let body = "[actions]\np1 cast @sweep\np1 pass\np2 pass\n[expect]\nzone @hawk graveyard\nzone @mole battlefield\n";
    assert_eq!(
        go("702.1d", defs, setup, body, Mutation::None),
        Outcome::Pass
    );
    let Outcome::Fail(ps) = go("702.1d", defs, setup, body, Mutation::FilterKeywordIgnored) else {
        panic!("FilterKeywordIgnored must fail the non-flying creature expectation");
    };
    assert!(
        ps.iter().any(|p| p.msg.contains("\"mole\"")),
        "expected mole failure, got {ps:?}"
    );
}

/// `ability "..."` names a stub: a name no stub table has is refused, for it
/// would give a card without the ability and a scenario that passes for
/// nothing. A stub that a wrong engine hides is a name like any other.
#[test]
fn an_ability_that_is_no_stub_is_refused() {
    let run = |stub: &str, m| {
        let defs = format!("def \"Lone Heron\" creature 1/1 ability \"{stub}\"");
        let setup = "card p1 battlefield \"Lone Heron\" as @a\n";
        go("115.5", &defs, setup, "[expect]\nzone @a battlefield\n", m)
    };
    let known = "Stub Death Watch";
    for m in [Mutation::None, Mutation::LeaveTriggersIgnored] {
        assert_eq!(run(known, m), Outcome::Pass, "{m:?}");
        let o = run("Stub Death Wach", m);
        assert!(refusal(&o).contains("unknown stub"), "{m:?}: {o:?}");
    }
}
