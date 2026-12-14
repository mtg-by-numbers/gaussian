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
        Fact::Attached => one(Filter::AttachedTo(ObjRef::Source)),
        Fact::SourceCard => one(Filter::SameObject(ObjRef::SourceCard)),
        Fact::Mark => one(Filter::DealtDamageToControllerBySource),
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

/// A spell that costs less when its target passes `f` (CR 601.2c, 601.2f),
/// compiled whole: the reduction tests the target from its characteristics
/// alone, so a fact it does not fill refuses by name.
fn target_reduction(f: Filter) -> Result<gx_compile::layout::Row, String> {
    use gx_ir::ability::Ability;
    use gx_ir::card::Card;
    use gx_ir::casting::Casting;
    use gx_ir::effect::{Body, Players, Target, TargetKind};
    use gx_ir::filter::Zone;
    use gx_ir::flow::Cond;
    let cond = Cond::Is(ObjRef::Target(0), f);
    let rule = Casting::ReduceSelf(vec![(None, 1)]);
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::If(Box::new(cond), Box::new(rule)))),
            Ability::Spell(Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                ..Body::default()
            }),
        ],
        ..Card::default()
    };
    gx_compile::layout::compile(&card, &Subtypes::default())
}

/// The target reduction fills the status, history, subtype and commander
/// facts of the object, and refuses the rest: unblocked, a chosen value, the
/// attacked player and attachment state read a default there (issue 4382).
#[test]
fn a_target_reduction_refuses_the_facts_it_does_not_fill() {
    let creature = || Filter::Type(CardType::Creature);
    let all = |f: Filter| Filter::AllOf(vec![creature(), f]);
    let filled = [
        all(Filter::Tapped),
        all(Filter::Commander),
        all(Filter::EnteredThisTurn),
        all(Filter::Subtype("Elf".into())),
    ];
    for f in filled {
        let r = target_reduction(f.clone());
        assert!(r.is_ok(), "{f:?} is filled, but refuses: {:?}", r.err());
    }
    let refused = [
        (all(Filter::Unblocked), "unblocked attackers"),
        (all(Filter::ChosenType), "a chosen value"),
        (
            all(Filter::AttackingPlayer(Relation::You)),
            "the attacked player",
        ),
        (all(Filter::AttackedControllerThisCombat), "the attacked player"),
        (
            all(Filter::AttackingPlayerOrWalker(Relation::You)),
            "the attacked player",
        ),
        (
            all(Filter::AttachedTo(ObjRef::Source)),
            "an attachment",
        ),
    ];
    for (f, name) in refused {
        let e = target_reduction(f.clone()).expect_err(&format!("{f:?} compiles"));
        assert_eq!(e, format!("engine:target reduction of {name}"), "{f:?}");
    }
}
