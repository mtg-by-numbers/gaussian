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
    COUNT_HAND_HOST, COUNT_HOST_CREATURE, COUNT_KEYWORD_SHIFT, COUNT_OTHER_ATTACHED,
    COUNT_OTHER_SOURCE, COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED,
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
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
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
fn two_different_counts_are_one_part_for_each_side() {
    // CR 613.4c: "+X/+Y" adds one amount to the power and another to the toughness: each count is
    // a part of its own, multiplied by nothing on the other side.
    let one = Value::Count(Box::new(battlefield(Filter::Type(CardType::Creature))));
    let other = Value::Count(Box::new(graveyards(Filter::Card)));
    let c = Change::PumpExpr {
        power: one,
        toughness: other,
    };
    let s = StaticAbility {
        scope: IrScope::This,
        changes: vec![c],
        cond: None,
    };
    let row = row(&s, &Subtypes::default(), &mut Vec::new()).expect("both sides compile");
    let parts = |ext, op| PartRow {
        ext,
        op,
        scope: self_scope(),
    };
    assert_eq!(
        row.parts,
        [
            parts(gx_prog::count::pack_scale(1, 0), Op::ModPtCount(u64::from(CREATURE))),
            parts(gx_prog::count::pack_scale(0, 1), Op::ModPtCount(COUNT_YARD)),
        ]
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
    // The `arg` carries one keyword index, and the filter beside the static may read none.
    let set = field_all(vec![
        Filter::Type(CardType::Creature),
        Filter::Keyword(Keyword::Flying),
        Filter::Keyword(Keyword::Vigilance),
    ]);
    assert_eq!(
        part(IrScope::This, counted_pump(set)),
        Err("engine:static count filter reads characteristic".to_owned())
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

/// The word of a count by the filter beside the static.
fn by_filter() -> Op {
    use gx_prog::count::{amount, amount_word, of_it};
    Op::ModPtCount(amount_word(amount::OF_IT, of_it::FILTERED))
}

/// Creatures you control that pass `f`.
fn yours(f: Filter) -> ObjSet {
    battlefield(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        f,
        Filter::Controller(Relation::You),
    ]))
}

#[test]
fn a_set_that_no_word_says_is_counted_by_the_filter_beside_the_static() {
    // CR 107.1a, 613.4c: four subtypes, "modified" (CR 700.9), "transformed" (CR 701.27h).
    let four = ["Stub", "Other", "Third", "Fourth"].map(|t| Filter::Subtype(t.into()));
    for f in [
        Filter::AnyOf(four.to_vec()),
        Filter::Modified,
        Filter::Transformed,
    ] {
        let s = StaticAbility {
            scope: IrScope::This,
            changes: vec![counted_pump(yours(f.clone()))],
            cond: None,
        };
        let row = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
        let [p] = row.parts.as_slice() else {
            panic!("one part for both sides");
        };
        assert_eq!((p.op, p.ext), (by_filter(), 0), "{f:?}");
        let beside = row.cond_filter.expect("the filter rides beside it");
        assert_eq!(beside.reads_worn(), f == Filter::Modified);
    }
}

#[test]
fn a_static_has_one_filter_and_what_a_payment_cannot_ask_about_refuses() {
    let modified = || Value::Count(Box::new(yours(Filter::Modified)));
    let compile = |power, toughness, cond| {
        let s = StaticAbility {
            scope: IrScope::This,
            changes: vec![Change::PumpExpr { power, toughness }],
            cond,
        };
        row(&s, &Subtypes::default(), &mut Vec::new()).map(|r| r.parts.len())
    };
    assert_eq!(compile(modified(), modified(), None), Ok(1));
    let place = Err("engine:static count filter place".to_owned());
    let plus = Value::Count(Box::new(yours(Filter::Subtype("Stub".into()))));
    let four = ["Stub", "Other", "Third", "Fourth"].map(|t| Filter::Subtype(t.into()));
    let kinds = Value::Count(Box::new(yours(Filter::AnyOf(four.to_vec()))));
    assert_eq!(compile(modified(), kinds, None), place);
    assert_eq!(compile(modified(), plus, None), Ok(2));
    let turned = || Value::Count(Box::new(yours(Filter::Transformed)));
    assert_eq!(compile(turned(), turned(), None), Ok(1));
    let host = StaticCond::HostMatches(Box::new(Filter::Type(CardType::Creature)));
    assert_eq!(compile(modified(), modified(), Some(host)), place);
    // CR 110.5, 208.1: a tapped permanent of four kinds, and one of some power.
    let four = ["Stub", "Other", "Third", "Fourth"].map(|t| Filter::Subtype(t.into()));
    let tapped = Filter::AllOf(vec![Filter::AnyOf(four.to_vec()), Filter::Tapped]);
    assert_eq!(
        part(IrScope::This, counted_pump(yours(tapped))),
        Err("engine:static count filter reads status".to_owned())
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
    assert_eq!(
        p.op,
        Op::ModPtCount(u64::from(CREATURE) | REL_HOST | COUNT_YARD)
    );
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
fn a_chosen_colour_and_two_colours_at_once_are_counted_by_the_filter() {
    use gx_ir::filter::Colour;
    let one = |f: Filter| battlefield(Filter::AllOf(vec![Filter::Permanent, f]));
    // CR 607.2d: the colour the source's controller chose.
    let op = |set| part(IrScope::This, counted_pump(set)).map(|p| (p.op, p.ext));
    assert_eq!(op(one(Filter::ChosenColour)), Ok((by_filter(), 0)));
    // CR 105.2: "white and blue"; the word's colour mask would be an "or".
    let both = one(Filter::AllOf(vec![
        Filter::Colour(Colour::W),
        Filter::Colour(Colour::U),
    ]));
    assert_eq!(op(both), Ok((by_filter(), 0)));
}

/// CR 613.4c: a multiplier shares `ext`'s high byte with the flags, so the op holds it.
#[test]
fn a_flagged_count_keeps_its_multipliers_in_the_op() {
    let one = |f: Filter| battlefield(Filter::AllOf(vec![Filter::Permanent, f]));
    let doubled = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Count(Box::new(one(Filter::Token))),
    )));
    let c = Change::PumpExpr {
        power: doubled.clone(),
        toughness: doubled,
    };
    assert_eq!(
        part(IrScope::This, c).map(|r| scaled(r.op)),
        Ok(Some((2, 2)))
    );
}

/// The multipliers an op holds itself.
fn scaled(op: Op) -> Option<(i8, i8)> {
    match op {
        Op::ModPtCountBy { p, t, .. } => Some((p, t)),
        _ => None,
    }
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
    let id = u64::from(gx_compile::routine::counter::of(Counter::Charge, &Subtypes::default()).expect("an id"));
    let p = part(
        IrScope::Attached,
        counters_pump(Some(Counter::Charge), ObjRef::Source, 1),
    )
    .expect("the pump compiles");
    assert_eq!(p.op, Op::ModPtCount(id));
    assert_eq!(p.ext, flagged(gx_prog::count::EXT_COUNTERS));
}

#[test]
fn a_pump_per_counter_on_the_source_with_a_multiplier_keeps_it_in_the_op() {
    // The multipliers and the flag tests share `ext`'s high byte.
    use gx_ir::effect::Counter;
    let r = part(
        IrScope::This,
        counters_pump(Some(Counter::Charge), ObjRef::Source, 2),
    );
    assert_eq!(r.map(|r| scaled(r.op)), Ok(Some((2, 2))));
}

#[test]
fn a_pump_per_counter_of_every_kind_on_the_source_names_the_any_kind() {
    // CR 122.1: `ANY_COUNTER` in the kind's byte of the counters form.
    let p = part(IrScope::This, counters_pump(None, ObjRef::Source, 1)).expect("compiles");
    let any = u64::from(gx_prog::filter::atom::ANY_COUNTER);
    assert_eq!(p.op, Op::ModPtCount(any));
    assert_eq!(p.ext, flagged(gx_prog::count::EXT_COUNTERS));
}

#[test]
fn a_pump_per_counter_the_opponents_have_sets_its_bit_and_every_player_refuses() {
    // CR 122.1, 102.3: the controller's own word with `COUNT_OPPONENTS` beside the kind.
    use gx_ir::effect::Counter;
    use gx_ir::filter::{PlayerRef, PlayerSet};
    use gx_prog::count::{COUNT_CMDR_CASTS, COUNT_CMDR_MV, COUNT_OPPONENTS};
    let pump = |whose| {
        let c = Value::Expr(Box::new(Expr::PlayerCounters(Counter::Poison, whose)));
        Change::PumpExpr {
            power: c.clone(),
            toughness: c,
        }
    };
    let id = gx_compile::routine::counter::seat_of(Counter::Poison).expect("an id");
    let own = COUNT_CMDR_MV | COUNT_CMDR_CASTS | u64::from(id);
    let op = |whose| part(IrScope::This, pump(whose)).map(|p| p.op);
    let you = PlayerSet::One(PlayerRef::You);
    assert_eq!(op(you), Ok(Op::ModPtCount(own)));
    let opponents = PlayerSet::Opponents(PlayerRef::You);
    assert_eq!(op(opponents), Ok(Op::ModPtCount(own | COUNT_OPPONENTS)));
    assert_eq!(op(PlayerSet::All), Err("engine:static amount".to_owned()));
}

#[test]
fn a_count_of_the_counters_of_another_object_keeps_its_refusal() {
    use gx_ir::effect::Counter;
    let c = counters_pump(Some(Counter::Charge), ObjRef::AttachedToSource, 1);
    let e = part(IrScope::This, c).expect_err("refused");
    assert_eq!(e, "engine:static amount");
}

/// The op of a pump of `power` and `toughness` on the source itself.
fn pump_op(v: Value) -> Result<Op, String> {
    let c = Change::PumpExpr {
        power: v.clone(),
        toughness: v,
    };
    part(IrScope::This, c).map(|p| p.op)
}

#[test]
fn an_amount_of_players_is_one_word_of_the_count() {
    // CR 119.1, 102.1, 102.3, 402.1, 700.8, 800.4a: whose amount it is stands in the word, and
    // one the walk does not read is refused.
    use gx_ir::flow::Measure;
    use gx_prog::count::{COUNT_OPPONENTS, amount, amount_word};
    let op = |e| pump_op(Value::Expr(Box::new(e)));
    let refused = || Err("engine:static amount".to_owned());
    let you = PlayerRef::You;
    let opponents = PlayerSet::Opponents(you);
    let word = |what, n, who| Ok(Op::ModPtCount(amount_word(what, n) | who));
    assert_eq!(op(Expr::Life(you)), word(amount::LIFE, 0, 0));
    assert_eq!(op(Expr::Unspent(you)), word(amount::OF_IT, gx_prog::count::of_it::UNSPENT, 0));
    assert_eq!(op(Expr::Life(PlayerRef::Bound(0))), refused());
    assert_eq!(op(Expr::PartySize(you)), word(amount::PARTY, 0, 0));
    assert_eq!(op(Expr::PartySize(PlayerRef::Bound(0))), refused());
    let players = |s| op(Expr::Players(s));
    assert_eq!(players(PlayerSet::All), word(amount::PLAYERS, 0, 0));
    let theirs = word(amount::PLAYERS, 0, COUNT_OPPONENTS);
    assert_eq!(players(opponents), theirs);
    let hand = |rest: Vec<Filter>, max| {
        let mut all = vec![Filter::Zone(Zone::Hand), Filter::Owner(Relation::You)];
        all.extend(rest);
        let of = Measure::Count(Filter::AllOf(all));
        op(Expr::AmongPlayers(max, of, opponents))
    };
    let most = word(amount::HAND_MOST, 0, COUNT_OPPONENTS);
    assert_eq!(hand(Vec::new(), true), most);
    assert_eq!(hand(Vec::new(), false), refused(), "the fewest cards");
    let creatures = vec![Filter::Type(CardType::Creature)];
    assert_eq!(hand(creatures, true), refused(), "a hidden quality");
}

/// A pump of `power` and `toughness`.
fn sides(power: Value, toughness: Value) -> Change {
    Change::PumpExpr { power, toughness }
}

/// The object a static of a set changes, as the front reader names it.
const IT: ObjRef = ObjRef::Bound(0);

#[test]
fn a_pump_by_an_amount_of_each_object_names_that_amount() {
    // CR 122.1, 205.3m, 613.4c: one number for each object the part changes.
    use gx_ir::arith::DistinctProp;
    use gx_ir::effect::Counter;
    use gx_ir::filter::SharedProp;
    use gx_prog::count::{amount, amount_each, amount_word, of_it};
    let on = |c: Change| part(IrScope::This, c).map(|p| (p.op, p.ext));
    let id = gx_compile::routine::counter::of(Counter::PlusOne, &Subtypes::default()).expect("an id");
    let word = amount_word(amount::COUNTERS_ON_IT, id);
    assert!(amount_each(word));
    assert_eq!(
        on(counters_pump(Some(Counter::PlusOne), IT, 1)),
        Ok((Op::ModPtCount(word), 0))
    );
    let types = |most| {
        let n = Expr::Distinct(ObjSet::One(IT), DistinctProp::CreatureTypes);
        let n = Expr::Min(Value::Expr(Box::new(n)), Value::Fixed(most));
        let n = Value::Expr(Box::new(n));
        on(sides(n.clone(), n))
    };
    let word = amount_word(amount::OF_IT, of_it::CREATURE_TYPES);
    assert_eq!(types(10), Ok((Op::ModPtCount(word), 0)));
    assert!(types(9).is_err(), "the word holds no other most");
    let sharing = |t| {
        on(counted_pump(battlefield(Filter::AllOf(vec![
            Filter::Type(t),
            Filter::Not(Box::new(Filter::SameObject(IT))),
            Filter::SharesWith(SharedProp::CreatureTypes, IT),
        ]))))
    };
    let word = amount_word(amount::OF_IT, of_it::SHARING_TYPE);
    assert_eq!(sharing(CardType::Creature), Ok((Op::ModPtCount(word), 0)));
    assert!(sharing(CardType::Artifact).is_err());
    // CR 109.3, 201.2a: another property, and whose, are in the word.
    use gx_prog::count::{sharing_of, sharing_word};
    use gx_prog::filter::host_ref::share;
    let named = |more: Filter| {
        on(counted_pump(battlefield(Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(IT))),
            Filter::SharesNameWith(IT),
            more,
        ]))))
    };
    let word = sharing_word(share::NAME, true);
    assert_eq!(sharing_of(word), (share::NAME, true));
    assert_eq!(named(Filter::Any), Ok((Op::ModPtCount(word), 0)));
    assert!(named(Filter::Token).is_err(), "the word has no such test");
    assert!(named(Filter::SharesWith(SharedProp::Colours, IT)).is_err());
}

#[test]
fn a_pump_by_what_is_attached_to_the_host_names_its_subtypes() {
    // CR 301.5, 303.4: "for each Aura and Equipment attached to it".
    use gx_prog::count::{amount, amount_word};
    let sub = |s: &str| Filter::Subtype(s.into());
    let on = |kinds, more: Option<Filter>| {
        let mut v = vec![kinds, Filter::AttachedTo(ObjRef::AttachedToSource)];
        v.extend(more);
        part(IrScope::Attached, counted_pump(battlefield(Filter::AllOf(v)))).map(|p| p.op)
    };
    // Each table numbers the names in the order it meets them.
    let st = Subtypes::default();
    let (a, e) = (st.id("Aura").expect("id"), st.id("Equipment").expect("id"));
    let word = |x: u16, y: u16| {
        amount_word(amount::ON_HOST, 0) | u64::from(x) << 32 | u64::from(y) << 48
    };
    assert_eq!(on(sub("Aura"), None), Ok(Op::ModPtCount(word(a, 0))));
    let both = Filter::AnyOf(vec![sub("Aura"), sub("Equipment")]);
    assert_eq!(on(both.clone(), None), Ok(Op::ModPtCount(word(a, e))));
    // A test the word has no room for, and a kind that is no subtype.
    assert!(on(both, Some(Filter::Controller(Relation::You))).is_err());
    assert!(on(Filter::Token, None).is_err());
}

#[test]
fn a_pump_by_a_divided_count_keeps_the_divisor_and_the_rounding() {
    // CR 107.1a: "half the number of Forests you control, rounded up", "for every seven".
    use gx_ir::arith::Round;
    use gx_prog::count::{EXT_FORM, divided_word, formed};
    let on = |set: Filter, by, round| {
        let n = Expr::Div(Value::Count(Box::new(battlefield(set))), Value::Fixed(by), round);
        let n = Value::Expr(Box::new(n));
        part(IrScope::This, sides(n.clone(), n)).map(|p| (p.op, p.ext))
    };
    let forest = || Filter::Subtype("Forest".into());
    let arg = u64::from(subtype("Forest")) << 32;
    for (by, round, up) in [(2, Round::Up, true), (7, Round::Down, false)] {
        let word = divided_word(arg, by as u8, up);
        assert_eq!(on(forest(), by, round), Ok((Op::ModPtCount(word), EXT_FORM)));
    }
    assert!(on(forest(), 16, Round::Down).is_err(), "four bits hold it");
    let without = Filter::AllOf(vec![
        forest(),
        Filter::Not(Box::new(Filter::Type(CardType::Creature))),
    ]);
    assert!(on(without, 2, Round::Down).is_err(), "the divisor's place");
    let n = |by, up, n| formed(divided_word(arg, by, up), n);
    assert_eq!((n(2, false, 3), n(2, true, 3), n(2, true, 4)), (1, 2, 2));
    assert_eq!((n(7, false, 13), n(7, false, 14), n(15, true, 1)), (1, 2, 1));
    assert_eq!((n(2, false, -3), n(2, true, -3)), (-2, -1));
}

#[test]
fn a_static_base_size_by_a_number_is_one_part_or_one_for_each_side() {
    // CR 613.4b, 202.3: "base power and toughness each equal to its mana value".
    use gx_ir::filter::Prop;
    use gx_prog::count::{amount, amount_word, of_it};
    let parts = |power: Value, toughness: Value| {
        let s = StaticAbility {
            scope: IrScope::Attached,
            changes: vec![Change::SetBasePtExpr {
                power: Some(power),
                toughness: Some(toughness),
            }],
            cond: None,
        };
        row(&s, &Subtypes::default(), &mut Vec::new())
            .map(|r| r.parts.iter().map(|p| p.op).collect::<Vec<_>>())
    };
    let of = |p, o| Value::Expr(Box::new(Expr::Of(p, o)));
    let mv = || of(Prop::ManaValue, IT);
    let word = amount_word(amount::OF_IT, of_it::MANA_VALUE);
    assert_eq!(parts(mv(), mv()), Ok(vec![Op::SetBasePtCount(word, 3)]));
    let one = Op::SetBasePtCount(word, 1);
    assert_eq!(parts(mv(), Value::Fixed(4)), Ok(vec![one, Op::SetToughness(4)]));
    let colours = amount_word(amount::OF_IT, of_it::COLOURS);
    let both = parts(mv(), of(Prop::ColorCount, IT));
    assert_eq!(both, Ok(vec![one, Op::SetBasePtCount(colours, 2)]));
    // The power another object has is no word.
    let power = || of(Prop::Power, ObjRef::Source);
    assert!(parts(power(), power()).is_err());
}
