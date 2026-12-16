//! Compilation of per-object this-turn history `Filter` variants (CR 120.2a,
//! 120.3, 120.3d, 400.7, 403.4, 508.4, 508.6, 701.15a): positive and negated
//! forms compile to their residual atoms, share `needs::DEFENDER`, report
//! `facet::DESIGNATION` in `self_reads`, and evaluate against
//! `Candidate::turn_history`.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, type_bit};
use gx_ir::filter::{CardType, Filter};
use gx_prog::filter::{self, Candidate, FilterCx, atom, cmp, sig, turn_history};
use gx_prog::op::spec::facet;

fn creature(th: u8) -> Candidate {
    Candidate {
        sig: 1u128 << (sig::TYPES + type_bit(CardType::Creature)),
        turn_history: th,
        ..Candidate::default()
    }
}

#[test]
fn positive_and_negated_turn_history_filters_compile_and_evaluate() {
    let st = Subtypes::default();
    let cases = [
        (
            Filter::EnteredThisTurn,
            atom::ENTERED_THIS_TURN,
            turn_history::ENTERED,
        ),
        (
            Filter::WasDealtDamageThisTurn,
            atom::WAS_DEALT_DAMAGE_THIS_TURN,
            turn_history::WAS_DEALT_DAMAGE,
        ),
        (
            Filter::AttackedThisTurn,
            atom::ATTACKED_THIS_TURN,
            turn_history::ATTACKED,
        ),
        (
            Filter::DealtDamageThisTurn,
            atom::DEALT_DAMAGE_THIS_TURN,
            turn_history::DEALT_DAMAGE,
        ),
    ];
    let cx = FilterCx::default();
    for (variant, want_kind, bit) in cases {
        let pos_ir = Filter::AllOf(vec![Filter::Type(CardType::Creature), variant.clone()]);
        let pos = compile(&pos_ir, Site::Other, &st).expect("positive compiles");
        assert_eq!(pos.atoms_n, 1);
        assert_eq!(pos.atoms[0].kind, want_kind);
        assert_eq!(pos.atoms[0].cmp, cmp::EQ);
        assert!(pos.reads_defender());
        assert!(pos.reads_turn_history());
        assert_ne!(pos.self_reads & facet::DESIGNATION, 0);
        assert!(filter::test(&pos, &creature(bit), &cx));
        assert!(!filter::test(&pos, &creature(0), &cx));

        let neg_ir = Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(variant)),
        ]);
        let neg = compile(&neg_ir, Site::Other, &st).expect("negated compiles");
        assert_eq!(neg.atoms_n, 1);
        assert_eq!(neg.atoms[0].kind, want_kind);
        assert_eq!(neg.atoms[0].cmp, cmp::NE);
        assert!(neg.reads_defender());
        assert!(neg.reads_turn_history());
        assert!(!filter::test(&neg, &creature(bit), &cx));
        assert!(filter::test(&neg, &creature(0), &cx));
    }
}

/// CR 120.3, 603.10a: all 19 newly-lowered source-shape damage-pair cards
/// compile and set `Row::reads_damage_pairs`.
#[test]
fn release_damage_pair_source_cards_compile() {
    use gx_front::{lower::index::Index, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let st = Subtypes::default();
    let ids = concat!(
        "031ddf1e-afcf-4b09-8859-4df0f0ab5dcf 0a07a676-890f-49a2-9a2d-17d7b1dc6868 ",
        "2b211adb-de44-4468-b65d-907a09aa7e9d 448037c0-20b5-4ca4-9d8f-2702b4697127 ",
        "4789357c-3ab7-4327-b5ee-b1110ddb876f 5b48e926-fc0e-403c-a47b-1f1d96e2eaf7 ",
        "6c48d888-9f5d-43f4-adbd-61dbdba09260 705d89f6-13a8-4f40-a01a-3d5d0ce4f34e ",
        "7409906d-7111-48fa-bfea-8b95e0fdb7dc 749141aa-f6c4-4ad8-b146-406e68ae9b0b ",
        "7b7b3a34-13ff-45d4-ad0d-ac4bad9d0581 a51ec70d-1356-4403-a858-b99445bac54a ",
        "a5dabc98-0db9-4b4f-b2d2-f74dbd022d22 ade8f21a-a7bb-4bd9-a7f2-9fa3060ff1e8 ",
        "c640350b-16a5-4227-87fa-8b24fdb367c7 d2c68c15-761e-4aea-89d8-f7fe8f44905c ",
        "e262ea6f-c8c7-45c7-a9a6-29dcbe6300a4 e8941499-2b31-417b-b2d2-10a144826703 ",
        "fc728cd7-2b5b-45f3-896a-a45648bcb61d"
    );
    for id in ids.split_whitespace() {
        let l = ix.lower_one(id).expect("lower").unwrap_or_else(|| panic!("not lowered: {id}"));
        let row = gx_compile::layout::compile(&l.card, &st)
            .unwrap_or_else(|e| panic!("compile refused {id}: {e}"));
        assert!(row.reads_damage_pairs(), "{id} missed reads_damage_pairs");
    }
}

/// CR 120.3a, 510.2, 102.2: the 7 cards that read "the candidate dealt damage
/// to a player this turn" (any damage or combat only; you or an opponent) lower and
/// compile; two more still refuse (`BattlefieldState::Changes`, a look-back source test).
#[test]
fn release_player_damage_cards_compile() {
    use gx_front::{lower::index::Index, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let st = Subtypes::default();
    let ids = concat!(
        "2eb1b429-8d11-42f3-8815-5a60b6a4e2d5 37f5d022-2989-4b44-9bca-dc6b606afe10 ",
        "43f89524-4b22-4707-9aba-6eb4c01d75dc 934808a1-31d9-4b82-9626-5f1286a52f1d ",
        "e29350cd-c6ff-454d-a1fc-0c1bb60047b1 ebdd29c0-2c33-4410-a05c-80ced58c7b81 ",
        "fd66aa66-75a2-41b6-8d57-dc4b9c221ccb"
    );
    let mut reads = 0;
    for id in ids.split_whitespace() {
        let l = ix.lower_one(id).expect("lower").unwrap_or_else(|| panic!("not lowered: {id}"));
        let row = gx_compile::layout::compile(&l.card, &st)
            .unwrap_or_else(|e| panic!("compile refused {id}: {e}"));
        reads += usize::from(row.reads_damage_pairs());
    }
    // The combat-only card reads the always-written combat row: no gate.
    assert_eq!(reads, 6, "every any-damage row sets the gate its seat row needs");
    for refused in ["c0ebc1df-51ea-413b-bb88-7666a53ad783", "ccb0f59b-7947-4563-9e16-5d23246f4232"] {
        assert!(ix.lower_one(refused).expect("lookup ok").is_none(), "{refused} stays refused");
    }
}

/// CR 120.3, 603.2: the creature that dealt damage to the dying creature compiles
/// to the event-object pair read and turns the damage-pair record on; the
/// equipment that reads "damaged by the equipped creature" lowers but the
/// compiler refuses the host's pair (`engine:filter damage pair atom`) at its
/// next refusal.
#[test]
fn release_event_object_pair_card_compiles() {
    use gx_front::{lower::index::Index, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let st = Subtypes::default();
    let id = "e0165326-f1a6-4fc0-94c1-4b33f24d36f5";
    let l = ix.lower_one(id).expect("lower").expect("lowered");
    let row = gx_compile::layout::compile(&l.card, &st).expect("compiles");
    assert!(row.reads_damage_pairs(), "the routine's filter reads a pair");
    let host = ix.lower_one("d16976b8-4eda-4415-bc16-c20d958b6f59").expect("lower");
    let l = host.expect("the equipment lowers");
    let e = gx_compile::layout::compile(&l.card, &st).expect_err("the host pair is refused");
    assert!(e.to_string().contains("damage pair atom"), "{e}");
}

/// CR 120.3, 603.2: "the candidate dealt damage to the event's object" is one
/// atom over `needs::MARK | needs::EVENT_PLAYER`, read against the pair bit.
#[test]
fn event_object_pair_filter_compiles_and_evaluates() {
    use gx_prog::filter::needs;
    let st = Subtypes::default();
    let ir = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::DealtDamageTo(gx_ir::filter::ObjRef::EventSubject),
    ]);
    let f = gx_compile::filter::compile_with(&ir, Site::Other, &st, gx_compile::filter::fills::INTERVENING)
        .expect("compiles where the event is filled");
    assert_eq!(f.atoms[0].kind, atom::DEALT_DAMAGE_TO_EVENT_OBJECT);
    assert!(f.reads_damage_pair());
    assert_eq!(f.needs & (needs::MARK | needs::EVENT_PLAYER), needs::MARK | needs::EVENT_PLAYER);
    let cx = FilterCx::default();
    assert!(filter::test(&f, &creature(turn_history::DEALT_TO_EVENT), &cx));
    assert!(!filter::test(&f, &creature(turn_history::DAMAGED_BY_SOURCE), &cx));
    // A site that does not fill the event's object refuses it.
    let none = gx_compile::filter::compile_with(&ir, Site::Other, &st, 0);
    assert!(none.is_err());
}
