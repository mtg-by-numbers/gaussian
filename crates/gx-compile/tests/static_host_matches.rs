//! "As long as enchanted creature is red" (CR 611.3a, 303.4): a static gated
//! on `StaticCond::HostMatches` compiles to the `HOST_MATCHES` code with the
//! host's filter beside the row, and refuses by name where the walk's read of
//! the host would not be final (CR 613.1, 613.8). Invented statics only (no
//! card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::{Amount, Change};
use gx_ir::arith::History;
use gx_ir::filter::{CardType, Colour, ColourAmong, Filter, PlayerRef, PlayerSet, Prop};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::spec::chars_field as cf;

fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    }
}

fn compile(change: Change, host: Filter) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::Attached,
        changes: vec![change],
        cond: Some(StaticCond::HostMatches(Box::new(host))),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

/// CR 611.3a, 105.1: the colour test rides beside the row under its own code,
/// with no count. A stub that dropped the condition fails the code; one that
/// dropped the filter fails the last assert.
#[test]
fn a_host_colour_is_its_own_code_with_its_filter() {
    let r = compile(pump(), Filter::Colour(Colour::R)).expect("compiles");
    assert_eq!(r.cond, cond::HOST_MATCHES);
    assert_eq!(r.arg, (0, 0));
    let f = r.cond_filter.expect("the host's filter rides on the row");
    assert_ne!(f.chars_reads & cf::CHARS_COLORS, 0);
}

/// CR 613.8: a static that changes types could change its own host test, so
/// it refuses rather than read a host the walk has not settled.
#[test]
fn a_host_test_on_a_type_change_refuses() {
    let add = Change::Cda(Box::new(Cda {
        change: CdaChange::AddTypes(vec![CardType::Artifact]),
        cda: false,
    }));
    assert_eq!(
        compile(add, Filter::Type(CardType::Creature))
            .err()
            .as_deref(),
        Some("engine:static host matches layer")
    );
}

/// CR 613.4: power is not final in layer 6, so a host test that reads it refuses. Its status is what
/// it is before any layer (CR 110.5), and the view walks again as it moves.
#[test]
fn a_host_test_reads_a_status_and_refuses_a_power() {
    let power = Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4));
    assert_eq!(
        compile(pump(), power).err().as_deref(),
        Some("engine:static host matches reads characteristic")
    );
    for status in [Filter::Tapped, Filter::Attacking, Filter::Blocking] {
        let r = compile(pump(), status).expect("compiles");
        assert_eq!(r.cond, cond::HOST_MATCHES);
        assert_ne!(r.cond_filter.expect("the filter rides on the row").self_reads, 0);
    }
}

/// CR 611.3a, 120.3: a test of the host's this-turn history compiles, and the
/// view decides it against the host's own flag.
#[test]
fn a_host_history_test_compiles_with_its_filter() {
    let r = compile(pump(), Filter::WasDealtDamageThisTurn).expect("compiles");
    assert_eq!(r.cond, cond::HOST_MATCHES);
    assert!(r.cond_filter.expect("the filter rides on the row").reads_turn_history());
}

/// CR 105.2, 611.3a: a filter does not count the colours of permanents, so a test against the most common one
/// inside a list, or against those of your creatures, refuses instead of never holding. Alone, the most
/// common one is a row of its own (`static_not`).
#[test]
fn a_host_test_against_counted_colours_in_a_filter_refuses() {
    let shared = || Filter::SharesColourAmong(ColourAmong::MostCommonPermanents);
    let yours = || Filter::SharesColourAmong(ColourAmong::YourCreatures);
    for f in [
        yours(),
        Filter::Not(Box::new(yours())),
        Filter::AllOf(vec![Filter::Type(CardType::Creature), shared()]),
    ] {
        assert_eq!(
            compile(pump(), f).err().as_deref(),
            Some("engine:static host matches common colour")
        );
    }
}

/// "An opponent was dealt damage this turn" is one row, which counts an opponent who left (CR 800.4i);
/// "an opponent has so much life" is a tree.
#[test]
fn a_turn_history_of_some_opponent_is_one_row() {
    let some = |c| {
        let s = StaticAbility {
            scope: Scope::This,
            changes: vec![pump()],
            cond: Some(StaticCond::Not(Box::new(StaticCond::SomePlayer(
                PlayerSet::Opponents(PlayerRef::You),
                Box::new(c),
            )))),
        };
        row(&s, &Subtypes::default(), &mut Vec::new())
    };
    let r = some(StaticCond::TurnHistory(History::DamageTaken, 1)).expect("compiles");
    assert_eq!((r.cond, r.arg.1), (cond::TURN_HISTORY, 1 | cond::NOT));
    // A tree the walk could decide, which a payment can change beside a cost that reads a size (#7780).
    assert_eq!(
        some(StaticCond::LifeAtLeast(10)).err().as_deref(),
        Some("engine:static tree changed by a payment (#7780)")
    );
}
