//! Regression tests for #507: mutant zone moves outside `emit` dirty the
//! facets a zone move changes (`owed_moves`, `words_after`), and
//! `StubSpellStays` does not move a blank ceased slot (`zone::NONE`) back
//! onto the stack.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::{self, Pin};
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};
use gx_state::event::facet;
use gx_state::zone;

/// Running the scenario that kills `UnattachedLeaves` under that mutation
/// moves the unattached Equipment to its owner's graveyard and dirties
/// `ZONE | INCARNATION | ORDER | CE` on the moved slot (D4, D11).
#[test]
fn unattached_leaves_move_dirties_zone_facets() {
    let m = Mutation::by_name("UnattachedLeaves").expect("UnattachedLeaves");
    let (_, ids) = Mutation::all()
        .find(|(mut_id, _)| *mut_id == m)
        .expect("UnattachedLeaves ALL row");

    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = run::files(&root)
        .into_iter()
        .find(|p| {
            let text = std::fs::read_to_string(p).expect("read scenario");
            let sc = dsl::parse(&text).expect("parse scenario");
            sc.cites.iter().any(|c| ids.contains(&c.item.as_str()))
        })
        .expect("scenario citing UnattachedLeaves CR id");

    let mut engine = CoreEngine::mutant(m);
    let res = run::run_file(&root, &path, &inputs.pin, &mut engine);
    assert!(
        matches!(res.outcome, Outcome::Fail(_)),
        "UnattachedLeaves must kill {}: {:?}",
        res.path,
        res.outcome
    );

    let want = facet::ZONE | facet::INCARNATION | facet::ORDER | facet::CE;
    let moved = engine
        .inspect(|r, d| {
            let gy = zone::graveyard(0);
            let si = r
                .slots
                .iter()
                .position(|s| s.zone == gy && s.card != 0)
                .expect("moved equipment slot in p1 graveyard");
            (si, d.dirty_slot(si))
        })
        .expect("game present");

    assert_eq!(
        moved.1 & want,
        want,
        "slot {} moved by UnattachedLeaves missed dirty facets: got {:#x}, want {:#x}",
        moved.0,
        moved.1,
        want
    );
}

/// `words_after` (`PaidToExile`) dirties `ZONE | INCARNATION | ORDER | CE`
/// on the slot it moves from a graveyard to exile (D4, D11).
#[test]
fn paid_to_exile_move_dirties_zone_facets() {
    let text = "\
scenario paid-to-exile-dirty
cites 701.21a
source cr-rule 701.21a
seats 2
format duel
def \"Ember Totem\" artifact activated {1} \"GAIN_LIFE ctx.controller, #3; RET\" cost sacrifice this

[setup]
card p1 battlefield \"Ember Totem\" as @totem
mana p1 {1}
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
turn p1 main1
priority p1

[actions]
p1 activate @totem

[expect]
zone @totem graveyard
";
    let sc = dsl::parse(text).expect("parses");
    let m = Mutation::by_name("PaidToExile").expect("PaidToExile");
    let mut engine = CoreEngine::mutant(m);
    let outcome = run::run(&sc, &Pin::parse("701.21a\n"), &mut engine);
    assert!(
        matches!(outcome, Outcome::Fail(_)),
        "PaidToExile must fail graveyard expectation: {outcome:?}"
    );

    let want = facet::ZONE | facet::INCARNATION | facet::ORDER | facet::CE;
    let moved = engine
        .inspect(|r, d| {
            let exile = zone::exile(r.n);
            let si = r
                .slots
                .iter()
                .position(|s| s.zone == exile && s.card != 0)
                .expect("moved totem slot in exile");
            (si, d.dirty_slot(si))
        })
        .expect("game present");

    assert_eq!(
        moved.1 & want,
        want,
        "slot {} moved by PaidToExile missed dirty facets: got {:#x}, want {:#x}",
        moved.0,
        moved.1,
        want
    );
}

/// Under `StubSpellStays`, a copy of a no-effect spell that resolves and
/// ceases to exist (CR 704.5e -> blank slot `card == 0`, `zone::NONE`)
/// stays `zone::NONE` and is never moved back onto the stack.
#[test]
fn stub_spell_stays_leaves_ceased_copy_slot_none() {
    let text = "\
scenario stub-copy-ceases
cites 608.3a
source cr-rule 608.3a
seats 2
format duel
def \"Blank Bolt\" instant cost {R}
def \"Echo Rite\" instant cost {U} target spell does \"COPY_STACK_OBJECT r1, r0, ctx.controller; RET\"

[setup]
card p1 hand \"Blank Bolt\" as @bolt
card p1 hand \"Echo Rite\" as @echo
mana p1 {R}{U}
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
turn p1 main1
priority p1

[actions]
p1 cast @bolt
p1 cast @echo target @bolt
p1 pass
p2 pass
p1 pass
p2 pass

[expect]
count p1 graveyard 1
";
    let sc = dsl::parse(text).expect("parses");
    let m = Mutation::by_name("StubSpellStays").expect("StubSpellStays");
    let mut engine = CoreEngine::mutant(m);
    let outcome = run::run(&sc, &Pin::parse("608.3a\n"), &mut engine);
    assert_eq!(outcome, Outcome::Pass, "fixture must run to completion");

    let blank_on_stack = engine
        .inspect(|r, _| {
            let stack = zone::stack(r.n);
            r.slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.card == 0 && s.zone != zone::NONE)
                .map(|(i, s)| (i, s.zone, stack))
                .collect::<Vec<_>>()
        })
        .expect("game present");

    assert!(
        blank_on_stack.is_empty(),
        "blank ceased stub copy slot must stay zone::NONE, found: {blank_on_stack:?}"
    );
}
