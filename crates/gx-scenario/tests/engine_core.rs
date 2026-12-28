//! `CoreEngine`, the scenario engine over gaussian's store and `exec`: each
//! test runs a small scenario and checks the outcome, and where the outcome
//! alone cannot tell, the store through `CoreEngine::inspect`
//! (docs/hld/16-scenarios.md, "gaussian implements `Engine`"; AUDIT-w3 W3-15). The engine arms the checking
//! allocator around every `emit` and `exec` and refuses an action that
//! allocates, so a `Pass` here also proves zero allocations in core code.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, CoreEngine, Outcome};
use gx_state::event::EventKind;
use gx_state::event::facet::{self, FacetSet};
use gx_state::zone::Cause;

fn pin() -> Pin {
    Pin::parse("119.5\n")
}

/// A scenario citing 119.5 with `seats`, a `[setup]` block and a body.
fn scn(seats: u8, setup: &str, body: &str) -> dsl::Scenario {
    let text = format!(
        "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats {seats}\n[setup]\n{setup}\n{body}"
    );
    dsl::parse(&text).unwrap_or_else(|p| panic!("parse: {p:?}"))
}

/// Runs a two-seat scenario on a fresh engine; the engine is kept for `inspect`.
fn go(setup: &str, body: &str) -> (Outcome, CoreEngine) {
    let mut e = CoreEngine::new();
    let o = run::run(&scn(2, setup, body), &pin(), &mut e);
    (o, e)
}

fn is_fail(o: &Outcome) -> bool {
    matches!(o, Outcome::Fail(_))
}

const TURN: &str = "turn p1 main1";

fn bit(f: FacetSet) -> usize {
    f.trailing_zeros() as usize
}

/// F6: seat counter names map to gx-state's fixed ids (CR 122.1f, 122.1g),
/// whatever object counter kinds were named first.
#[test]
fn seat_counter_names_map_to_the_fixed_ids() {
    let (o, mut e) = go(
        &format!("card p1 battlefield \"Bear\" as @b counter p1p1 1\n{TURN}"),
        "[actions]\np1 op ADD_COUNTERS p2 energy 3\np1 op ADD_COUNTERS p2 poison 2\n\
         [expect]\ncounter @b p1p1 1\n",
    );
    assert_eq!(o, Outcome::Pass);
    let got = e.inspect(|r, _| {
        let s = r.seats[1];
        (s.poison, s.rad, s.energy)
    });
    assert_eq!(got, Some((2, 0, 3)), "poison, rad, energy of p2");
}

/// F7: a tape result of another purpose is a divergence (03 "Tape runs out",
/// 16 "Failure modes", CR 705.1).
#[test]
fn a_pick_on_the_tape_does_not_answer_a_coin_flip() {
    let lib = format!("card p1 library \"Moss Plot\" x 2\n{TURN}");
    let (o, _) = go(
        &lib,
        "[actions]\ntape pick 2 0\np1 op FLIP p1\n[expect]\ntape-empty\n",
    );
    assert!(is_fail(&o), "{o:?}");
    let (o, _) = go(
        &lib,
        "[actions]\ntape coin tails\np1 op FLIP p1\n[expect]\ntape-empty\nevents Chance 1\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// F7: a shuffle result names its seat; another seat's shuffle does not read it (CR 701.24a).
#[test]
fn a_shuffle_result_is_for_its_own_seat() {
    let libs =
        format!("card p1 library \"Moss Plot\" x 2\ncard p2 library \"Tide Shoal\" x 2\n{TURN}");
    let (o, _) = go(
        &libs,
        "[actions]\ntape shuffle p2 2 1\np1 op SHUFFLE p1\n[expect]\ntape-empty\n",
    );
    assert!(is_fail(&o), "{o:?}");
    let (o, _) = go(
        &libs,
        "[actions]\ntape shuffle p1 2 1\np1 op SHUFFLE p1\n[expect]\ntape-empty\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// A cause word fills the op's cause slot and reaches
/// the event (CR 701.8: a destroy is its own cause); an unknown word fails.
#[test]
fn an_op_takes_its_cause_word() {
    let bear = format!("card p1 battlefield \"Bear\" as @b\n{TURN}");
    for (word, cause) in [("destroy", Cause::Destroy), ("sacrifice", Cause::Sacrifice)] {
        let (o, e) = go(
            &bear,
            &format!(
                "[actions]\np1 op MOVE @b graveyard {word}\n[expect]\nzone @b graveyard\nevents ZoneMove 1\n"
            ),
        );
        assert_eq!(o, Outcome::Pass, "{word}");
        let got = e.last(EventKind::ZoneMove).map(|ev| ev.cause);
        assert_eq!(got, Some(cause as u8), "{word}");
    }
    let (o, _) = go(
        &bear,
        "[actions]\np1 op MOVE @b graveyard smite\n[expect]\nzone @b graveyard\n",
    );
    assert!(is_fail(&o), "{o:?}");
}

/// F14: a typo after the operands fails the scenario; only `may` is not-impl (for an op no lane takes it on: `choose` takes DRAW).
#[test]
fn an_extra_op_argument_fails_and_may_is_not_impl() {
    let bear = format!("card p1 battlefield \"Bear\" as @b\ncard p1 library \"Moss Plot\"\n{TURN}");
    let (o, _) = go(
        &bear,
        "[actions]\np1 op TAP @b sideways\n[expect]\ntapped @b\n",
    );
    assert!(is_fail(&o), "{o:?}");
    let (o, _) = go(
        &bear,
        "[actions]\np1 op GAIN_LIFE p1 3 may\n[expect]\nlife p1 23\n",
    );
    assert!(matches!(o, Outcome::NotImpl(_)), "{o:?}");
}

/// F14: an object operand is a handle or a seat, never a raw number.
#[test]
fn an_int_is_refused_for_an_object_operand() {
    let (o, _) = go(
        &format!("card p1 battlefield \"Bear\" as @b\n{TURN}"),
        "[actions]\np1 op TAP 0\n[expect]\nuntapped @b\n",
    );
    assert!(is_fail(&o), "{o:?}");
}

/// F14: numbers past i32 are refused, never truncated (CR 107.1, 119.5).
#[test]
fn a_life_past_i32_is_refused_not_truncated() {
    let (o, _) = go(
        TURN,
        "[actions]\np1 op SET_LIFE p1 4294967306\n[expect]\nlife p1 10\n",
    );
    assert!(is_fail(&o), "{o:?}");
    let (o, _) = go(
        &format!("life p1 4294967306\n{TURN}"),
        "[expect]\nlife p1 10\n",
    );
    assert!(is_fail(&o), "{o:?}");
}

/// F15: a counter on a stale handle is no live object, not zero (CR 400.7).
#[test]
fn a_counter_on_a_stale_handle_differs() {
    let (o, _) = go(
        &format!("card p1 battlefield \"Bear\" as @b counter p1p1 1\n{TURN}"),
        "[actions]\np1 op MOVE @b graveyard\n[expect]\ncounter @b p1p1 0\n",
    );
    assert!(is_fail(&o), "{o:?}");
}

/// F15: reading counters writes nothing to the run's event log.
#[test]
fn observing_counters_adds_no_events() {
    let (o, _) = go(
        &format!("card p1 battlefield \"Bear\" as @b counter p1p1 2\n{TURN}"),
        "[actions]\np1 op TAP @b\n[expect]\ncounter @b p1p1 2\ncounter @b p1p1 2\nevents Tap 1\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// F16: `priority` before `turn` still holds (16's setup order is free).
#[test]
fn priority_and_turn_compose_in_any_order() {
    let (o, mut e) = go("priority p2\nturn p1 main1", "[expect]\nlife p1 20\n");
    assert_eq!(o, Outcome::Pass);
    assert_eq!(
        e.inspect(|r, _| (r.header.seat_fields[1], r.header.seat_fields[3])),
        Some((0, 1))
    );
}

/// F16: a seat's second commander is commander 1; a third is refused (CR 903.3,
/// 702.124 partner; glossary `cmdr`).
#[test]
fn two_commanders_get_their_own_markers() {
    let two = format!("commander p1 \"A\" as @a\ncommander p1 \"B\" as @b\n{TURN}");
    let (o, mut e) = go(&two, "[expect]\nzone @a command\nzone @b command\n");
    assert_eq!(o, Outcome::Pass);
    let marks = e.inspect(|r, _| {
        let mut m: Vec<u8> = r
            .slots
            .iter()
            .map(|s| s.cmdr & 3)
            .filter(|&c| c != 0)
            .collect();
        m.sort_unstable();
        m
    });
    assert_eq!(marks, Some(vec![1, 2]));
    let (o, _) = go(
        &format!("commander p1 \"C\"\n{two}"),
        "[expect]\nzone @a command\n",
    );
    assert!(is_fail(&o), "{o:?}");
}

/// F16, W3-15: setup's direct writes dirty and bump their facets, so `derived` sees them (D11).
#[test]
fn setup_writes_are_seen_by_derived() {
    let (o, mut e) = go(
        &format!(
            "life p1 7\ncard p1 battlefield \"Bear\" as @b sick controller p2 face-down\n{TURN}"
        ),
        "[expect]\nlife p1 7\n",
    );
    assert_eq!(o, Outcome::Pass);
    let seen = e.inspect(|r, d| {
        let slot = r
            .slots
            .iter()
            .position(|s| s.card != 0)
            .unwrap_or(usize::MAX);
        let gens = [
            facet::LIFE,
            facet::TURN,
            facet::TURN_PLAN,
            facet::CONTROLLER,
            facet::CONTROL_SINCE,
            facet::FACE_DOWN,
        ]
        .map(|f| d.generation(bit(f)) > 0);
        let dirty = (
            d.dirty_seat(0) & facet::LIFE != 0,
            d.dirty_slot(slot) & (facet::CONTROLLER | facet::CONTROL_SINCE | facet::FACE_DOWN),
        );
        (gens, dirty)
    });
    let all = facet::CONTROLLER | facet::CONTROL_SINCE | facet::FACE_DOWN;
    assert_eq!(seen, Some(([true; 6], (true, all))));
}

/// F17: a zone expectation follows the card through a shuffle and a draw
/// (D20: a shuffle permutes cards across library slots; CR 121.1).
#[test]
fn a_zone_follows_its_card_through_a_shuffle() {
    let libs = format!(
        "card p1 library \"Moss Plot\" as @top\ncard p1 library \"Tide Shoal\" as @bottom\n{TURN}"
    );
    let (o, _) = go(
        &libs,
        "[actions]\ntape shuffle p1 2 1\np1 op SHUFFLE p1\np1 op DRAW p1 1\n\
         [expect]\nzone @bottom hand\nzone @top library\ncount p1 hand 1\ntape-empty\n",
    );
    assert_eq!(o, Outcome::Pass);
    let (o, _) = go(
        &libs,
        "[actions]\np1 op DRAW p1 1\n[expect]\nzone @top hand\nzone @bottom library\nlive @bottom\nstale @top\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// Flags and status expectations: tapped, untapped, damage (CR 120.3), lost and alive.
#[test]
fn setup_flags_and_status_expectations() {
    let (o, _) = go(
        &format!(
            "card p1 battlefield \"Bear\" as @b tapped\ncard p2 battlefield \"Elk\" as @e\n{TURN}"
        ),
        "[actions]\np1 op DEAL_DAMAGE @b @e 2\np1 op UNTAP @b\n\
         [expect]\nuntapped @b\nuntapped @e\ndamage @e 2\ndamage @b 0\nalive p1\nalive p2\n",
    );
    assert_eq!(o, Outcome::Pass);
    let (o, _) = go(
        &format!("card p1 battlefield \"Bear\" as @b\n{TURN}"),
        "[expect]\ntapped @b\nlost p1\n",
    );
    let Outcome::Fail(ps) = o else {
        panic!("{o:?}")
    };
    assert_eq!(ps.len(), 2, "{ps:?}");
}

/// The eight-seat layout runs a scenario past four seats (D-row: n8 store).
#[test]
fn six_seats_run_on_the_eight_seat_layout() {
    let mut e = CoreEngine::new();
    let sc = scn(
        6,
        &format!("card p6 battlefield \"Bear\" as @b\n{TURN}"),
        "[actions]\np1 op LOSE_LIFE p6 3\np1 op MOVE @b exile\n[expect]\nlife p6 17\nzone @b exile\ncount p6 battlefield 0\n",
    );
    assert_eq!(run::run(&sc, &pin(), &mut e), Outcome::Pass);
    assert_eq!(e.seats(), 6);
}

/// What `CoreEngine` cannot run yet stops the run as not-impl, never pass.
#[test]
fn unbuilt_paths_are_not_impl_or_unknown() {
    // `pass` and `tape seating` run through gx-core::control now (W3-1).
    let (o, _) = go(TURN, "[actions]\np1 pass\n[expect]\nlife p1 20\n");
    assert!(!matches!(o, Outcome::NotImpl(_)), "{o:?}");
    // A card no `def` line names has a blank face (16 "Card table").
    let (o, _) = go(
        &format!("card p1 battlefield \"Bear\" as @b\n{TURN}"),
        "[expect]\npower @b 0\nlife p1 20\n",
    );
    assert_eq!(o, Outcome::Pass);
    // `unbuilt` is a verb no lane builds, so this guard keeps a verb to check
    // whatever the lanes build (#885): an action with no frame is not-impl,
    // never a pass, and not an invalid line.
    let (o, _) = go(
        &format!("card p1 battlefield \"Bear\" as @b\n{TURN}"),
        "[actions]\np1 unbuilt @b\n[expect]\nlife p1 20\n",
    );
    assert!(matches!(o, Outcome::NotImpl(_)), "{o:?}");
}

/// #851: `loyalty N` and `defense N` on `def` lines compile into
/// `Program::has_entries` / `Program::entry`, so a planeswalker or battle cast
/// from hand enters with its printed counters and survives SBAs (CR 306.5b, 310.4b).
#[test]
fn scenario_program_exposes_loyalty_and_defense_entries() {
    let text = "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
        def \"Ash Seer\" planeswalker cost {2} loyalty 4\n\
        def \"Frontier Hold\" battle cost {2} defense 5\n\
        [setup]\n\
        card p1 hand \"Ash Seer\" as @seer\n\
        card p1 hand \"Frontier Hold\" as @hold\n\
        mana p1 {4}\n\
        card p1 library \"Filler\" x 3\n\
        card p2 library \"Filler\" x 3\n\
        turn p1 main1\n\
        priority p1\n\
        [actions]\n\
        p1 cast @seer\n\
        p1 pass\n\
        p2 pass\n\
        p1 cast @hold\n\
        p1 pass\n\
        p2 pass\n\
        [expect]\n\
        zone @seer battlefield\n\
        now-counter @seer loyalty 4\n\
        zone @hold battlefield\n\
        now-counter @hold defense 5\n";
    let sc = dsl::parse(text).expect("parses");
    assert_eq!(run::run(&sc, &pin(), &mut CoreEngine::new()), Outcome::Pass);
}

/// #852: `"defense"` in `Game::new` maps to `sba_cand::counter::DEFENSE`, so
/// `counter defense N` in setup and expect talks to combat damage and SBA 704.5w.
#[test]
fn defense_counter_name_maps_to_sba_defense_id() {
    let text = "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
        def \"Stone Brute\" creature 3/3\n\
        def \"Weak Hold\" battle\n\
        def \"Firm Hold\" battle\n\
        [setup]\n\
        card p1 battlefield \"Stone Brute\" as @brute\n\
        card p2 battlefield \"Weak Hold\" as @weak counter defense 3\n\
        card p2 battlefield \"Firm Hold\" as @firm counter defense 4\n\
        card p1 library \"Filler\" x 3\n\
        card p2 library \"Filler\" x 3\n\
        turn p1 main1\n\
        priority p1\n\
        [actions]\n\
        p1 op DEAL_DAMAGE @brute @weak 3\n\
        p1 op DEAL_DAMAGE @brute @firm 3\n\
        p1 pass\n\
        [expect]\n\
        zone @weak graveyard\n\
        zone @firm battlefield\n\
        counter @firm defense 1\n";
    let sc = dsl::parse(text).expect("parses");
    assert_eq!(run::run(&sc, &pin(), &mut CoreEngine::new()), Outcome::Pass);
}

/// #1078: Powerstone and Vibranium token faces add class-25 `{C}` mana
/// (artifact spells or any ability, CR 111.10h, 106.6) and `RestrictionIgnored`
/// drops the restriction so a nonartifact spell becomes castable.
#[test]
fn powerstone_and_vibranium_mana_restriction_and_mutant() {
    use gx_scenario::run::engine::Mutation;
    for kind in ["Powerstone", "Vibranium"] {
        let text = format!(
            "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
             def \"Mine\" sorcery cost {{R}} token 1 \"Shard\"\n\
             def \"Shard\" token-kind {kind}\n\
             def \"Cub\" creature 1/1 cost {{C}}\n\
             def \"Cog\" artifact cost {{C}}\n\
             [setup]\n\
             card p1 hand \"Mine\" as @mine\n\
             card p1 hand \"Cub\" as @cub\n\
             card p1 hand \"Cog\" as @cog\n\
             mana p1 {{R}}\n\
             await @piece \"Shard\"\n\
             card p1 library \"Filler\" x 3\n\
             card p2 library \"Filler\" x 3\n\
             turn p1 main1\n\
             priority p1\n\
             [actions]\n\
             p1 cast @mine\n\
             p1 pass\n\
             p2 pass\n\
             p1 activate @piece\n\
             [expect]\n\
             subtype @piece {kind}\n\
             pool p1 1\n\
             not-castable @cub\n\
             castable @cog\n"
        );
        let sc = dsl::parse(&text).expect("parses");
        assert_eq!(
            run::run(&sc, &pin(), &mut CoreEngine::new()),
            Outcome::Pass,
            "{kind} clean"
        );
        let m = Mutation::by_name("RestrictionIgnored").expect("RestrictionIgnored");
        let bad = run::run(&sc, &pin(), &mut CoreEngine::mutant(m));
        let Outcome::Fail(ps) = bad else {
            panic!("{kind} mutant should fail: {bad:?}");
        };
        assert!(
            ps.iter().any(|p| p.msg.contains("Castable")),
            "{kind} mutant should fail on not-castable: {ps:?}"
        );
    }
}

/// #1079: Monster and Cursed Role tokens attach on creation, apply their
/// layer-6/7b/7c statics to the enchanted creature, and fail on expectations
/// under `RoleStaticDropped`, `RoleNotAttached`, `KindEffectsLost`, and
/// `KindTypesLost`.
#[test]
fn role_monster_and_cursed_faces_and_mutants() {
    use gx_scenario::run::Failure;
    use gx_scenario::run::engine::Mutation;

    let cases: [(&str, &str); 2] = [
        (
            "RoleMonster",
            "power @cat 3\ntoughness @cat 3\nhas-keyword @cat trample\n",
        ),
        ("RoleCursed", "power @cat 1\ntoughness @cat 1\n"),
    ];
    for (kind, expect_stats) in cases {
        let text = format!(
            "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
             def \"Bestow\" sorcery cost {{0}} token 1 \"Mantle\" attached\n\
             def \"Mantle\" token-kind {kind}\n\
             def \"Cat\" creature 2/2\n\
             [setup]\n\
             card p1 hand \"Bestow\" as @b\n\
             card p1 battlefield \"Cat\" as @cat\n\
             await @role \"Mantle\"\n\
             card p1 library \"Filler\" x 3\n\
             card p2 library \"Filler\" x 3\n\
             turn p1 main1\n\
             priority p1\n\
             [actions]\n\
             p1 cast @b target @cat\n\
             p1 pass\n\
             p2 pass\n\
             [expect]\n\
             tokens p1 1 enchantment\n\
             attached @role @cat\n\
             subtype @role Aura\n\
             subtype @role Role\n\
             colourless @role\n\
             {expect_stats}"
        );
        let sc = dsl::parse(&text).expect("parses");
        assert_eq!(
            run::run(&sc, &pin(), &mut CoreEngine::new()),
            Outcome::Pass,
            "{kind} clean"
        );
        for name in [
            "RoleStaticDropped",
            "RoleNotAttached",
            "KindEffectsLost",
            "KindTypesLost",
        ] {
            let m = Mutation::by_name(name).unwrap_or_else(|| panic!("missing {name}"));
            let (out, cause) = run::run_traced(&sc, &pin(), &mut CoreEngine::mutant(m));
            assert_eq!(
                cause,
                Some(Failure::Expectation),
                "{kind} under {name}: {out:?}"
            );
        }
    }
    // `token ... attached` refuses an extra target on the same spell.
    let dup = "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
               def \"Bad\" sorcery cost {0} target creature token 1 \"M\" attached\n\
               def \"M\" token-kind RoleMonster\n[setup]\nturn p1 main1\n";
    assert!(dsl::parse(dup).is_err(), "duplicate target refused");
}

/// CR 111.10m, n, p, q, r: the five part-two Role faces (Royal, Sorcerer,
/// Virtuous, Wicked, Young Hero) pass on the real engine and fail under every
/// mutant targeting them.
#[test]
fn role_part_two_faces_and_mutants() {
    use gx_scenario::ledger::root;
    use gx_scenario::run::engine::Mutation;
    let base = root().expect("repo root");
    let pin = Pin::parse("111.10\n111.10m\n111.10n\n111.10p\n111.10q\n111.10r\n");
    let cases: [(&str, &[&str]); 5] = [
        (
            "scenarios/111/a-wicked-role-pumps-and-drains-when-it-dies.scn",
            &[
                "RoleBonusLost",
                "WickedNoDrain",
                "KindEffectsLost",
                "KindTypesLost",
            ],
        ),
        (
            "scenarios/111/a-virtuous-role-counts-your-enchantments.scn",
            &[
                "RoleBonusLost",
                "VirtuousCountsNone",
                "KindEffectsLost",
                "KindTypesLost",
            ],
        ),
        (
            "scenarios/111/a-royal-role-pumps-and-gives-ward.scn",
            &[
                "RoleBonusLost",
                "RoyalNoWard",
                "KindEffectsLost",
                "KindTypesLost",
            ],
        ),
        (
            "scenarios/111/a-sorcerer-role-scries-when-attacking.scn",
            &[
                "RoleBonusLost",
                "SorcererNoScry",
                "KindEffectsLost",
                "KindTypesLost",
            ],
        ),
        (
            "scenarios/111/a-young-hero-role-adds-counter-when-small.scn",
            &["YoungHeroNoCounter", "KindEffectsLost", "KindTypesLost"],
        ),
    ];
    for (rel, mutants) in cases {
        let text = std::fs::read_to_string(base.join(rel)).expect(rel);
        let sc = dsl::parse(&text).unwrap_or_else(|e| panic!("{rel}: {e:?}"));
        assert_eq!(
            run::run(&sc, &pin, &mut CoreEngine::new()),
            Outcome::Pass,
            "{rel} clean"
        );
        for name in mutants {
            let m = Mutation::by_name(name).unwrap_or_else(|| panic!("missing {name}"));
            let out = run::run(&sc, &pin, &mut CoreEngine::mutant(m));
            assert!(is_fail(&out), "{rel} under {name}: {out:?}");
            if rel.ends_with("a-sorcerer-role-scries-when-attacking.scn") {
                match *name {
                    "RoleBonusLost" => assert!(
                        matches!(&out, Outcome::Fail(ps) if ps.iter().any(|p| p.to_string().contains("Power(\"cat\", 3)"))),
                        "RoleBonusLost must fail at power @cat 3: {out:?}"
                    ),
                    "SorcererNoScry" => assert!(
                        matches!(&out, Outcome::Fail(ps) if ps.iter().any(|p| p.to_string().contains("Decision"))),
                        "SorcererNoScry must fail at scry decision: {out:?}"
                    ),
                    _ => {}
                }
            }
        }
    }
}

/// #1268 (findings 8 & 9): `SearchFilterIgnored` kills
/// `search-offers-only-matching-library-cards` on `not-offered choose @idol`
/// (line 32), while `SearchIgnored` still fails it at the missing choice.
#[test]
fn search_filter_ignored_fails_at_not_offered_expectation() {
    let root = gx_scenario::ledger::root().expect("repo root");
    let pin = gx_scenario::ledger::inputs(&root)
        .expect("ledger inputs")
        .pin;
    let path = root.join("scenarios/701/search-offers-only-matching-library-cards.scn");

    let good = run::run_file(&root, &path, &pin, &mut CoreEngine::new());
    assert_eq!(good.outcome, Outcome::Pass);

    let (bad, why) = run::run_file_traced(
        &root,
        &path,
        &pin,
        &mut CoreEngine::mutant(run::engine::Mutation::SearchFilterIgnored),
    );
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let Outcome::Fail(fails) = &bad.outcome else {
        panic!("expected Fail, got {:?}", bad.outcome);
    };
    assert_eq!(fails.len(), 1, "{fails:?}");
    assert_eq!(fails[0].line, 32, "{fails:?}");
    assert_eq!(
        fails[0].msg,
        "expected Offered(false, Choose, [Word(\"choose\"), Handle(\"idol\")]), engine has offered true"
    );

    let (ignored, why_ignored) = run::run_file_traced(
        &root,
        &path,
        &pin,
        &mut CoreEngine::mutant(run::engine::Mutation::SearchIgnored),
    );
    assert_eq!(why_ignored, Some(run::Failure::Expectation), "{ignored:?}");
}

/// #1268 (finding 6): `AskedFromWrongSeat` must reach `p2 cast @spell` and fail
/// `apnap-each-player-sacrifices.scn` on the APNAP choice order (`decision p2 choose`,
/// line 58), not earlier on `castable @spell` (line 48).
#[test]
fn asked_from_wrong_seat_fails_apnap_at_choose_decision() {
    use gx_scenario::ledger;
    use gx_scenario::run::{Failure, engine::Mutation as M};

    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let path = root.join("scenarios/101/apnap-each-player-sacrifices.scn");

    let clean = run::run_file(&root, &path, &pin, &mut CoreEngine::new());
    assert_eq!(clean.outcome, Outcome::Pass);

    let (bad, why) = run::run_file_traced(
        &root,
        &path,
        &pin,
        &mut CoreEngine::mutant(M::AskedFromWrongSeat),
    );
    assert_eq!(why, Some(Failure::Expectation), "{bad:?}");
    let Outcome::Fail(ps) = &bad.outcome else {
        panic!("expected Fail, got {:?}", bad.outcome);
    };
    assert_eq!(ps[0].line, 58, "must fail at decision p2 choose: {ps:?}");
    assert_eq!(
        ps[0].msg,
        "expected Decision(Seat(1), \"choose\", None), engine has p3 choose in main1"
    );
}

/// #1268 (finding 7): `ProtectorIsController` proves only CR 310.12a (not 310.9d)
/// and still fails `siege-enters-with-chosen-opponent-protector.scn` at its
/// protector `[expect]` fact (line 42).
#[test]
fn protector_is_controller_proves_only_310_12a() {
    use gx_scenario::ledger;
    use gx_scenario::run::{Failure, engine::Mutation as M};

    let row = M::all()
        .find(|(m, _)| *m == M::ProtectorIsController)
        .expect("ProtectorIsController row");
    assert_eq!(row.1, &["310.12a"]);

    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let enters = root.join("scenarios/310/siege-enters-with-chosen-opponent-protector.scn");

    let clean = run::run_file(&root, &enters, &pin, &mut CoreEngine::new());
    assert_eq!(clean.outcome, Outcome::Pass);

    let (bad, why) = run::run_file_traced(
        &root,
        &enters,
        &pin,
        &mut CoreEngine::mutant(M::ProtectorIsController),
    );
    assert_eq!(why, Some(Failure::Expectation), "{bad:?}");
    let Outcome::Fail(ps) = &bad.outcome else {
        panic!("expected Fail, got {:?}", bad.outcome);
    };
    assert_eq!(ps[0].line, 42, "must fail at protector @hold p3: {ps:?}");
    assert!(
        ps[0].msg.contains("protector") && ps[0].msg.contains("Some(0)"),
        "unexpected failure: {ps:?}"
    );
}

/// #1086, #1374: CR 701.19a/701.26a regeneration scenarios pass clean and fail
/// at their `[expect]` facts under `RegenIgnored`, `RegenNeverOnce`,
/// `RegenStaysUntapped`, `RegenKeepsDamage`, `RegenStaysInCombat` and
/// `RegenTapsTapped`.
#[test]
fn regeneration_scenarios_and_mutants_fail_at_expect() {
    use gx_scenario::ledger;
    use gx_scenario::run::{Failure, engine::Mutation as M};

    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let tap = "scenarios/701/regeneration-replaces-destruction-with-tap.scn";
    let dmg = "scenarios/701/regeneration-removes-all-damage.scn";
    let atk = "scenarios/701/regeneration-removes-an-attacker-from-combat.scn";
    let once = "scenarios/701/regeneration-shield-is-used-up-by-the-first-destruction.scn";
    let tapped = "scenarios/701/regenerating-a-tapped-creature-does-not-tap-it-again.scn";
    for rel in [tap, dmg, atk, once, tapped] {
        let clean = run::run_file(&root, &root.join(rel), &pin, &mut CoreEngine::new());
        assert_eq!(clean.outcome, Outcome::Pass, "{rel} clean");
    }
    let cases: [(&str, M, &str); 11] = [
        (tap, M::RegenIgnored, "Zone(\"bear\", Battlefield)"),
        (dmg, M::RegenIgnored, "Zone(\"bear\", Battlefield)"),
        (atk, M::RegenIgnored, "Zone(\"bear\", Battlefield)"),
        (once, M::RegenIgnored, "Zone(\"bear\", Battlefield)"),
        (tap, M::RegenStaysUntapped, "Tapped(\"bear\")"),
        (dmg, M::RegenStaysUntapped, "Tapped(\"bear\")"),
        (dmg, M::RegenKeepsDamage, "Damage(\"bear\", 0)"),
        (atk, M::RegenStaysInCombat, "Combat(\"bear\", OutOfCombat)"),
        (once, M::RegenNeverOnce, "Zone(\"bear\", Graveyard)"),
        (tapped, M::RegenIgnored, "Zone(\"bear\", Battlefield)"),
        (tapped, M::RegenTapsTapped, "Life(Seat(0), 20)"),
    ];
    for (rel, m, needle) in cases {
        let (bad, why) =
            run::run_file_traced(&root, &root.join(rel), &pin, &mut CoreEngine::mutant(m));
        assert_eq!(why, Some(Failure::Expectation), "{rel} on {m}: {bad:?}");
        let Outcome::Fail(ps) = &bad.outcome else {
            panic!("{rel} on {m}: expected Fail, got {:?}", bad.outcome);
        };
        assert!(
            ps.iter().any(|p| p.msg.contains(needle)),
            "{rel} on {m}: expected {needle:?} in {ps:?}"
        );
    }
}

/// `token @h "NAME"` names one unnamed token that `NAME` describes, so each token is named once
/// and a line past the last one differs (CR 111.1).
#[test]
fn each_token_is_named_once_by_what_it_is() {
    let text = |lines: &str| {
        format!(
            "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
             def \"B\" creature 1/1 subtype Bird\n[setup]\n\
             card p1 battlefield \"B\" token\ncard p1 battlefield \"B\" token\n\
             turn p1 main1\npriority p1\n[expect]\n{lines}"
        )
    };
    let run = |lines: &str| {
        let sc = dsl::parse(&text(lines)).unwrap_or_else(|p| panic!("parse: {p:?}"));
        run::run(&sc, &pin(), &mut CoreEngine::new())
    };
    let both = "token @t \"1/1 Bird\"\ntoken @u \"Bird\"\nzone @u battlefield\n";
    assert_eq!(run(both), Outcome::Pass);
    let third = run(&format!("{both}token @v \"Bird\"\n"));
    assert!(matches!(third, Outcome::Fail(_)), "{third:?}");
    let size = run("token @t \"2/2\"\n");
    assert!(matches!(size, Outcome::Fail(_)), "{size:?}");
}
