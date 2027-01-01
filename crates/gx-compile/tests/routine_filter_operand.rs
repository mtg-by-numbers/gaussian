//! A routine's filter compares with a value the routine computed once into a
//! register before the op (CR 608.2h): a search "with mana value less than or
//! equal to the number of cards in your hand", a set "with power less than
//! this creature's". A value the routine cannot place in a register keeps its
//! refusal by name (a third distinct value).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::Expr;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Prop, Relation, Zone};
use gx_ir::library::Library;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{Filter as ProgFilter, needs, operand::kind};

fn hand() -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Hand,
        players: None,
        filter: Filter::Owner(Relation::You),
    }))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn search(filter: Filter) -> Body {
    body(vec![Effect::Library(Box::new(Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter,
        max: 1,
        exact: false,
        into: 0,
    }))])
}

fn pump(filter: Filter) -> Body {
    body(vec![Effect::Continuous(Continuous {
        duration: Duration::EndOfTurn,
        on: Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }),
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
    })])
}

fn le_hand() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Land),
        Filter::Compare(Prop::ManaValue, Cmp::Le, hand()),
    ])
}

fn source_power() -> Value {
    Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)))
}

/// Every filter in `words`, in order.
fn filters(mut words: &[u32]) -> Vec<ProgFilter> {
    let mut out = Vec::new();
    while let Some(f) = ProgFilter::decode(words) {
        words = words.get(f.words()..).unwrap_or(&[]);
        out.push(f);
        if words.is_empty() {
            break;
        }
    }
    out
}

/// The filter that reads registers.
fn reader(words: &[u32]) -> ProgFilter {
    filters(words)
        .into_iter()
        .find(|f| f.ops_n > 0)
        .expect("a filter with an operand")
}

fn refusal(b: &Body) -> Option<String> {
    compile(b, &Subtypes::default()).err()
}

/// CR 608.2h: the count is computed by a `COUNT` before the `SEARCH`, and the
/// filter's operand is the register it wrote.
#[test]
fn a_search_reads_a_count_computed_before_it() {
    let c = compile(&search(le_hand()), &Subtypes::default()).expect("compiles");
    let f = reader(&c.words);
    assert_eq!(f.needs & needs::OPERANDS, needs::OPERANDS);
    assert_eq!(f.ops_n, 1);
    assert_eq!(f.ops[0].kind, kind::REG);
    // The count lands in the register the filter names, before the search.
    let first = |t: &str| format!("{:?}", assemble_text(t).expect("assembles")[0]);
    assert_eq!(format!("{:?}", c.ops[0]), first("COUNT r0, #0"));
    assert_eq!(f.ops[0].reg, 0);
    assert_eq!(
        format!("{:?}", c.ops[2]),
        format!(
            "{:?}",
            assemble_text("SEARCH r1, #10, ctx.controller").expect("assembles")[0]
        )
    );
}

/// CR 608.2h: "less than this creature's power" is read once, from the source.
#[test]
fn a_set_reads_the_source_power_computed_before_it() {
    let b = pump(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(Prop::Power, Cmp::Lt, source_power()),
    ]));
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let f = reader(&c.words);
    assert_eq!(f.ops[0].kind, kind::REG);
}

/// Two distinct computed values fit; a third keeps the refusal.
#[test]
fn two_values_fit_and_a_third_refuses() {
    let two = Filter::AllOf(vec![
        Filter::Compare(Prop::ManaValue, Cmp::Le, hand()),
        Filter::Compare(Prop::Power, Cmp::Lt, source_power()),
    ]);
    let c = compile(&search(two.clone()), &Subtypes::default()).expect("compiles");
    let f = reader(&c.words);
    assert_eq!(f.ops_n, 2);
    assert!(f.ops.iter().all(|o| o.kind == kind::REG));
    assert_ne!(f.ops[0].reg, f.ops[1].reg);
    let three = Filter::AllOf(vec![
        two,
        Filter::Compare(
            Prop::Toughness,
            Cmp::Lt,
            Value::Expr(Box::new(Expr::Life(PlayerRef::You))),
        ),
    ]);
    assert_eq!(
        refusal(&search(three)).as_deref(),
        Some("engine:filter number")
    );
}

/// The number of an object a cost took is copied from `ctx.x` into the register the filter names
/// (CR 400.7j, 608.2h).
#[test]
fn a_paid_objects_number_is_copied_for_the_filter() {
    let f = Filter::Compare(
        Prop::ManaValue,
        Cmp::Le,
        Value::Expr(Box::new(Expr::Of(Prop::ManaValue, ObjRef::Paid(0)))),
    );
    let c = compile(&search(f), &Subtypes::default()).expect("compiles");
    let r = reader(&c.words);
    assert_eq!(r.ops[0].kind, kind::REG);
    let copy = assemble_text("ADD r0, ctx.x, #0").expect("assembles");
    assert_eq!(format!("{:?}", c.ops[0]), format!("{:?}", copy[0]));
}

/// A value outside routine registers (a bare count at a site that carries no
/// registers, here an intervening-if style `Site::Other`) refuses by name.
#[test]
fn a_filter_with_no_registers_still_refuses() {
    let f = gx_compile::filter::compile(
        &le_hand(),
        gx_compile::filter::Site::Routine,
        &Subtypes::default(),
    );
    assert_eq!(f.err().as_deref(), Some("engine:filter number"));
}
