//! Compilation of `Filter::HasFamily` (CR 702.51a; #4398): one `FAMILY` atom
//! over a mask, sharing the printed kinds' need, so only the sites that fill
//! `Candidate::family` accept it and every other refuses by name.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, compile_with, fills};
use gx_compile::layout::compile as compile_card;
use gx_compile::statics;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, KeywordFamily, ObjSet, Prop, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Cmp;
use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, atom::family, cmp, needs};

const SITE: &str = "engine:keyword family site";

fn convoke() -> Filter {
    Filter::HasFamily(KeywordFamily::Convoke)
}

fn with(family: u8) -> Candidate {
    Candidate { family, ..Candidate::default() }
}

/// The leaf is one masked atom, the negation flips the comparison, and the
/// atom reads the candidate's family byte only.
#[test]
fn the_leaf_compiles_to_one_masked_atom_and_evaluates() {
    let st = Subtypes::default();
    let cx = FilterCx::default();
    let pos = compile_with(&convoke(), Site::SpellTarget, &st, fills::TARGET).expect("target site");
    let a = pos.atoms[0];
    assert_eq!(
        (pos.atoms_n, a.kind, a.cmp, a.value),
        (1, atom::FAMILY, cmp::EQ, i16::from(family::CONVOKE))
    );
    assert_eq!(pos.needs, needs::PRINTED);
    assert!(pos.reads_family() && pos.reads_printed() && !pos.reads_worn());
    assert!(pf::test(&pos, &with(family::CONVOKE), &cx));
    assert!(!pf::test(&pos, &with(0), &cx));
    let neg_ir = Filter::Not(Box::new(convoke()));
    let neg = compile_with(&neg_ir, Site::SpellTarget, &st, fills::TARGET).expect("negated");
    assert_eq!(neg.atoms[0].cmp, cmp::NE);
    assert!(!pf::test(&neg, &with(family::CONVOKE), &cx));
    assert!(pf::test(&neg, &with(0), &cx));
}

/// A keyword that no bit shows is a number and no mask: it passes on the one bit that says so, which a
/// mask of another family never sets, and two of them in one filter refuse.
#[test]
fn a_word_is_asked_by_its_number() {
    let st = Subtypes::default();
    let of = |k| Filter::HasFamily(k);
    let at = |f: &Filter| compile_with(f, Site::SpellTarget, &st, fills::TARGET);
    let f = at(&of(KeywordFamily::Modular)).expect("target site");
    assert_eq!((f.asked_words(), f.asked_families()), (1 << family::word::MODULAR, 0));
    let cx = FilterCx::default();
    assert!(pf::test(&f, &with(f.word_byte(1 << family::word::MODULAR)), &cx));
    assert!(!pf::test(&f, &with(f.word_byte(1 << family::word::FADING)), &cx));
    let two = |k| Filter::AnyOf(vec![of(KeywordFamily::Modular), of(k)]);
    for k in [KeywordFamily::Fading, KeywordFamily::Kicker] {
        assert_eq!(at(&two(k)).unwrap_err(), "engine:two keyword words of one filter");
    }
}

/// A target, a routine's filter operand and a trigger's subject take the atom;
/// a cost, a blocking rule, a state condition and a site that fills nothing
/// (a cost reduction's spell filter among them) refuse by name.
#[test]
fn sites_that_do_not_fill_it_refuse() {
    let st = Subtypes::default();
    let f = Filter::AllOf(vec![Filter::Spell, convoke()]);
    for fills in [fills::TARGET, fills::ROUTINE, fills::TRIGGER] {
        compile_with(&f, Site::Other, &st, fills).expect("a filling site takes it");
    }
    for fills in [fills::COST, fills::COMBAT, fills::STATE, fills::SCOPE] {
        assert_eq!(compile_with(&f, Site::Other, &st, fills).unwrap_err(), SITE);
    }
    assert_eq!(compile(&f, Site::Other, &st).unwrap_err(), SITE);
}

/// A static's scope does not read a family: it refuses by name.
#[test]
fn a_static_scope_refuses() {
    let st = Subtypes::default();
    let ab = StaticAbility {
        scope: IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), convoke()]),
        }),
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        cond: None,
    };
    let err = statics::row(&ab, &st, &mut Vec::new()).expect_err("refused");
    assert!(err.contains("keyword family"), "{err}");
}

/// A static that changes rules alone may ask its scope for a word: it applies after all that was given or lost (CR
/// 613.11), which the walk then reads again. One that gives a keyword may not (CR 613.8a).
#[test]
fn a_static_scope_asks_for_a_word_where_it_changes_rules() {
    let st = Subtypes::default();
    let of = |change| StaticAbility {
        scope: IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::HasFamily(KeywordFamily::Islandwalk))),
            ]),
        }),
        changes: vec![change],
        cond: None,
    };
    let ban = of(Change::Rule(Box::new(gx_ir::rule::Rule::CantAttack)));
    statics::row(&ban, &st, &mut Vec::new()).expect("a ban on attacks");
    let gives = of(Change::GrantKeyword(Keyword::Haste));
    let err = statics::row(&gives, &st, &mut Vec::new()).expect_err("refused");
    assert!(err.contains("keyword word"), "{err}");
    let word = Filter::HasFamily(KeywordFamily::Islandwalk);
    let f = compile_with(&word, Site::SpellTarget, &st, fills::TARGET).expect("target site");
    assert_eq!(f.asked_words(), 1 << family::word::ISLANDWALK);
    assert_ne!(f.chars_reads & gx_prog::op::spec::chars_field::CHARS_ABILITIES, 0);
}

/// The commander whose only refusal was "another spell that has convoke"
/// compiles to a trigger row whose subject filter reads the family.
#[test]
fn the_real_cast_trigger_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("keyword_family_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let lowered = ix
        .lower_one("b2d4ce3c-00b1-4a72-b652-4c129475080f")
        .expect("lower_one succeeds")
        .expect("the card lowers");
    let row = compile_card(&lowered.card, &Subtypes::default()).expect("the card compiles");
    let family_triggers = row
        .triggers
        .iter()
        .filter(|t| t.filter.reads_family())
        .count();
    assert_eq!(family_triggers, 1, "one trigger asks about convoke");
}

/// Cycling is asked of the printed abilities, and only of a card that can be in a graveyard alone:
/// elsewhere an effect gives or takes it (CR 702.29b, 613.1f).
#[test]
fn cycling_is_a_printed_ability_of_a_card_in_a_graveyard() {
    let st = Subtypes::default();
    let of = |zone: Option<Zone>| {
        let mut all = vec![Filter::HasFamily(KeywordFamily::Cycling)];
        all.extend(zone.map(Filter::Zone));
        compile_with(&Filter::AllOf(all), Site::SpellTarget, &st, fills::TARGET)
    };
    let f = of(Some(Zone::Graveyard)).expect("a card in a graveyard");
    assert!(f.reads_printed() && !f.reads_family());
    for zone in [None, Some(Zone::Battlefield), Some(Zone::Hand)] {
        let e = of(zone).expect_err("elsewhere").to_string();
        assert_eq!(e, "engine:cycling outside a graveyard", "{zone:?}");
    }
}

/// What is about to go to a graveyard, and the spell of a permission, are asked for cycling as they are;
/// the spell for no other ability (CR 113.10, 601.3e).
#[test]
fn cycling_is_asked_of_what_moves_and_of_a_permitted_spell() {
    let st = Subtypes::default();
    let of = |k, fills| compile_with(&Filter::HasFamily(k), Site::Other, &st, fills);
    for fills in [fills::GOING, fills::PERMITTED] {
        assert!(of(KeywordFamily::Cycling, fills).expect("read now").reads_abilities_printed());
    }
    of(KeywordFamily::Convoke, fills::GOING).expect("read of the object");
    for k in [KeywordFamily::Convoke, KeywordFamily::AnyAbility] {
        assert_eq!(of(k, fills::PERMITTED).expect_err("not read").to_string(), SITE);
    }
}

/// The abilities an object has now are read at every site that reads its characteristics, a static's
/// scope too; "double-faced" is read of a permanent at a routine, where a token's faces are known
/// by what made it and a melded permanent is not one (CR 707.8a, 712.1).
#[test]
fn abilities_now_are_read_where_the_object_is() {
    let st = Subtypes::default();
    let of = |k, fills| compile_with(&Filter::HasFamily(k), Site::Other, &st, fills);
    for (k, bits) in [
        (KeywordFamily::AnyAbility, atom::printed::ANY),
        (KeywordFamily::ManaAbility, atom::printed::MANA),
        (KeywordFamily::ActivatedNotMana, atom::printed::ACTIVATED),
        (KeywordFamily::Activated, atom::printed::ACTIVATED | atom::printed::MANA_ACTIVATED),
    ] {
        for fills in [fills::TARGET, fills::ROUTINE, fills::TRIGGER, fills::SCOPE] {
            let f = of(k, fills).expect("a site that reads the object");
            assert_eq!((f.atoms[0].kind, f.atoms[0].value), (atom::PRINTED, i16::from(bits)));
            assert!(f.reads_abilities_now() && !f.reads_family());
        }
        assert_eq!(of(k, fills::COST).unwrap_err(), SITE);
    }
    of(KeywordFamily::DoubleFaced, fills::ROUTINE).expect("a card looked at");
    let dfc = Filter::AllOf(vec![
        Filter::HasFamily(KeywordFamily::DoubleFaced),
        Filter::Zone(Zone::Battlefield),
    ]);
    compile_with(&dfc, Site::Other, &st, fills::ROUTINE).expect("a double-faced permanent");
    for fills in [fills::TARGET, fills::TRIGGER, fills::SCOPE] {
        let e = of(KeywordFamily::DoubleFaced, fills).unwrap_err();
        assert_eq!(e, SITE);
    }
}

/// CR 613.8: what gives an ability can change who has one, so a scope that asks for it is taken of a
/// change of size and refused of a layer 6 change.
#[test]
fn a_scope_of_abilities_takes_a_size_and_no_keyword() {
    let st = Subtypes::default();
    let row = |c: Change| {
        let ab = StaticAbility {
            scope: IrScope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::HasFamily(KeywordFamily::ManaAbility),
                ]),
            }),
            changes: vec![c],
            cond: None,
        };
        statics::row(&ab, &st, &mut Vec::new())
    };
    let size = Change::Pump { power: Amount::Fixed(2), toughness: Amount::Fixed(2) };
    row(size).expect("a size");
    let err = row(Change::GrantKeyword(Keyword::Haste)).expect_err("refused");
    assert!(err.contains("abilities"), "{err}");
}

/// CR 208.4b: a base size is read of the object, not of a spell a watch heard, and never beside a test
/// of what is attached, which has the same word of the candidate.
#[test]
fn a_base_size_is_read_of_the_object_alone() {
    let st = Subtypes::default();
    let base = || Filter::BaseSize(Prop::Power, Cmp::Eq, Some(1));
    let f = compile_with(&base(), Site::Other, &st, fills::ROUTINE).expect("a permanent");
    assert!(f.reads_base_size());
    let mut c = Candidate::default();
    for size in [(1, -3), (-1, 7), (i16::MIN, i16::MAX)] {
        c.set_base_size(size);
        assert_eq!(c.base_size(), size);
        assert_eq!(pf::test(&f, &c, &FilterCx::default()), size.0 == 1);
    }
    let both = Filter::AllOf(vec![base(), Filter::IsAttached]);
    assert_eq!(compile_with(&both, Site::Other, &st, fills::ROUTINE).unwrap_err(), SITE);
    assert_eq!(compile_with(&base(), Site::Other, &st, fills::CAST_WATCH).unwrap_err(), SITE);
}

/// Each family reads its own bit of the mask: no two share one (#4398).
#[test]
fn each_family_has_its_own_bit() {
    let st = Subtypes::default();
    let all = [
        (KeywordFamily::Convoke, family::CONVOKE),
        (KeywordFamily::Flashback, family::FLASHBACK),
        (KeywordFamily::Unearth, family::UNEARTH),
        (KeywordFamily::Morph, family::MORPH),
        (KeywordFamily::Suspend, family::SUSPEND),
    ];
    let cx = FilterCx::default();
    let mut seen = 0u8;
    for (fam, bit) in all {
        assert_eq!(bit.count_ones(), 1, "{fam:?}");
        assert_eq!(seen & bit, 0, "{fam:?} shares a bit");
        seen |= bit;
        let f = compile_with(&Filter::HasFamily(fam), Site::SpellTarget, &st, fills::TARGET)
            .expect("a target takes it");
        assert_eq!(f.atoms[0].value, i16::from(bit), "{fam:?}");
        for (_, other) in all {
            assert_eq!(pf::test(&f, &with(other), &cx), other == bit, "{fam:?} vs {other}");
        }
    }
}

/// CR 702.185a, 702.146a, 702.34a: the families past the first byte share the bits of the candidate's
/// byte. "Flashback or disturb" holds both; warp beside the family of its bit is refused.
#[test]
fn the_late_families_share_the_byte() {
    let st = Subtypes::default();
    let of = |f: &[KeywordFamily]| {
        let any = f.iter().map(|&k| Filter::HasFamily(k)).collect();
        compile_with(&Filter::AnyOf(any), Site::Routine, &st, fills::ROUTINE)
    };
    let two = of(&[KeywordFamily::Flashback, KeywordFamily::Disturb]).expect("compiles");
    let cx = FilterCx::default();
    let holds = |has: u16| pf::test(&two, &with(two.family_byte(has)), &cx);
    assert!(holds(u16::from(family::FLASHBACK)) && holds(family::DISTURB));
    assert!(!holds(family::WARP) && !holds(u16::from(!family::FLASHBACK)));
    let same = [family::CONVOKE, family::KICKER].map(|b| family::WARP >> 8 == u16::from(b));
    assert_eq!(same, [true, false]);
    let err = of(&[KeywordFamily::Warp, KeywordFamily::Convoke]).expect_err("one bit");
    assert_eq!(err, "engine:two keyword families of one bit");
}
