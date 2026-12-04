//! `gx-scenario::run::engine::mutant::cr2_damage`: the wrong engines of the
//! damage lane (CR 120.4a, 701.14a). Only this group's hook runs while its
//! mutation is active.

use super::hooks::Hooks;
use crate::run::engine::verbs::Kind;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr2Damage;
    /// The excess is the whole amount, not the part above lethal damage
    /// (CR 120.4a).
    ExcessIsTheWholeAmount,
    /// A `FIGHT_EACH` does nothing: the tokens made to fight never deal or
    /// take damage (CR 701.14a).
    FightEachNeverFights,
    /// Each token fights another of the tokens, not one of the creatures
    /// (CR 701.14a: "a different one of those creatures").
    FightEachPairsTheTokens,
    /// A spell's announced X is taken as 0, so the spell is cast for its
    /// printed cost and reads 0 wherever it asks for X (CR 107.3b).
    XAnnouncementReadAsZero,
    /// An effect that reads X reads 0: two reads of one announced value do
    /// not see it (CR 107.3i).
    XReadsZero,
    /// A quotient an effect computes rounds up, so 7 divided by 2 is 4
    /// (CR 107.1a).
    QuotientRoundsUp,
    /// No `ADD_MANA` of a mana ability or of an effect adds anything: the
    /// pool keeps what it had (CR 106.3).
    ManaProducedNowhere,
    /// An `ADD_MANA` that names no mana produces one colourless unit
    /// (CR 106.5).
    EmptyManaProducesOne,
    /// A spell's ability has no effect: the spell resolves and does nothing
    /// (CR 113.3a).
    SpellAbilityDoesNothing,
    /// An activated ability has no effect: it is activated and its effect
    /// does nothing (CR 113.3b).
    ActivatedAbilityDoesNothing,
    /// A triggered ability has no effect: it triggers and does nothing
    /// (CR 113.3c).
    TriggeredAbilityDoesNothing,
    /// A mana ability is an ordinary activated ability: it waits on the
    /// stack instead of resolving at once (CR 113.4, 605.3).
    ManaAbilityUsesStack,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ExcessIsTheWholeAmount, &["120.4a"]),
    (M::XAnnouncementReadAsZero, &["107.3b"]),
    (M::XReadsZero, &["107.3i"]),
    (M::QuotientRoundsUp, &["107.1a"]),
    (M::ManaProducedNowhere, &["106.3"]),
    (M::EmptyManaProducesOne, &["106.5"]),
    (M::SpellAbilityDoesNothing, &["113.3a"]),
    (M::ActivatedAbilityDoesNothing, &["113.3b"]),
    (M::TriggeredAbilityDoesNothing, &["113.3c"]),
    (M::ManaAbilityUsesStack, &["113.4"]),
];

/// This group's claim-scoped wrong engines: each fails only the one scenario
/// that builds the tokens a fight pairs, not the other scenarios citing 701.14a.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FightEachNeverFights,
        &["701.14a"],
        &["each-created-beast-fights-a-different-creature"],
    ),
    (
        M::FightEachPairsTheTokens,
        &["701.14a"],
        &["each-created-beast-fights-a-different-creature"],
    ),
];

impl Hooks for M {
    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::ExcessIsTheWholeAmount && code == Opcode::DealDamageExcess {
            regs[2] = regs[2].saturating_mul(2);
        }
        regs
    }

    /// [`M::XAnnouncementReadAsZero`]: the X announcement is answered 0, so
    /// the spell's cost and its effect both take X as 0 (CR 107.3b).
    fn choice(self, _index: u32, _count: u32, kind: Kind) -> Option<u32> {
        (self == M::XAnnouncementReadAsZero && kind == Kind::Announce).then_some(0)
    }

    /// [`M::FightEachNeverFights`]: `FIGHT_EACH` becomes a set clear of the
    /// same length. [`M::FightEachPairsTheTokens`]: `FIGHT_EACH s0, s1` reads
    /// the token set twice. [`M::XReadsZero`]: every read of the announced X
    /// loads 0. [`M::QuotientRoundsUp`]: a plain `DIV` rounds up.
    /// [`M::ManaProducedNowhere`]: every `ADD_MANA` statement goes.
    /// [`M::EmptyManaProducesOne`]: an `ADD_MANA` of no mana adds one
    /// colourless unit.
    fn text(self, t: &str) -> Option<String> {
        match self {
            M::FightEachNeverFights => Some(t.replace("FIGHT_EACH s0, s1", "SET_OP s1, s1, #0")),
            M::FightEachPairsTheTokens => Some(t.replace("FIGHT_EACH s0, s1", "FIGHT_EACH s0, s0")),
            M::XReadsZero => Some(t.replace("ctx.x", "#0")),
            M::QuotientRoundsUp => Some(t.replace("DIV r1, r1, #2", "DIV_UP r1, r1, #2")),
            M::ManaProducedNowhere => Some(
                t.split(';')
                    .filter(|s| !s.trim_start().starts_with("ADD_MANA "))
                    .collect::<Vec<_>>()
                    .join(";"),
            ),
            M::EmptyManaProducesOne => Some(t.replace(
                "ADD_MANA ctx.controller, #0",
                "MUL r0, #256, #256; ADD_MANA ctx.controller, r0",
            )),
            M::SpellAbilityDoesNothing => Some(t.replace("LOSE_LIFE r0, #3; ", "")),
            M::ActivatedAbilityDoesNothing => Some(t.replace("GAIN_LIFE ctx.controller, #5; ", "")),
            M::TriggeredAbilityDoesNothing => Some(t.replace("GAIN_LIFE ctx.controller, #7; ", "")),
            M::ManaAbilityUsesStack => Some(t.replace(
                "ADD_MANA ctx.controller, k0; RET",
                "DRAW ctx.controller, #0; ADD_MANA ctx.controller, k0; RET",
            )),
            M::ExcessIsTheWholeAmount | M::XAnnouncementReadAsZero => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    const X_FILE: &str = "107/x-is-zero-off-the-stack-and-chosen-on-cast.scn";
    const MANA_FILE: &str = "106/an-effect-and-a-mana-ability-each-produce-mana.scn";
    const NONE_FILE: &str = "106/an-undefined-mana-type-produces-nothing.scn";
    const ABILITY_FILE: &str = "113/what-each-ability-category-does.scn";

    /// The `[expect]` line a wrong engine of this group dies on.
    fn killed_in(file: &str, name: &str) -> (String, u32) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} not registered"));
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{name}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{name}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].msg.clone(), ps[0].line)
    }

    /// The `[expect]` line each wrong engine of the X family dies on.
    fn killed(name: &str) -> (String, u32) {
        killed_in(X_FILE, name)
    }

    /// CR 106.3: an `ADD_MANA` that adds nothing leaves the pool empty.
    #[test]
    fn a_mana_ability_that_adds_nothing_fails_the_pool_expectation() {
        let (msg, line) = killed_in(MANA_FILE, "ManaProducedNowhere");
        assert_eq!(line, 27, "{msg}");
        assert_eq!(msg, "expected Pool(Seat(0), 1), engine has pool 0");
    }

    /// CR 106.5: an `ADD_MANA` that names no mana produces no unit.
    #[test]
    fn an_empty_add_that_produces_one_fails_the_empty_pool() {
        let (msg, line) = killed_in(NONE_FILE, "EmptyManaProducesOne");
        assert_eq!(line, 24, "{msg}");
        assert_eq!(msg, "expected Pool(Seat(0), 0), engine has pool 1");
    }

    /// CR 113.3a: a spell's ability is what the spell does as it resolves.
    #[test]
    fn a_spell_ability_with_no_effect_fails_the_life_loss() {
        let (msg, line) = killed_in(ABILITY_FILE, "SpellAbilityDoesNothing");
        assert_eq!(line, 51, "{msg}");
        assert_eq!(msg, "expected Life(Seat(1), 17), engine has life 20");
    }

    /// CR 113.3b: an activated ability's effect resolves off the stack.
    #[test]
    fn an_activated_ability_with_no_effect_fails_the_life_gain() {
        let (msg, line) = killed_in(ABILITY_FILE, "ActivatedAbilityDoesNothing");
        assert_eq!(line, 69, "{msg}");
        assert_eq!(msg, "expected Life(Seat(0), 25), engine has life 20");
    }

    /// CR 113.3c: a triggered ability's effect resolves off the stack.
    #[test]
    fn a_triggered_ability_with_no_effect_fails_the_life_gain() {
        let (msg, line) = killed_in(ABILITY_FILE, "TriggeredAbilityDoesNothing");
        assert_eq!(line, 91, "{msg}");
        assert_eq!(msg, "expected Life(Seat(0), 32), engine has life 25");
    }

    /// CR 113.4: a mana ability resolves at once, so its mana is in the pool
    /// as the activation ends.
    #[test]
    fn a_mana_ability_on_the_stack_fails_the_pool_expectation() {
        let (msg, line) = killed_in(ABILITY_FILE, "ManaAbilityUsesStack");
        assert_eq!(line, 34, "{msg}");
        assert_eq!(msg, "expected Pool(Seat(0), 1), engine has pool 0");
    }

    /// CR 107.1a: a quotient the effect computes rounds down, so the wrong
    /// engine that rounds up gains one life too many.
    #[test]
    fn a_quotient_that_rounds_up_fails_the_life_expectation() {
        let (msg, line) = killed("QuotientRoundsUp");
        assert_eq!(line, 61, "{msg}");
        assert_eq!(msg, "expected Life(Seat(0), 23), engine has life 24");
    }

    /// CR 107.3b: the announced X is part of the spell's cost while it is on
    /// the stack, so a spell cast with X = 0 is a mana value 2 spell there.
    #[test]
    fn an_announced_x_read_as_zero_fails_the_stack_mana_value() {
        let (msg, line) = killed("XAnnouncementReadAsZero");
        assert_eq!(line, 40, "{msg}");
        assert_eq!(
            msg,
            "expected Ext(ExtFact { group: \"cr2_costs\", word: \"mana-value\", args: [Handle(\"pulse\"), Int(4)] }), engine has mana value 2"
        );
    }

    /// CR 107.3i: both reads of X in one effect see the announced value.
    #[test]
    fn an_x_that_reads_zero_fails_the_second_read() {
        let (msg, line) = killed("XReadsZero");
        assert_eq!(line, 50, "{msg}");
        assert_eq!(msg, "expected Life(Seat(1), 16), engine has life 20");
    }
}
