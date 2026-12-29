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
            atom::FACT,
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
    // The combat-only card reads the combat row, which has a gate of its own.
    assert_eq!(reads, 6, "every any-damage row sets the gate its seat row needs");
    // Both `c0ebc1df` and `ccb0f59b` now lower and compile with their damage-pair filters.
    for id in ["c0ebc1df-51ea-413b-bb88-7666a53ad783", "ccb0f59b-7947-4563-9e16-5d23246f4232"] {
        let l = ix
            .lower_one(id)
            .expect("lower")
            .unwrap_or_else(|| panic!("{id} lowers"));
        let row = gx_compile::layout::compile(&l.card, &st)
            .unwrap_or_else(|e| panic!("{id} compiles: {e}"));
        assert!(row.reads_damage_pairs() || id == "ccb0f59b-7947-4563-9e16-5d23246f4232");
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

/// CR 702.122c, 702.171c: each side of "crewed or saddled this turn" is one atom, whose value says
/// which of the two was tapped; it sets the program's bit, and only the event's object needs an event.
#[test]
fn a_crewed_pair_compiles_to_one_atom_and_evaluates() {
    use gx_ir::cost::PowerTap;
    use gx_ir::filter::ObjRef;
    use gx_prog::filter::atom::crewed;
    let st = Subtypes::default();
    let site = gx_compile::filter::fills::INTERVENING;
    for (ir, value) in [
        (Filter::Crewed(PowerTap::Crew, ObjRef::Source), crewed::SOURCE),
        (Filter::Crewed(PowerTap::Crew, ObjRef::EventSubject), crewed::EVENT_OBJECT),
        (
            Filter::Crewed(PowerTap::Saddle, ObjRef::EventSubject),
            crewed::EVENT_OBJECT | crewed::SADDLED,
        ),
        (Filter::CrewedBy(PowerTap::Crew, ObjRef::Source), crewed::BY_SOURCE),
    ] {
        let f = gx_compile::filter::compile_with(&ir, Site::Other, &st, site).expect("compiles");
        assert_eq!((f.atoms[0].kind, f.atoms[0].value), (atom::CREWED, value), "{ir:?}");
        assert!(f.reads_crewed() && !f.reads_damage_pair());
        assert_eq!(f.reads_event_object(), crewed::names_event(value), "{ir:?}");
        let cx = FilterCx::default();
        assert!(filter::test(&f, &creature(turn_history::CREWED), &cx));
        assert!(!filter::test(&f, &creature(turn_history::DEALT_TO_EVENT), &cx));
    }
    for other in [
        Filter::CrewedBy(PowerTap::Crew, ObjRef::EventSubject),
        Filter::Crewed(PowerTap::Neither, ObjRef::Source),
    ] {
        assert!(gx_compile::filter::compile_with(&other, Site::Other, &st, site).is_err());
    }
}

/// CR 400.7, 404.1, 500.4: "put into a graveyard from <zone> this turn" compiles
/// to one `ARRIVED_THIS_TURN` atom whose value is the zone's code (any zone: 0),
/// shares `needs::DEFENDER`, and matches the code in `blocked_by` bits 5 to 7; a
/// zone the code cannot tell apart refuses.
#[test]
fn arrived_this_turn_compiles_to_the_zone_code_and_evaluates() {
    use gx_ir::filter::{Arrival, Zone};
    use gx_prog::filter::{atom::arrived, blocked_by};
    let st = Subtypes::default();
    let cx = FilterCx::default();
    let at = |code: u8| Candidate {
        sig: 1u128 << (sig::TYPES + type_bit(CardType::Creature)),
        blocked_by: blocked_by::arrived(code),
        ..Candidate::default()
    };
    const CODES: [u8; 6] = [0, 1, 2, 3, arrived::MILLED, arrived::DISCARDED];
    let cases = [
        (Arrival::From(Zone::Battlefield), arrived::BATTLEFIELD, [false, true, false, false, false, false]),
        (Arrival::From(Zone::Library), arrived::LIBRARY, [false, false, true, false, true, false]),
        (Arrival::Anywhere, arrived::ANY, [false, true, true, true, true, true]),
        (Arrival::Milled, arrived::MILLED, [false, false, false, false, true, false]),
        (Arrival::Discarded, arrived::DISCARDED, [false, false, false, false, false, true]),
    ];
    for (from, code, want) in cases {
        let ir = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::ArrivedThisTurn(from)]);
        let f = compile(&ir, Site::Other, &st).expect("compiles");
        assert_eq!((f.atoms_n, f.atoms[0].kind), (1, atom::ARRIVED_THIS_TURN));
        assert_eq!((f.atoms[0].cmp, f.atoms[0].value), (cmp::EQ, i16::from(code)));
        assert!(f.reads_defender() && f.reads_arrived() && !f.reads_turn_history());
        assert_ne!(f.self_reads & facet::DESIGNATION, 0);
        for (c, w) in CODES.into_iter().zip(want) {
            assert_eq!(filter::test(&f, &at(c), &cx), w, "{from:?} on code {c}");
        }
        let neg = Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::ArrivedThisTurn(from))),
        ]);
        let n = compile(&neg, Site::Other, &st).expect("negated compiles");
        for (c, w) in CODES.into_iter().zip(want) {
            assert_eq!(filter::test(&n, &at(c), &cx), !w, "not {from:?} on code {c}");
        }
    }
    let hand = Filter::ArrivedThisTurn(Arrival::From(Zone::Hand));
    let e = compile(&hand, Site::Other, &st).expect_err("hand is not a code");
    assert_eq!(e, "engine:arrived from zone");
}

/// CR 400.7, 404.1, 608.2h: the 20 release cards whose one refusal was
/// `ObjectFilter::ArrivedThisTurn` (08dcda8e of list 098 among them: the nonland
/// cards put into a target player's graveyard from the battlefield this turn)
/// lower and compile, and each row asks the engine to record arrivals
/// (`Row::reads_arrivals`), or the count would read a code nobody wrote.
#[test]
fn release_arrived_cards_compile_and_read_arrivals() {
    use gx_front::{lower::index::Index, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let st = Subtypes::default();
    let ids = concat!(
        "08dcda8e-704d-444e-a7ca-34586a7f42a7 0e26b429-0469-474a-818a-2d4696c38a05 ",
        "15cef63b-903e-4f1b-a128-e59157e07c36 175c76c8-f36c-4948-aaa8-0208eac5f0d3 ",
        "19f5a25a-97fc-41e6-bb26-7c35f4b4e37c 1b9a5170-39c0-4cbf-a041-f3c15f1359ae ",
        "2fbb6703-3517-4117-9ca4-45e90a6216ce 48060406-dd5a-4df5-84e9-3e797f0248cd ",
        "4ee401bf-dc86-41a9-84f9-57aa0a314d08 5fd78088-53db-453b-90a3-b8426b0a8269 ",
        "8a1e8435-16f2-475b-a8a9-7b9f0cf4594a 97cb993c-90ae-49ff-8ccb-b4fe317a43ef ",
        "bb7389fa-ab01-4ca2-bd18-03cf5b4cedf6 c1d54d0c-53fc-474c-ba89-2aa1be3bf27d ",
        "c6dc70de-4fa5-466b-af28-0ced885d4e12 cfb23c6b-6e4a-4fc9-b3bb-a3ddc2ba06b8 ",
        "d03fd358-ff3f-45ab-9601-07dbb535cb51 e3559565-0512-4525-addb-bf27903bcd13 ",
        "eff736bc-d311-4bef-9c7e-de4ebe32e46f f6ed46e2-08f9-4e89-aae3-e5dd7f30f007"
    );
    for id in ids.split_whitespace() {
        let l = ix.lower_one(id).expect("lower").unwrap_or_else(|| panic!("not lowered: {id}"));
        let row = gx_compile::layout::compile(&l.card, &st)
            .unwrap_or_else(|e| panic!("compile refused {id}: {e}"));
        assert!(row.reads_arrivals(), "{id} must ask for the arrival record");
    }
    // A damage-pair card of the test above reads no arrival.
    let other = "031ddf1e-afcf-4b09-8859-4df0f0ab5dcf";
    let l = ix.lower_one(other).expect("lower").expect("lowered");
    let row = gx_compile::layout::compile(&l.card, &st).expect("compiles");
    assert!(!row.reads_arrivals());
}

/// CR 510.2, 120.3a: each card that asks which players were dealt combat damage by what turns the record on
/// (`Row::reads_combat_seats`), whatever holds its filter: a target, a trigger, a routine's constants or
/// a condition; a card that asks for damage of any kind does not.
#[test]
fn release_combat_seat_cards_turn_their_record_on() {
    use gx_front::{lower::index::Index, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let st = Subtypes::default();
    let reads = |id: &str| {
        let l = (ix.lower_one(id).expect("lower")).unwrap_or_else(|| panic!("{id} lowers"));
        let row = gx_compile::layout::compile(&l.card, &st);
        row.unwrap_or_else(|e| panic!("{id} compiles: {e}"))
            .reads_combat_seats()
    };
    for id in [
        "1a20e805-c80b-4710-917b-706d29ec395e",
        "2eb1b429-8d11-42f3-8815-5a60b6a4e2d5",
        "6e64f1e0-ddd6-4ee7-8797-086e234b02e8",
        "ccb0f59b-7947-4563-9e16-5d23246f4232",
    ] {
        assert!(reads(id), "{id}");
    }
    assert!(!reads("43f89524-4b22-4707-9aba-6eb4c01d75dc"), "any damage");
}
