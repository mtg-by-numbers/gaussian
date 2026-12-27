//! Static parts whose count reads graveyards (CR 613.4c, 613.4a, 107.1a): a
//! pump of one count on both sides compiles to the layer-7c counted part
//! (`Op::ModPtCount`) with the count's `arg`, and a characteristic-defining
//! size that is a battlefield count plus a graveyard count of one quality
//! compiles to the layer-7a part (`Op::SetPtCount`) with `COUNT_PLUS_YARD`.
//! Every other computed amount keeps `engine:static amount`, and a count the
//! walk cannot read in both zones keeps `engine:cda count`. Hand-built IR.

gx_alloc::install!();

use gx_compile::cda::{COUNT_HAND, COUNT_PLUS_YARD, COUNT_YARD, REL_OPPONENT, REL_YOU};
use gx_compile::count::{
    COUNT_HAND_HOST, COUNT_HOST_CREATURE, COUNT_KEYWORD_SHIFT, COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE,
    COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED,
};
use gx_compile::filter::Subtypes;
use gx_compile::layout::keyword_bit;
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_compile::statics::{Op, PartRow, Scope, row};
use gx_ir::arith::Expr;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value;

/// The subtype id the table numbers for `name`.
fn subtype(name: &str) -> u16 {
    Subtypes::default().id(name).expect("a subtype id")
}

/// A count of the battlefields' cards in graveyards (every player's).
fn graveyards(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::All),
        filter,
    }
}

/// A count of the battlefield.
fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

/// The one layer part a static of IR scope `sc` and change `c` compiles to.
fn part(sc: IrScope, c: Change) -> Result<PartRow, String> {
    let s = StaticAbility {
        scope: sc,
        changes: vec![c],
        cond: None,
    };
    let row = row(&s, &Subtypes::default(), &mut Vec::new())?;
    let [p] = row.parts.as_slice() else {
        panic!("expected one part, got {}", row.parts.len());
    };
    Ok(*p)
}

/// The compiled scope "only the source itself" (CR 611.3a).
fn self_scope() -> Scope {
    Scope {
        self_only: true,
        ..Scope::default()
    }
}

/// A pump of the same count on both sides (CR 613.4c).
fn counted_pump(set: ObjSet) -> Change {
    Change::PumpExpr {
        power: Value::Count(Box::new(set.clone())),
        toughness: Value::Count(Box::new(set)),
    }
}

/// A characteristic-defining change to a counted base size (CR 604.3a).
fn counted_size(size: Value) -> Change {
    Change::Cda(Box::new(Cda {
        change: CdaChange::SetBasePtCount(size),
        cda: true,
    }))
}

#[test]
fn a_pump_per_creature_card_in_the_opponents_graveyards_compiles() {
    // CR 613.4c: "this gets +1/+1 for each creature card in your opponents'
    // graveyards".
    let set = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::Opponents(PlayerRef::You)),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
    };
    assert_eq!(
        part(IrScope::This, counted_pump(set)),
        Ok(PartRow {
            ext: 0,
            op: Op::ModPtCount(u64::from(CREATURE) | REL_OPPONENT | COUNT_YARD),
            scope: self_scope(),
        })
    );
}

#[test]
fn a_pump_per_artifact_or_enchantment_you_control_compiles() {
    // CR 205.2a: a counted object matches any of the type mask's bits.
    let set = battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::AnyOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Type(CardType::Enchantment),
        ]),
        Filter::Controller(Relation::You),
    ]));
    let row = part(IrScope::Attached, counted_pump(set)).expect("the counted pump compiles");
    assert_eq!(
        row.op,
        Op::ModPtCount(u64::from(ARTIFACT) | u64::from(ENCHANTMENT) | REL_YOU)
    );
    assert!(
        row.scope.attached,
        "CR 301.5f, 303.4m: the equipped creature"
    );
}

#[test]
fn a_size_of_battlefield_and_graveyard_zombies_is_a_plus_yard_count() {
    // CR 613.4a, 107.1a: "power and toughness are each equal to the number of
    // Zombies on the battlefield plus the number of Zombie cards in all
    // graveyards".
    let z = subtype("Stub");
    let field = battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Subtype("Stub".into()),
    ]));
    let yard = graveyards(Filter::AllOf(vec![
        Filter::Card,
        Filter::Subtype("Stub".into()),
    ]));
    let size = Value::Expr(Box::new(Expr::Add(
        Value::Count(Box::new(field)),
        Value::Count(Box::new(yard)),
    )));
    assert_eq!(
        part(IrScope::This, counted_size(size)),
        Ok(PartRow {
            ext: 0,
            op: Op::SetPtCount((u64::from(z) << 32) | COUNT_PLUS_YARD),
            scope: self_scope(),
        })
    );
}

#[test]
fn a_hand_count_still_packs_the_hand_bit() {
    let set = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    };
    assert_eq!(
        part(IrScope::This, counted_size(Value::Count(Box::new(set)))),
        Ok(PartRow {
            ext: 0,
            op: Op::SetPtCount(COUNT_HAND),
            scope: self_scope(),
        })
    );
}

#[test]
fn two_different_counts_refuse_as_an_amount() {
    // A static part adds one number to each side: two counts is not one.
    let one = Value::Count(Box::new(battlefield(Filter::Type(CardType::Creature))));
    let other = Value::Count(Box::new(graveyards(Filter::Card)));
    let c = Change::PumpExpr {
        power: one,
        toughness: other,
    };
    assert_eq!(
        part(IrScope::This, c),
        Err("engine:static amount".to_owned())
    );
}

#[test]
fn an_out_of_range_multiplier_refuses_as_an_amount() {
    // CR 613.4c: signed 4-bit multipliers (-8..=7) pack into `ext`; larger ones refuse.
    let set = Value::Count(Box::new(battlefield(Filter::Type(CardType::Creature))));
    let huge = Value::Expr(Box::new(Expr::Mul(Value::Fixed(10), set)));
    let c = Change::PumpExpr {
        power: huge.clone(),
        toughness: huge,
    };
    assert_eq!(
        part(IrScope::This, c),
        Err("engine:static amount".to_owned())
    );
}

#[test]
fn a_fixed_pump_is_still_a_fixed_part() {
    let c = Change::Pump {
        power: Amount::Fixed(2),
        toughness: Amount::Fixed(1),
    };
    assert_eq!(
        part(IrScope::This, c),
        Ok(PartRow {
            ext: 0,
            op: Op::ModPt { p: 2, t: 1 },
            scope: self_scope(),
        })
    );
}

#[test]
fn a_sum_whose_two_arms_differ_in_subtype_refuses() {
    // The walk reads one subtype for both zones, so the two arms must agree.
    let field = battlefield(Filter::Subtype("Stub".into()));
    let yard = graveyards(Filter::AllOf(vec![
        Filter::Card,
        Filter::Subtype("Other".into()),
    ]));
    let size = Value::Expr(Box::new(Expr::Add(
        Value::Count(Box::new(field)),
        Value::Count(Box::new(yard)),
    )));
    assert_eq!(
        part(IrScope::This, counted_size(size)),
        Err("engine:cda count".to_owned())
    );
}

#[test]
fn a_graveyard_count_alone_is_a_size() {
    // CR 604.3, 613.4a: "the number of creature cards in all graveyards"
    // sets the size, the cards of every graveyard counted; "in your
    // graveyard" counts its owner's.
    let creatures = Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]);
    let size = Value::Count(Box::new(graveyards(creatures.clone())));
    let p = part(IrScope::This, counted_size(size)).expect("the size compiles");
    assert_eq!(p.op, Op::SetPtCount(u64::from(CREATURE) | COUNT_YARD));
    let yours = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    }));
    let p = part(IrScope::This, counted_size(yours)).expect("the size compiles");
    assert_eq!(p.op, Op::SetPtCount(REL_YOU | COUNT_YARD));
}

#[test]
fn a_counted_pump_keeps_the_static_scope_it_was_made_with() {
    // CR 611.3a: the part reaches the objects the static named.
    let s = StaticAbility {
        scope: IrScope::Objects(ObjSet::One(gx_ir::filter::ObjRef::Source)),
        changes: vec![counted_pump(battlefield(Filter::Type(CardType::Creature)))],
        cond: None,
    };
    let row = row(&s, &Subtypes::default(), &mut Vec::new()).expect("the pump compiles");
    assert_eq!(row.parts[0].op, Op::ModPtCount(u64::from(CREATURE)));
    assert_eq!(row.parts[0].scope, self_scope());
}

/// A battlefield count. See [`battlefield`].
fn field_all(parts: Vec<Filter>) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(parts),
    }
}

#[test]
fn a_count_can_exclude_its_own_source() {
    // CR 611.3a: "this gets +1/+1 for each other Squirrel on the battlefield"
    // counts every Squirrel but its own source.
    let set = field_all(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::Subtype("Stub".into()),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ]),
    ]);
    let p = part(IrScope::This, counted_pump(set)).expect("the pump compiles");
    assert_eq!(
        p.op,
        Op::ModPtCount((u64::from(subtype("Stub")) << 32) | COUNT_OTHER_SOURCE)
    );
}

#[test]
fn a_count_can_read_one_keyword() {
    // CR 702, 611.3a: "for each other creature you control with flying".
    let set = field_all(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            Filter::Keyword(Keyword::Flying),
        ]),
    ]);
    let p = part(IrScope::This, counted_pump(set)).expect("the pump compiles");
    let flying = keyword_bit(Keyword::Flying);
    assert_eq!(
        p.op,
        Op::ModPtCount(
            u64::from(CREATURE)
                | REL_YOU
                | COUNT_OTHER_SOURCE
                | (u64::from(flying.trailing_zeros() + 1) << COUNT_KEYWORD_SHIFT)
        )
    );
}

#[test]
fn a_count_of_two_keywords_refuses_instead_of_reading_one() {
    // The `arg` carries one keyword index: "with flying and vigilance" is not
    // a count it can hold, so it refuses rather than reading only the first.
    let set = field_all(vec![
        Filter::Type(CardType::Creature),
        Filter::Keyword(Keyword::Flying),
        Filter::Keyword(Keyword::Vigilance),
    ]);
    assert_eq!(
        part(IrScope::This, counted_pump(set)),
        Err("engine:static amount".to_owned())
    );
}

#[test]
fn a_count_can_read_untapped_objects() {
    // CR 110.5, 611.3a: "for each untapped permanent your opponents control".
    let set = field_all(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::Controller(Relation::Opponent),
            Filter::Not(Box::new(Filter::Tapped)),
        ]),
    ]);
    let p = part(IrScope::This, counted_pump(set)).expect("the pump compiles");
    assert_eq!(p.op, Op::ModPtCount(REL_OPPONENT | COUNT_UNTAPPED));
}

#[test]
fn a_count_can_read_negated_types() {
    // CR 205.2, 604.3: "for each noncreature, nonland card in your graveyard"
    // counts the cards that have neither type.
    let set = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Card,
            Filter::AllOf(vec![
                Filter::Not(Box::new(Filter::Type(CardType::Creature))),
                Filter::Not(Box::new(Filter::Type(CardType::Land))),
            ]),
        ]),
    };
    let p = part(IrScope::This, counted_pump(set)).expect("the pump compiles");
    let neither = u64::from(CREATURE | LAND);
    assert_eq!(
        p.op,
        Op::ModPtCount(REL_YOU | COUNT_YARD | (neither << COUNT_TYPES_NOT_SHIFT))
    );
}

#[test]
fn a_count_can_exclude_the_object_its_source_is_attached_to() {
    // CR 301.5f, 303.4m: "enchanted creature gets +1/+1 for each other
    // creature you control" skips its host, not the Aura.
    let set = field_all(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::AttachedToSource))),
            Filter::Controller(Relation::You),
        ]),
    ]);
    let p = part(IrScope::Attached, counted_pump(set)).expect("the pump compiles");
    assert_eq!(
        p.op,
        Op::ModPtCount(u64::from(CREATURE) | REL_YOU | COUNT_OTHER_ATTACHED)
    );
}

#[test]
fn a_count_can_read_the_hand_of_its_hosts_controller() {
    // CR 301.5f, 303.4m, 402.1: "enchanted creature gets +1/+1 for each card
    // in its controller's hand" counts the host's controller's hand.
    let set = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::ControllerOf(
            ObjRef::AttachedToSource,
        ))),
        filter: Filter::Card,
    };
    let p = part(IrScope::Attached, counted_pump(set)).expect("the pump compiles");
    assert_eq!(p.op, Op::ModPtCount(COUNT_HAND | COUNT_HAND_HOST));
}

#[test]
fn a_count_of_two_subtypes_still_refuses_as_an_amount() {
    // One subtype id fits the `arg`: "each Dwarf, Equipment and Vehicle you
    // control" is a disjunction of three, which stays `engine:static amount`.
    let set = field_all(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::AnyOf(vec![
                Filter::Subtype("Stub".into()),
                Filter::Subtype("Other".into()),
            ]),
            Filter::Controller(Relation::You),
        ]),
    ]);
    assert_eq!(
        part(IrScope::This, counted_pump(set)),
        Err("engine:static amount".to_owned())
    );
}

#[test]
fn scaled_counted_pump_packs_multipliers_and_host_yard_uses_rel_host() {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value as Num;
    use gx_prog::count::{REL_HOST, pack_scale, unpack_scale};
    let set = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::ControllerOf(
            ObjRef::AttachedToSource,
        ))),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
    };
    let mul = |k: i32| {
        Num::Expr(Box::new(Expr::Mul(
            Num::Fixed(k),
            Num::Count(Box::new(set.clone())),
        )))
    };
    let p = part(
        IrScope::Attached,
        Change::PumpExpr {
            power: mul(-1),
            toughness: mul(-1),
        },
    )
    .expect("scaled host-yard pump compiles");
    assert_eq!(p.op, Op::ModPtCount(u64::from(CREATURE) | REL_HOST | COUNT_YARD));
    assert_eq!(p.ext, pack_scale(-1, -1));
    assert_eq!(unpack_scale(p.ext, 1, 1), (-1, -1));

    let p2 = part(
        IrScope::This,
        Change::PumpExpr {
            power: mul(2),
            toughness: Num::Fixed(0),
        },
    )
    .expect("asymmetric scaled pump compiles");
    assert_eq!(unpack_scale(p2.ext, 1, 1), (2, 0));
}

/// The `ext` of a count that carries `bits` beside [`EXT_FLAGS`].
fn flagged(bits: u16) -> u16 {
    gx_prog::count::EXT_FLAGS | bits
}

#[test]
fn a_pump_per_aura_attached_to_the_source_compiles() {
    // CR 301.5, 303.4: "this gets +1/+1 for each Aura attached to it".
    let set = battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Enchantment),
        Filter::Subtype("Aura".into()),
        Filter::AttachedTo(ObjRef::Source),
    ]));
    let p = part(IrScope::This, counted_pump(set)).expect("the pump compiles");
    assert_eq!(
        p.op,
        Op::ModPtCount(u64::from(ENCHANTMENT) | (u64::from(subtype("Aura")) << 32))
    );
    assert_eq!(p.ext, flagged(gx_prog::count::EXT_ATTACHED_SOURCE));
}

/// "Each Aura you control attached to `host`" as a counted set.
fn auras_on(host: Filter) -> ObjSet {
    battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Subtype("Aura".into()),
        Filter::AttachedToMatching(Box::new(host)),
        Filter::Controller(Relation::You),
    ]))
}

#[test]
fn a_pump_per_aura_attached_to_a_creature_compiles() {
    // CR 301.5, 303.4: "for each Aura you control attached to a creature".
    let host = Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]);
    let p = part(IrScope::This, counted_pump(auras_on(host))).expect("the pump compiles");
    assert_eq!(
        p.op,
        Op::ModPtCount(REL_YOU | COUNT_HOST_CREATURE | (u64::from(subtype("Aura")) << 32))
    );
}

#[test]
fn a_pump_per_aura_attached_to_anything_else_refuses() {
    // The count word has one host bit: a creature. A land, a controller or
    // a status of the host is not one it can carry.
    for host in [
        Filter::Type(CardType::Land),
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
        Filter::Not(Box::new(Filter::Type(CardType::Creature))),
    ] {
        assert!(part(IrScope::This, counted_pump(auras_on(host))).is_err());
    }
}

#[test]
fn a_pump_per_token_you_control_compiles() {
    // CR 111.1: "each token you control".
    let set = battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Token,
        Filter::Controller(Relation::You),
    ]));
    let p = part(IrScope::This, counted_pump(set)).expect("the pump compiles");
    assert_eq!(p.op, Op::ModPtCount(REL_YOU));
    assert_eq!(p.ext, flagged(gx_prog::count::EXT_TOKEN));
}

#[test]
fn a_pump_per_permanent_of_a_colour_compiles() {
    // CR 105.2: "each red permanent you control"; the colour is a bit of `ext`.
    let set = battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Colour(gx_ir::filter::Colour::R),
        Filter::Controller(Relation::You),
    ]));
    let p = part(IrScope::This, counted_pump(set)).expect("the pump compiles");
    assert_eq!(p.op, Op::ModPtCount(REL_YOU));
    assert_eq!(p.ext, flagged(1 << (gx_prog::count::EXT_COLOURS_SHIFT + 3)));
}

#[test]
fn a_chosen_colour_a_second_colour_and_a_scaled_flag_keep_their_refusals() {
    use gx_ir::filter::Colour;
    let one = |f: Filter| battlefield(Filter::AllOf(vec![Filter::Permanent, f]));
    // The chosen colour is no code.
    assert_eq!(
        part(IrScope::This, counted_pump(one(Filter::ChosenColour))),
        Err("engine:static amount".to_owned())
    );
    // Two colours at once ("white and blue") are one mask's "or", not its "and".
    let both = one(Filter::AllOf(vec![
        Filter::Colour(Colour::W),
        Filter::Colour(Colour::U),
    ]));
    assert_eq!(
        part(IrScope::This, counted_pump(both)),
        Err("engine:static amount".to_owned())
    );
    // A multiplier shares `ext`'s high byte with the flags.
    let doubled = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Count(Box::new(one(Filter::Token))),
    )));
    let c = Change::PumpExpr {
        power: doubled.clone(),
        toughness: doubled,
    };
    assert_eq!(
        part(IrScope::This, c),
        Err("engine:static amount".to_owned())
    );
}

#[test]
fn a_flagged_ext_keeps_the_default_multipliers() {
    // The flag tests share `ext`'s high byte with the multipliers: with
    // `EXT_FLAGS` set the byte is not a scale (CR 613.4c).
    use gx_prog::count::{EXT_ATTACHED_SOURCE, EXT_COLOURS, unpack_scale};
    let ext = flagged(EXT_ATTACHED_SOURCE | EXT_COLOURS);
    assert_eq!(unpack_scale(ext, 1, 1), (1, 1));
    assert_eq!(unpack_scale(ext, 2, -1), (2, -1));
}

/// A pump of the counters of `kind` on the source, `n` times on each side.
fn counters_pump(kind: Option<gx_ir::effect::Counter>, of: ObjRef, n: i32) -> Change {
    let c = Value::Expr(Box::new(Expr::CountersOn(kind, of)));
    let side = if n == 1 {
        c
    } else {
        Value::Expr(Box::new(Expr::Mul(Value::Fixed(n), c)))
    };
    Change::PumpExpr {
        power: side.clone(),
        toughness: side,
    }
}

#[test]
fn a_pump_per_counter_on_the_source_compiles_to_the_counters_form() {
    // CR 122.1, 604.3: the kind's id in `arg`, `EXT_COUNTERS` in `ext`.
    use gx_ir::effect::Counter;
    let id = u64::from(gx_compile::routine::counter::of(Counter::Charge).expect("an id"));
    let p = part(
        IrScope::Attached,
        counters_pump(Some(Counter::Charge), ObjRef::Source, 1),
    )
    .expect("the pump compiles");
    assert_eq!(p.op, Op::ModPtCount(id));
    assert_eq!(p.ext, flagged(gx_prog::count::EXT_COUNTERS));
}

#[test]
fn a_pump_per_counter_on_the_source_keeps_its_multiplier_in_the_argument() {
    // CR 122.1, 613.4c: the flags have `ext`'s high byte.
    use gx_ir::effect::Counter;
    use gx_prog::count::{scale_word, unpack_scale};
    let pump = counters_pump(Some(Counter::Charge), ObjRef::Source, 2);
    let p = part(IrScope::This, pump).expect("the pump compiles");
    let Op::ModPtCount(arg) = p.op else {
        panic!("a counted pump, not {:?}", p.op);
    };
    let id = gx_compile::routine::counter::of(Counter::Charge).expect("an id");
    assert_eq!(arg as u8, id);
    assert_eq!(p.ext, flagged(gx_prog::count::EXT_COUNTERS));
    assert_eq!(unpack_scale(scale_word(arg, p.ext), 1, 1), (2, 2));
}

#[test]
fn a_count_of_every_kind_or_of_another_object_keeps_its_refusal() {
    use gx_ir::effect::Counter;
    for c in [
        counters_pump(None, ObjRef::Source, 1),
        counters_pump(Some(Counter::Charge), ObjRef::AttachedToSource, 1),
    ] {
        let e = part(IrScope::This, c).expect_err("refused");
        assert_eq!(e, "engine:static amount");
    }
}
