//! `Change::LoseKeyword` compilation (CR 613.1f): static abilities and
//! continuous effects compile to layer-6 `Op::RemoveKeywords` parts, and
//! narrowed parameterised keywords refuse by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::{Op, row};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

fn static_ops(change: Change) -> Result<Vec<Op>, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![change],
        cond: None,
    };
    let mut combat = Vec::new();
    row(&s, &Subtypes::default(), &mut combat).map(|r| r.parts.into_iter().map(|p| p.op).collect())
}

fn effect_ops(change: Change) -> Result<Vec<Op>, String> {
    let mut card = Card::default();
    card.types.push(CardType::Instant);
    card.abilities.push(Ability::Spell(Body {
        effects: vec![Effect::Continuous(Continuous {
            duration: Duration::EndOfTurn,
            on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            changes: vec![change],
        })],
        ..Default::default()
    }));
    compile(&card, &Subtypes::default())
        .map(|r| r.effects.spell[0].iter().map(|p| p.op).collect::<Vec<_>>())
}

#[test]
fn static_and_effect_compile_to_remove_keywords() {
    let cases = [
        (Keyword::Flying, kw::FLYING),
        (Keyword::Defender, kw::DEFENDER),
        (Keyword::Indestructible, kw::INDESTRUCTIBLE),
        (Keyword::Hexproof, kw::HEXPROOF),
        (Keyword::Shroud, kw::SHROUD),
        (Keyword::Trample, kw::TRAMPLE),
        (Keyword::FirstStrike, kw::FIRST_STRIKE),
        (Keyword::DoubleStrike, kw::DOUBLE_STRIKE),
        (Keyword::Deathtouch, kw::DEATHTOUCH),
        (Keyword::Infect, kw::INFECT),
        (Keyword::Shadow, kw::SHADOW),
        (Keyword::Flanking, kw::FLANKING),
        (Keyword::Protection(0), kw::PROTECTION),
        (Keyword::Landwalk(0), kw::LANDWALK),
        (Keyword::Ward(ManaCost::default()), kw::WARD),
    ];
    for (k, bit) in cases {
        assert_eq!(
            static_ops(Change::LoseKeyword(k.clone())).expect("static compiles"),
            vec![Op::RemoveKeywords(bit)]
        );
        assert_eq!(
            effect_ops(Change::LoseKeyword(k)).expect("effect compiles"),
            vec![Op::RemoveKeywords(bit)]
        );
    }
}

#[test]
fn narrowed_and_cda_keywords_refuse() {
    let ward_one = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    for (k, want) in [
        (Keyword::Devoid, "engine:lose devoid"),
        (Keyword::Changeling, "engine:lose changeling"),
        (Keyword::Protection(1), "engine:lose protection quality"),
        (
            Keyword::ProtectionFrom(Box::new(Filter::Type(CardType::Artifact))),
            "engine:lose protection quality",
        ),
        (Keyword::Landwalk(1), "engine:lose landwalk type"),
        (Keyword::Ward(ward_one), "engine:lose ward cost"),
        (Keyword::WardLife(2), "engine:lose ward cost"),
        (
            Keyword::HexproofFrom(Box::new(Filter::Type(CardType::Instant))),
            "engine:lose hexproof quality",
        ),
        (Keyword::Toxic(1), "engine:lose toxic"),
    ] {
        assert_eq!(
            static_ops(Change::LoseKeyword(k.clone())).expect_err("static refuses"),
            want
        );
        assert_eq!(
            effect_ops(Change::LoseKeyword(k)).expect_err("effect refuses"),
            want
        );
    }
}

#[test]
fn real_loses_ability_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("loses_ability: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();
    // Static all-creatures lose flying, Aura loses flying, Instant loses flying,
    // Instant loses indestructible, Creature loses defender, Land loses landwalk.
    for id in [
        "8ddf93fe-980b-4dc4-b56f-6a2ee50100a6",
        "06548af1-4fda-435c-ac32-bbf7afafb34e",
        "1dabfade-79e5-44e2-afa6-b20498c6bb8b",
        "1ef73b3b-ab4a-494b-b969-dcde995cee34",
        "19ff1424-6505-4702-86ad-2d7518b584f6",
        "c7476beb-7923-4994-8476-bc69187ecb72",
    ] {
        let lowered = ix
            .lower_one(id)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("oracle id {id} should lower"));
        let compiled = compile(&lowered.card, &st)
            .unwrap_or_else(|e| panic!("oracle id {id} should compile: {e}"));
        let has_static = compiled.statics.iter().any(|s| {
            s.parts
                .iter()
                .any(|p| matches!(p.op, Op::RemoveKeywords(m) if m != 0))
        });
        let has_effect = compiled
            .effects
            .spell
            .iter()
            .chain(compiled.effects.abilities.iter().flatten())
            .chain(compiled.effects.triggers.iter().flatten())
            .flatten()
            .any(|p| matches!(p.op, Op::RemoveKeywords(m) if m != 0));
        assert!(
            has_static || has_effect,
            "oracle id {id} should emit Op::RemoveKeywords"
        );
    }
}

/// CR 113.11: "can't have or gain" is the loss with a mark, for the keywords an effect can name as left out;
/// it has no home in an effect, and any other keyword refuses.
#[test]
fn a_barred_keyword_is_a_marked_loss_of_a_static() {
    use gx_prog::cant_have::{CANT_HAVE, bits, code};
    for (k, bit) in [
        (Keyword::Flying, kw::FLYING),
        (Keyword::FirstStrike, kw::FIRST_STRIKE),
        (Keyword::Deathtouch, kw::DEATHTOUCH),
        (Keyword::Hexproof, kw::HEXPROOF),
        (Keyword::Trample, kw::TRAMPLE),
    ] {
        let part = Op::RemoveKeywords(bit | CANT_HAVE);
        assert_eq!(static_ops(Change::CantHaveKeyword(k.clone())), Ok(vec![part]));
        assert!(effect_ops(Change::CantHaveKeyword(k)).is_err());
        assert_eq!(code(bit).count_ones(), 1);
        assert_ne!(bits(code(bit)) & bit, 0);
    }
    assert_eq!(bits(code(kw::HEXPROOF_FROM)), kw::HEXPROOF | kw::HEXPROOF_FROM);
    assert!(static_ops(Change::CantHaveKeyword(Keyword::Haste)).is_err());
}
