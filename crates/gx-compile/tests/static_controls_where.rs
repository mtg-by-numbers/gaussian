//! "As long as you control a [filter]" (CR 611.3a, 109.4): a static gated on
//! `StaticCond::ControlsWhere` compiles to the `CONTROLS_AT_LEAST` code with
//! an empty type mask and its filter beside the row, and refuses by name
//! where the walk's count would not be final (CR 613.1, 613.8). Invented
//! statics only (no card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, Prop, Relation};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::spec::chars_field as cf;

fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    }
}

/// "As long as you control two or more permanents that pass `f`".
fn gate(f: Filter) -> StaticCond {
    StaticCond::ControlsWhere {
        filter: Box::new(Filter::AllOf(vec![
            Filter::Permanent,
            f,
            Filter::Controller(Relation::You),
        ])),
        n: 2,
    }
}

fn compile(change: Change, f: Filter) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![change],
        cond: Some(gate(f)),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

fn wizard() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Subtype("Wizard".to_owned()),
    ])
}

/// CR 611.3a, 109.4: a subtype gate on a pump is the count code with no type
/// mask, the least count, and the compiled filter beside it. A stub that
/// dropped the gate (no condition) fails the code; one that dropped the
/// filter fails the last assert.
#[test]
fn a_subtype_gate_is_a_count_with_its_filter() {
    let r = compile(pump(), wizard()).expect("the gated static compiles");
    assert_eq!(r.cond, cond::CONTROLS_AT_LEAST);
    assert_eq!(r.arg, (0, 2));
    let f = r.cond_filter.expect("the gate's filter rides on the row");
    assert!(f.reads_subtypes());
}

/// An ungated static and a card-type count carry no gate filter.
#[test]
fn other_statics_carry_no_gate_filter() {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::ControlsAtLeast(CardType::Artifact, 3)),
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    assert_eq!(r.cond_filter, None);
}

/// CR 613.8: a gated static that changes types could change its own count,
/// so it refuses rather than read a count the walk has not settled.
#[test]
fn a_gate_on_a_type_change_refuses() {
    let add = Change::Cda(Box::new(Cda {
        change: CdaChange::AddTypes(vec![CardType::Artifact]),
        cda: false,
    }));
    let r = compile(add, wizard());
    assert_eq!(
        r.err().as_deref(),
        Some("engine:static controls where layer")
    );
}

/// CR 613.1c, 613.1d: a name is final before a type changes, so a count of names may add one; it may not
/// write a colour's or a control effect's layer without a rule of its own, and a mana value is as early.
#[test]
fn a_gate_on_names_may_change_a_type() {
    let named = || Filter::Named("Quiet Barge".to_owned());
    let st = Subtypes::default();
    st.set_card_names([("Quiet Barge", 3)]);
    let gated = |change| {
        let s = StaticAbility {
            scope: Scope::This,
            changes: vec![change],
            cond: Some(gate(named())),
        };
        row(&s, &st, &mut Vec::new())
    };
    let add = Change::Cda(Box::new(Cda {
        change: CdaChange::AddTypes(vec![CardType::Creature]),
        cda: false,
    }));
    let r = gated(add).expect("a count of names is final before layer 4");
    assert_eq!(r.cond, cond::CONTROLS_AT_LEAST);
    let f = r.cond_filter.expect("the filter rides on the row");
    assert_ne!(f.chars_reads & cf::CHARS_NAME, 0);
    assert!(gated(pump()).is_ok());
}

/// CR 613.11: a part of the rules layer may ask for a keyword, which layer 6 has settled; a part of layer 6
/// or 7 may not.
#[test]
fn a_gate_on_a_keyword_needs_a_rule() {
    let defends = || Filter::Keyword(Keyword::Defender);
    assert!(compile(Change::Rule(Box::new(Rule::IgnoreDefender)), defends()).is_ok());
    assert_eq!(
        compile(pump(), defends()).err().as_deref(),
        Some("engine:static controls where reads")
    );
}

/// CR 613.4: power is final only after layer 7, so a gate that reads it
/// refuses on a layer part; so does a combat-status test, which no gate refresh
/// follows. A tapped test compiles (CR 110.5): the layer walk is run again when a
/// status moves. A rules-layer part (CR 613.11) reads power final, so its gate may
/// compare it.
#[test]
fn a_gate_reading_power_or_status_refuses() {
    let power = Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4));
    assert_eq!(
        compile(pump(), power.clone()).err().as_deref(),
        Some("engine:static controls where reads")
    );
    assert_eq!(
        compile(pump(), Filter::Attacking).err().as_deref(),
        Some("engine:static controls where reads")
    );
    assert!(compile(pump(), Filter::Tapped).is_ok());
    assert!(compile(Change::Rule(Box::new(Rule::IgnoreDefender)), power).is_ok());
}

/// The row of a gate whose whole filter is `f`.
fn whole(f: Filter) -> StaticRow {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::ControlsWhere {
            filter: Box::new(f),
            n: 1,
        }),
    };
    row(&s, &Subtypes::default(), &mut Vec::new()).expect("the gate compiles")
}

/// CR 611.3a, 109.4: the gate's filter picks the controller, so an opponent
/// form and an either-controller form compile, each to its own filter; a
/// filter that names no controller is the "you" form, and means what the
/// explicit one does.
#[test]
fn the_gate_filter_picks_the_controller() {
    let of = |who: Option<Filter>| {
        let mut v = vec![Filter::Permanent, wizard()];
        v.extend(who);
        Filter::AllOf(v)
    };
    let yours = whole(of(Some(Filter::Controller(Relation::You))));
    let theirs = whole(of(Some(Filter::Controller(Relation::Opponent))));
    let either = whole(of(Some(Filter::AnyOf(vec![
        Filter::Controller(Relation::You),
        Filter::Controller(Relation::Opponent),
    ]))));
    assert_eq!(whole(of(None)).cond_filter, yours.cond_filter);
    assert_ne!(theirs.cond_filter, yours.cond_filter);
    assert_ne!(either.cond_filter, yours.cond_filter);
    assert_ne!(either.cond_filter, theirs.cond_filter);
    for r in [yours, theirs, either] {
        assert_eq!((r.cond, r.arg), (cond::CONTROLS_AT_LEAST, (0, 1)));
    }
}

/// CR 614.12: a static of layers 2 to 5 decides what its permanent is as it enters, so its condition
/// must be one that can be asked then; the same condition beside a later part compiles.
#[test]
fn a_type_change_under_a_condition_no_entering_permanent_is_asked_refuses() {
    let add = || {
        Change::Cda(Box::new(Cda {
            change: CdaChange::AddTypes(vec![CardType::Artifact]),
            cda: false,
        }))
    };
    let compiled = |change, cond| {
        let s = StaticAbility {
            scope: Scope::This,
            changes: vec![change],
            cond: Some(cond),
        };
        row(&s, &Subtypes::default(), &mut Vec::new()).map(|r| r.cond)
    };
    for cond in [StaticCond::SourceUntapped, StaticCond::HostControllerIsMonarch] {
        assert_eq!(
            compiled(add(), cond.clone()).err().as_deref(),
            Some("engine:static condition as it enters"),
            "{cond:?}"
        );
        compiled(pump(), cond).expect("no part decides what enters");
    }
    let three = StaticCond::ControlsAtLeast(CardType::Artifact, 3);
    assert_eq!(compiled(add(), three), Ok(cond::CONTROLS_AT_LEAST));
}
