//! A continuous effect with no stated end compiles to `ADD_EFFECT` with the
//! indefinite duration code, not the end-of-turn one (CR 611.2a, 611.2b).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, Zone};
use gx_prog::op::Opcode;

fn spell(duration: Duration) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration,
                changes: vec![Change::Times { power: 2, toughness: 2 }],
                on: Recipient::Target(0),
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// The duration operand of the routine's `ADD_EFFECT`.
fn duration_of(d: Duration) -> u16 {
    let row = compile(&spell(d), &Subtypes::default()).expect("compiles");
    let add = row
        .ops
        .iter()
        .find(|o| o.is(Opcode::AddEffect))
        .expect("an ADD_EFFECT");
    add.c
}

#[test]
fn indefinite_and_end_of_turn_write_different_duration_codes() {
    assert_eq!(duration_of(Duration::EndOfTurn), 1, "end of turn (514.2)");
    assert_eq!(duration_of(Duration::Indefinite), 0, "no end (611.2a)");
}

/// The code each variant must write. The match has no wildcard: a new
/// `Duration` fails to build here until it names its own code, so it is never
/// read as another one (CR 611.2a, 500.1).
fn code(d: Duration) -> u16 {
    match d {
        Duration::Indefinite => 0,
        Duration::EndOfTurn => 1,
        // `ce::dur::UNTIL_YOUR_NEXT_TURN`.
        Duration::UntilYourNextTurn => 5,
        // `ce::dur::WHILE_ON_BATTLEFIELD` (CR 611.2b).
        Duration::WhileSourceOnBattlefield => 3,
        // `ce::dur::WHILE_CONTROLLED` (CR 611.2b).
        Duration::WhileYouControlSource => 4,
        // `ce::dur::WHILE_TAPPED` (CR 611.2b).
        Duration::WhileSourceTapped => 8,
        // `ce::dur::WHILE_COUNTER` (CR 611.2b), the page counter's id 6 above it.
        Duration::WhileAffectedHasCounter(_) => 9 | 6 << 8,
        // `ce::dur::WHILE_PHASED_IN` (CR 611.2b, 702.26f).
        Duration::WhileSourcePhasedIn => 10,
        // `ce::dur::END_OF_COMBAT` (CR 511.2).
        Duration::EndOfCombat => 6,
        // `ce::dur::UNTIL_CAST` (CR 611.2a).
        Duration::UntilSourceCast => 11,
        // `ce::dur::WHILE_IN_EXILE` (CR 702.99c).
        Duration::WhileSourceInExile => 12,
        Duration::EndOfYourNextTurn => 13,
        // `ce::dur::WHILE_CONTROLLED_AND_TAPPED` (CR 611.2b).
        Duration::WhileYouControlTappedSource => 14,
        // `ce::dur::END_OF_COMBAT_OF` (CR 611.2a, 511.3).
        Duration::EndOfItsNextCombat => 15,
        // `ce::dur::UNTIL_PAID` (CR 116.2c, 611.2a).
        Duration::UntilPaid(_) => 19,
        // `ce::dur::DURING_NEXT_TURN_OF` (CR 611.2a), the register of its player above it.
        Duration::DuringNextTurnOf(_) => 20 | 1 << 8,
        // `ce::dur::DURING_ADDED_COMBAT` (CR 500.8, 611.2a).
        Duration::DuringAddedCombat => 21,
        // `ce::dur::WHILE_AFFECTED_TAPPED` (CR 611.2b).
        Duration::WhileAffectedTapped => 22,
        // `ce::dur::DURING_EXTRA_TURN` (CR 500.7, 611.2a).
        Duration::DuringExtraTurn => 23,
        // `ce::dur::UNTIL_STEP` (CR 611.2a), the end step's code 10 above it.
        Duration::UntilNextEndStep => 2 | 10 << 8,
    }
}

#[test]
fn every_duration_compiles_to_its_own_code() {
    let all = [
        Duration::EndOfTurn,
        Duration::Indefinite,
        Duration::UntilYourNextTurn,
        Duration::WhileSourceOnBattlefield,
        Duration::WhileYouControlSource,
        Duration::WhileSourceTapped,
        Duration::WhileAffectedHasCounter(gx_ir::effect::Counter::Page),
        Duration::WhileSourcePhasedIn,
        Duration::WhileYouControlTappedSource,
        Duration::UntilNextEndStep,
    ];
    let mut seen = Vec::new();
    for d in all {
        let got = duration_of(d);
        assert_eq!(got, code(d), "{d:?}");
        assert!(!seen.contains(&got), "{d:?} shares a code");
        seen.push(got);
    }
}

/// "During its controller's next turn" of a rule names that player's register; a value that would be found now and
/// hold later is refused (CR 611.2a, 611.2c).
#[test]
fn a_players_next_turn_takes_a_rule_and_no_value() {
    let d = Duration::DuringNextTurnOf(gx_ir::filter::PlayerRef::You);
    let mut card = spell(d);
    let no = compile(&card, &Subtypes::default()).err();
    assert_eq!(no.as_deref(), Some("engine:next turn effect changes"));
    let Ability::Spell(body) = &mut card.abilities[0] else {
        panic!("a spell")
    };
    let Effect::Continuous(x) = &mut body.effects[0] else {
        panic!("an effect")
    };
    x.changes = vec![Change::Rule(Box::new(gx_ir::rule::Rule::CantAttack))];
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let add = row.ops.iter().find(|o| o.is(Opcode::AddEffect));
    assert_eq!(add.expect("an ADD_EFFECT").c & 0xff, code(d) & 0xff);
}

/// "Until this card is cast from exile" is refused where the source is not in exile as the effect begins:
/// it would never end (CR 611.2a).
#[test]
fn until_the_source_is_cast_needs_a_source_in_exile() {
    let row = compile(&spell(Duration::UntilSourceCast), &Subtypes::default());
    assert_eq!(
        row.err().as_deref(),
        Some("engine:until cast of a card not in exile")
    );
}
