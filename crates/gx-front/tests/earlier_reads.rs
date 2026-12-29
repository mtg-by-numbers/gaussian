//! A later instruction that reads what an earlier one of the same body moved
//! (`lower::results`, CR 608.2c). Real cards, cited by Oracle id. Skips, saying so,
//! when the release is absent.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram;

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("earlier_reads: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// The lowered card `id` as debug text, or its refusal reasons.
fn read(id: &str) -> Option<Result<String, Vec<String>>> {
    let (schema, faces) = named_faces::faces(release, include_str!("earlier_reads.rs"))?;
    let f = faces.iter().find(|f| f.oracle_id == id);
    let f = f.unwrap_or_else(|| panic!("{id} is in the release"));
    Some(lower::judge(&schema, f).map(|l| format!("{:?}", l.card)))
}

/// Each read and the IR it lowers to: the earlier instruction's effect index and the test
/// of what it moved.
const READS: &[(&str, &[&str])] = &[
    // Cards returned to your hand: those you own (CR 108.3).
    ("2cce7250-f8f9-4c0a-87b1-ba3c5b8ed6b3", &["Count(MovedWhere(0, Owner(You)))"]),
    // The creature cards of a mill, then what they became (CR 400.7).
    (
        "324493fc-a205-4177-aa94-cf4672844c81",
        &["Set(MovedWhere(1, Type(Creature)))", "on: Objects(Created(2))", "hold: Some(Created(2))"],
    ),
    // One of the instant and sorcery cards of a mill, inside a "may".
    (
        "8ebf337d-eac0-40de-978c-3a8fc3bbe03c",
        &["set: MovedWhere(0, AnyOf([Type(Instant), Type(Sorcery)]))"],
    ),
    // The exiled top card's own numbers (CR 608.2h), by a word and by the result.
    (
        "f39777be-39af-4a97-a70d-824d713bf145",
        &["power: Expr(Sum(Power, Moved(0)))", "toughness: Expr(Sum(Toughness, Moved(0)))"],
    ),
    ("18591d9e-c9f5-4ae8-aee1-8580bc8fa600", &["Expr(Sum(ManaValue, Moved(0)))"]),
    ("7c5cd912-eddb-47c8-a31b-8ad2af46abd3", &["power: Expr(Sum(ManaValue, Moved(0)))"]),
    // "Dies this way": in a graveyard (CR 700.4).
    (
        "003bf21f-6815-4098-a186-aa15f5947541",
        &["Compare(Count(MovedWhere(0, Zone(Graveyard))), Gt, Fixed(0))"],
    ),
    (
        "daa86c76-aacb-4244-9639-81f758c634b2",
        &["Compare(Count(MovedWhere(0, Zone(Graveyard))), Gt, Fixed(0))"],
    ),
    // "If a land / an artifact / one you controlled or a token was destroyed this way".
    (
        "55281479-9d30-4f3e-afd0-66b0df5de68c",
        &["Compare(Count(MovedWhere(0, Type(Land))), Ge, Fixed(1))"],
    ),
    (
        "cb19d2f7-0511-4c66-ba4c-f38516920c20",
        &["Compare(Count(MovedWhere(0, Type(Artifact))), Ge, Fixed(1))"],
    ),
    (
        "b9d51e07-851f-4b7b-bffe-7c1efff0714c",
        &["Compare(Count(MovedWhere(0, AnyOf([Controller(You), Token]))), Ge, Fixed(1))"],
    ),
    // "If a permanent was returned this way", "if it was a token".
    (
        "8ecd3743-7c32-41ce-9ac1-c8c855a47302",
        &["Compare(Count(MovedWhere(0, Any)), Ge, Fixed(1))"],
    ),
    (
        "f17b9356-a329-4f89-b690-afc2eaff4977",
        &["Compare(Count(MovedWhere(0, Token)), Ge, Fixed(1))"],
    ),
    // What each player of a loop moved: the cards they own, the permanents they
    // controlled (CR 108.3, 608.2h), and the ones still in exile.
    (
        "c527eb80-ccac-40b8-8377-c31121613128",
        &["Sub(Count(MovedWhere(0, Owner(Bound(0)))), Fixed(1))"],
    ),
    (
        "2e3ee458-fa3f-4452-ab95-5a7fb5a0483b",
        &["Not(Compare(Count(MovedBefore(0, Controller(Bound(0)))), Gt, Fixed(0)))"],
    ),
    (
        "9e6a3df4-67a3-452e-a6ef-f04dbadb21ef",
        &["Set(MovedWhere(0, AllOf([Zone(Exile), Owner(Bound(0))])))"],
    ),
    (
        "65bc4f8a-3226-4648-862b-3f62736ff1ae",
        &["Compare(Count(MovedWhere(0, Owner(Bound(0)))), Gt, Fixed(0))"],
    ),
    // "Each player who did not": none of what the loop moved was theirs, a permanent by who
    // controlled it, a card by its owner.
    (
        "3909ff79-2103-407c-a812-a5a5a996fce2",
        &["Not(Compare(Count(MovedBefore(0, Controller(Bound(0)))), Gt, Fixed(0)))"],
    ),
    (
        "53ee4254-fef7-49ec-aafc-0320987764e6",
        &["Not(Compare(Count(MovedWhere(1, Owner(Bound(0)))), Gt, Fixed(0)))"],
    ),
    // "For each opponent who does": one card a player.
    ("06e1c0fa-767c-4204-972f-d98f770d85f3", &["Count(Moved(1))"]),
    // The same of an act that moves nothing: a number that goes up inside the "may".
    ("cc4f1023-09e4-4f27-8712-be72e9694a80", &["BindValue(0, Fixed(0))"]),
    // The set an effect acted on (CR 611.2c), also in an overload's text.
    ("e0d221da-16cd-4399-830f-eecc9a0912eb", &["Untap(Affected(0))"]),
    ("59925461-99f5-4217-8343-49c9b1ce24c1", &["Affected(0)"]),
    // Lowered, and refused by the compiler: a discard by several players, and a set of
    // destroyed targets returned.
    (
        "878e5e0d-beb9-4f8d-a640-62140c907e52",
        &["Count(MovedWhere(0, Owner(You)))"],
    ),
    (
        "5c780dda-ee76-482a-a610-53c321c4fdec",
        &["MovedWhere(0, Zone(Graveyard))"],
    ),
    // Of what was destroyed, the creature cards now in one player's graveyard: its owner's (CR 400.3).
    (
        "7024532b-f99b-43a7-b0ed-5b3e7ec7592b",
        &["MovedWhere(128, AllOf([Zone(Graveyard), Owner(You), Type(Creature), Not(Token)]))"],
    ),
    // The cards milled before the read in the "if they don't" of what an opponent may let you do:
    // the question and its answer are one effect.
    ("3494a575-f68e-4e78-9f6b-142cd8a0edea", &["Expr(Sum(ManaValue, Moved(0)))"]),
    // The one revealed card's own numbers (CR 608.2h).
    (
        "0c1e2bb8-0629-466c-b435-c4c71cdc755d",
        &["Expr(Sum(Toughness, Moved(0)))", "Expr(Sum(Power, Moved(0)))"],
    ),
    // The lands among what each player sacrificed, by who controlled them (CR 608.2h): who may
    // search, and for how many. The compiler refuses the count.
    (
        "5b8b1f03-9e2e-40f2-97e0-c9fb8d780d56",
        &[
            "Compare(Count(MovedBefore(0, AllOf([Controller(Bound(0)), Type(Land)]))), Gt, Fixed(0))",
            "max: Count(MovedBefore(0, AllOf([Type(Land), Controller(Bound(0))])))",
        ],
    ),
    // The cards the same arm moved are found in the public zone they went to (CR 400.7j, 608.2c).
    (
        "658bccf8-fe73-4d6a-b37b-7a58034e5e5d",
        &["from: Set(MovedWhere(0, AllOf([Zone(Graveyard), Owner(You)])))"],
    ),
    // An exile of one arm that lasts until the source leaves (CR 610.3a).
    (
        "0f35cf85-6783-4d69-b5e6-a81f7c1f21e7",
        &["Move(One(Target(0)), Exile), ReturnAfter { objects: Moved(0), until: Source }"],
    ),
    // The total power of permanents sacrificed, each as it last was (CR 608.2h).
    ("37f6bbb8-2136-4f03-966c-85d72180e71f", &["n: Expr(Sum(Power, Moved(0)))"]),
    // The total power of the cards chosen among those milled, in exile.
    (
        "da394a25-79c9-4b75-9ce6-741f64ae6913",
        &["Sum(Power, MovedWhere(1, Zone(Exile)))"],
    ),
    // The controller of each object exiled does the steps for it (CR 608.2h).
    (
        "1a240953-26e0-429f-9663-dcfe5bc2c1c7",
        &["set: Moved(0)", "player: ControllerOf(Bound(0))"],
    ),
    ("f08e835a-7827-4fdc-8dcf-ae74507da052", &["set: Moved(0)"]),
    // A delayed trigger keeps how many were exiled as its number (CR 603.7c).
    (
        "640a7d2c-42c4-4ea7-bd5b-72f12a65785e",
        &["number: Some(Count(Moved(128)))", "count: Expr(EventAmount)"],
    ),
    // Every card of a graveyard but the ones moved, and those moved that a player controls.
    (
        "0fb9a8a2-4331-4259-9460-a37397554962",
        &["Without(Zone { zone: Graveyard, players: Some(One(Bound(0)))", ", Moved(1))"],
    ),
    (
        "a5866d5e-ee03-4bca-9964-0d391eae9011",
        &["Without(Zone { zone: Graveyard, players: Some(One(You))", ", Moved(0))"],
    ),
    (
        "a5b0f351-5536-41ec-aa09-1e5344a0effb",
        &["Count(MovedWhere(0, AllOf([Zone(Battlefield), Controller(Bound(0))])))"],
    ),
    // Whether the spell was countered (CR 701.6a).
    (
        "bc2f807b-555d-4a62-ab14-75fe62c64b97",
        &["Kept(128, Counter(One(Target(0)), Graveyard))", "Count(Moved(128)), Gt, Fixed(0)"],
    ),
];

#[test]
fn a_later_instruction_reads_what_an_earlier_one_moved() {
    for (id, want) in READS {
        let Some(got) = read(id) else { return };
        let got = got.unwrap_or_else(|e| panic!("{id}: {e:?}"));
        for w in *want {
            assert!(got.contains(w), "{id}: no {w} in {got}");
        }
    }
}

/// Reads that name no one instruction, or that the typed form writes as another text would
/// be written, refuse by name.
const REFUSED: &[(&str, &str)] = &[
    // Those destroyed, on the battlefield they were taken from: no object is there now (CR 400.7).
    ("21c77cdb-9ba1-4621-b096-7eb94c076cef", "shape:earlier zone"),
    // Two instructions do the action the word names.
    ("9567d963-4815-466b-a319-6d138b6a0cd2", "shape:earlier ambiguous"),
];

#[test]
fn a_read_that_could_mean_something_else_refuses() {
    for (id, why) in REFUSED {
        let Some(got) = read(id) else { return };
        let got = got.expect_err(id);
        assert!(got.iter().any(|r| r == why), "{id}: {why} is not in {got:?}");
    }
}

/// A card taken from a graveyard to a hand is `m1_l19`'s read, as before this lane.
#[test]
fn a_card_returned_from_a_graveyard_keeps_its_own_reading() {
    let id = "f9485c76-122d-4faf-9194-b84ed9c41378";
    let Some(got) = read(id) else { return };
    let got = got.unwrap_or_else(|e| panic!("{id}: {e:?}"));
    assert!(got.contains("Expr(Of(ColorCount, Target(0)))"), "{got}");
}

/// `v` with each triggered ability's "if" set to `iff` (CR 603.4).
fn with_if(v: &mut Value, iff: &Value) {
    match v {
        Value::Obj(m) => {
            for (k, x) in m.iter_mut() {
                if k == "intervening_if" {
                    *x = iff.clone();
                } else {
                    with_if(x, iff);
                }
            }
        }
        Value::Arr(xs) => xs.iter_mut().for_each(|x| with_if(x, iff)),
        _ => {}
    }
}

/// An "if" condition of the trigger is one effect before the body's (CR 603.4), so the
/// earlier instruction is effect 1 and not 0.
#[test]
fn a_leading_condition_moves_the_index() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("earlier_reads.rs")) else {
        return;
    };
    let iff = json::parse(IF_YOUR_TURN.as_bytes()).expect("json");
    for (id, want) in [
        ("8ecd3743-7c32-41ce-9ac1-c8c855a47302", "Count(MovedWhere(1, Any))"),
        ("8ebf337d-eac0-40de-978c-3a8fc3bbe03c", "set: MovedWhere(1, AnyOf("),
        ("f39777be-39af-4a97-a70d-824d713bf145", "Sum(Toughness, Moved(1))"),
    ] {
        let f = faces.iter().find(|f| f.oracle_id == id).expect("in the release");
        let mut f = f.clone();
        with_if(&mut f.card, &iff);
        let got = lower::judge(&schema, &f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let got = format!("{:?}", got.card);
        assert!(got.contains(want), "{id}: no {want} in {got}");
    }
}

/// "If it's your turn".
const IF_YOUR_TURN: &str =
    r#"{"args":{"kind":"AbilityController"},"kind":"PlayerIsActive"}"#;
