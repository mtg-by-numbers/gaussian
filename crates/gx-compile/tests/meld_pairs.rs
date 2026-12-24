//! The class of #6764 (CR 701.42a, 713.1): a card of a meld pair can be supported while the card
//! the pair makes is not, and then the pair is never melded, with nothing said. Over the pinned
//! release every card of a pair that compiles must name a partner and a result that compile too.
//! The pairs that do not are in [`UNSUPPORTED`] with the kinds they miss, and a pair that is
//! repaired must leave that list. Without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use std::collections::{BTreeMap, BTreeSet};

/// The meld cards that are not supported though a card of their pair is, by Oracle id, each with
/// the kinds it misses.
const UNSUPPORTED: &[(&str, &[&str])] = &[
    // A half: its trigger has a condition of three parts.
    (
        "42bccda5-1754-4619-b94f-7a72f934a718",
        &["engine:intervening if All of more than two"],
    ),
    // The card a pair makes.
    (
        "759406d7-44ae-4260-9ef5-3bb2c92f751a",
        &[
            "ActivationGrant::AtLeastEachTurn",
            "EffectSubject::EachSpell",
            "ObjectFilter::OnStack",
            "Operand::Integer",
            "Operand::Term[CostReductionSymbol/CostReduceGeneric]",
            "Operand::Term[SpellEffect/DecreaseManaCost]",
            "Operation::EffectOn",
            "PlayerRule::ActivationGrant",
            "StackTrait::Loyalty",
        ],
    ),
];

/// What the release and the compiler say about a card: the kinds it misses, none for a supported
/// one.
type Missing = BTreeMap<String, Vec<String>>;

#[test]
fn every_supported_meld_card_names_a_supported_pair() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    // Every meld card's name, and for a card of a pair the names of the partner and the result.
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    let mut pairs: Vec<(String, String, String)> = Vec::new();
    rel.faces(|f, _| {
        ids.insert(f.name.clone(), f.oracle_id.clone());
        if let Some((partner, result)) = &f.meld {
            pairs.push((f.oracle_id.clone(), partner.clone(), result.clone()));
        }
    })
    .expect("the faces decode");
    let st = Subtypes::default();
    let missing: Missing = run
        .cards
        .iter()
        .map(|l| {
            let no = layout::compile_lowered(&[&l.card], l.layout, &[], None, &st).err();
            (l.oracle_id.clone(), no.into_iter().collect())
        })
        .chain(
            run.verdicts
                .iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(i, v)| (i.clone(), v.clone())),
        )
        .collect();
    let of = |id: &str| {
        missing
            .get(id)
            .cloned()
            .unwrap_or_else(|| vec!["not in the pool".into()])
    };
    let (mut supported, mut bad) = (0, BTreeMap::new());
    for (id, partner, result) in &pairs {
        if !of(id).is_empty() {
            continue;
        }
        supported += 1;
        for name in [partner, result] {
            let other = ids
                .get(name)
                .expect("a meld card names a card of the release");
            let kinds = of(other);
            if !kinds.is_empty() {
                bad.insert(other.clone(), kinds.into_iter().collect::<BTreeSet<_>>());
            }
        }
    }
    println!(
        "census: meld cards {}, supported {supported}, bad {bad:?}",
        pairs.len()
    );
    let want: BTreeMap<String, BTreeSet<String>> = UNSUPPORTED
        .iter()
        .map(|(id, k)| ((*id).to_owned(), k.iter().map(|&x| x.to_owned()).collect()))
        .collect();
    assert_eq!(
        bad, want,
        "a supported card of a meld pair names a card that is not supported"
    );
    assert!(
        supported >= 11,
        "the census found {supported} supported cards of a pair"
    );
}
