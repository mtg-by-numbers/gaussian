//! The filter site table (`gx_compile::filter::sites`, issue 4382): every site
//! against every guarded fact is filled or refused, and the compiler agrees
//! with the table. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::sites::{Fact, SITES, UNGUARDED, bits};
use gx_compile::filter::{Site, Subtypes, compile_regs, compile_with};
use gx_ir::arith::Expr;
use gx_ir::filter::{CardType, Filter, KeywordFamily, ObjRef, Prop, Relation};
use gx_ir::value::{Cmp, Value};

/// The source's own power: a value the game reads once per test, which every
/// site that fills operands reads (CR 113.7a).
fn computed() -> Value {
    Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)))
}

/// `f` at `row`: a routine site reads a computed value from the register its
/// routine filled first (CR 608.2h), so it compiles through `compile_regs`.
fn at(row: &gx_compile::filter::sites::Row, f: &Filter) -> Result<gx_prog::filter::Filter, String> {
    let st = Subtypes::default();
    if row.site == Site::Routine {
        return compile_regs(f, &st, &[(computed(), 0)]);
    }
    compile_with(f, row.site, &st, row.fills)
}

/// One filter that reads `fact` and nothing else a site could refuse.
fn reading(fact: Fact) -> Filter {
    let creature = Filter::Type(CardType::Creature);
    let one = |f: Filter| Filter::AllOf(vec![creature.clone(), f]);
    match fact {
        Fact::X => one(Filter::Compare(Prop::Power, Cmp::Le, Value::X)),
        Fact::Operands => one(Filter::Compare(Prop::Power, Cmp::Ge, computed())),
        Fact::Targets => one(Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0))))),
        Fact::Defending => one(Filter::Controller(Relation::DefendingPlayerOfSource)),
        Fact::EventPlayer => one(Filter::Controller(Relation::EventSubject)),
        Fact::Counters => one(Filter::Counters {
            kind: 1,
            cmp: Cmp::Ge,
            value: Value::Fixed(1),
        }),
        Fact::Printed => one(Filter::HasFamily(KeywordFamily::Convoke)),
    }
}

/// The filter of each fact carries that fact's bit and no other guarded one,
/// and the guarded and unguarded bits together class every `needs` bit.
#[test]
fn every_needs_bit_is_classed_and_each_fact_reads_its_own() {
    let guarded = bits(&Fact::ALL);
    assert_eq!(guarded & UNGUARDED, 0, "a bit is both guarded and not");
    assert_eq!(guarded | UNGUARDED, u16::MAX, "a needs bit with no class");
    let st = Subtypes::default();
    for fact in Fact::ALL {
        let f = compile_with(&reading(fact), Site::Other, &st, u16::MAX)
            .unwrap_or_else(|e| panic!("{fact:?} filter does not compile anywhere: {e}"));
        assert_eq!(f.needs & guarded & !fact.bit(), 0, "{fact:?} reads another fact");
        assert_ne!(f.needs & fact.bit(), 0, "{fact:?} filter does not read it");
    }
}

/// Each row's fills word is the bits of the facts it declares.
#[test]
fn a_rows_fills_word_is_its_facts() {
    for row in SITES {
        assert_eq!(row.fills & bits(&Fact::ALL), bits(row.facts), "{}", row.name);
    }
}

/// Every site against every fact: filled compiles, anything else refuses.
#[test]
fn every_site_fills_or_refuses_every_fact() {
    for row in SITES {
        for fact in Fact::ALL {
            let r = at(row, &reading(fact));
            if row.facts.contains(&fact) {
                assert!(r.is_ok(), "{} fills {fact:?}, but it refuses: {r:?}", row.name);
            } else {
                assert!(r.is_err(), "{} fills no {fact:?}, but it compiles", row.name);
            }
        }
    }
}
