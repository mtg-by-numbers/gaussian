// card-data: none (hand-built cards)
//! Clean-room `gx-server::shadow` anti-clairvoyance (`TestNoLeak`), staging,
//! stubbed-card resilience and candidate-mapping integration tests.

gx_alloc::install!();

use std::sync::Arc;

use gx_bench::real::RealBook;
use gx_core::control::{self, Decision as CoreDec, Env, Outcome, StoreRng, game};
use gx_core::legal::{
    self,
    operand::{Action, Ref, decode},
};
use gx_front::ir::{
    ability::{Ability, Limits},
    card::Card,
    cost::{Cost, CostPart, ManaCost},
    effect::{Body, Effect, Mana},
    filter::CardType,
};
use gx_front::json::parse;
use gx_front::lower::Lowered;
use gx_prog::subtype_kinds::ty;
use gx_server::json::Out;
use gx_server::sbagent::msg::*;
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{ShadowCatalog, ShadowConfig, ShadowPolicy, stage};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;

const NAMES: [&str; 6] = ["Grove", "Meadow", "Bear", "Knight", "Spark", "Giant"];
const STEPS: [&str; 12] = [
    "untap",
    "upkeep",
    "draw",
    "precombat_main",
    "begin_combat",
    "declare_attackers",
    "declare_blockers",
    "combat_damage",
    "end_combat",
    "postcombat_main",
    "end_step",
    "cleanup",
];

fn test_book() -> RealBook {
    let mk = |id: &str, card| Lowered {
        oracle_id: id.into(),
        name: id.into(),
        card,
        ..Default::default()
    };
    let land = |id: &str, m| {
        let body = Body {
            effects: vec![Effect::AddMana(vec![(m, 1)])],
            ..Default::default()
        };
        let ab = Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body,
        };
        mk(
            id,
            Card {
                types: vec![CardType::Land],
                abilities: vec![ab],
                ..Card::default()
            },
        )
    };
    let cr = |id: &str, generic, pt| {
        mk(
            id,
            Card {
                types: vec![CardType::Creature],
                cost: Some(ManaCost {
                    generic,
                    ..ManaCost::default()
                }),
                pt: Some(pt),
                ..Card::default()
            },
        )
    };
    let cards = [
        land("Grove", Mana::G),
        land("Meadow", Mana::W),
        cr("Bear", 2, (2, 2)),
        cr("Knight", 2, (2, 2)),
        cr("Spark", 1, (1, 1)),
        cr("Giant", 4, (4, 4)),
    ];
    RealBook::of(&cards.iter().collect::<Vec<_>>()).unwrap()
}

fn sstr(s: u8) -> &'static str {
    if s == 1 { "p1" } else { "p0" }
}
fn cname(id: u16) -> &'static str {
    NAMES
        .get(usize::from(id).wrapping_sub(1))
        .copied()
        .unwrap_or("Unknown")
}

fn write_obj(o: &mut Out, g: &mut Store, prog: &RealBook, si: u16, zn: &str, bf: bool) {
    let sl = g.regions().slots[usize::from(si)];
    let f = prog.face(sl.card, 0);
    o.obj()
        .str("object_id", &format!("o-{si}"))
        .str("card_name", cname(sl.card));
    o.str("owner_seat", sstr(sl.owner()))
        .str("controller_seat", sstr(sl.controller()))
        .str("zone", zn);
    o.obj_at("characteristics").arr_at("types");
    if f.types & ty::LAND != 0 {
        o.item_str("land");
    }
    if f.types & ty::CREATURE != 0 {
        o.item_str("creature");
    }
    o.end_arr().uint("mana_value", u64::from(f.mana_value));
    if f.types & ty::CREATURE != 0 {
        o.int("power", i64::from(f.power))
            .int("toughness", i64::from(f.toughness));
    }
    o.end_obj();
    if bf {
        o.obj_at("permanent")
            .bool("tapped", sl.status & status::TAPPED != 0);
        o.bool("summoning_sick", sl.status & status::SICK != 0)
            .uint("damage", u64::from(sl.damage));
        o.bool("attacking", sl.status & status::ATTACKING != 0)
            .bool("blocking", sl.status & status::BLOCKING != 0)
            .end_obj();
    }
    o.end_obj();
}

fn project(g: &mut Store, prog: &RealBook, dec: CoreDec, codes: &[u32], st: u64) -> Choose {
    let (vw, tp) = (dec.answerer, g.regions().turn_plan);
    let mut o = Out::new();
    o.obj()
        .str("game_id", "nl")
        .obj_at("decision")
        .str("acting_seat", sstr(vw))
        .uint("seat_step", st);
    o.obj_at("group")
        .uint("group_id", st)
        .uint("substep_index", 0)
        .uint("substep_count", 1)
        .end_obj();
    o.obj_at("context")
        .str("kind", "priority")
        .end_obj()
        .obj_at("observation");
    o.str("viewer", sstr(vw))
        .uint("turn", u64::from(tp.turn_no.max(1)));
    o.str(
        "phase_step",
        STEPS
            .get(usize::from(tp.cursor))
            .copied()
            .unwrap_or("end_step"),
    );
    o.str("active_seat", sstr(tp.active))
        .str("priority_seat", sstr(vw))
        .arr_at("players");
    for s in 0..2usize {
        let (hs, ls, gs, bf, life, lp) = {
            let r = g.regions();
            let seg = |z| zone::segment(r.order, r.zones, r.index, z).to_vec();
            let bf = seg(zone::battlefield(r.n))
                .into_iter()
                .filter(|&i| usize::from(r.slots[usize::from(i)].controller()) == s)
                .collect::<Vec<_>>();
            (
                seg(zone::hand(s)),
                seg(zone::library(s)),
                seg(zone::graveyard(s)),
                bf,
                r.seats[s].life,
                u64::from(r.seats[s].lands_played),
            )
        };
        o.obj()
            .str("seat", sstr(s as u8))
            .int("life", i64::from(life))
            .uint("lands_played", lp);
        o.uint("hand_count", hs.len() as u64)
            .uint("library_count", ls.len() as u64)
            .arr_at("hand");
        if s == usize::from(vw) {
            for i in hs {
                write_obj(&mut o, g, prog, i, "hand", false);
            }
        }
        o.end_arr().arr_at("battlefield");
        for i in bf {
            write_obj(&mut o, g, prog, i, "battlefield", true);
        }
        o.end_arr().arr_at("graveyard");
        for i in gs {
            write_obj(&mut o, g, prog, i, "graveyard", false);
        }
        o.end_arr().end_obj();
    }
    o.end_arr().end_obj().arr_at("candidates");
    for (i, &c) in codes.iter().enumerate() {
        let act = decode(c);
        let ok = matches!(
            act,
            Action::Pass | Action::PlayLand { .. } | Action::Cast { .. } | Action::Attack { .. }
        ) || (matches!(act, Action::Done)
            && dec.kind == control::DecisionKind::DeclareAttackers);
        if !ok {
            continue;
        }
        o.obj().uint("candidate_id", i as u64).obj_at("semantic");
        match act {
            Action::Pass => {
                o.str("kind", "pass");
            }
            Action::PlayLand { slot, .. } => {
                o.str("kind", "play_land")
                    .str("source", &format!("o-{slot}"));
            }
            Action::Cast { slot, .. } => {
                o.str("kind", "cast_spell")
                    .str("source", &format!("o-{slot}"));
            }
            Action::Attack { slot, target } => {
                o.str("kind", "declare_attack")
                    .str("attacker", &format!("o-{slot}"));
                if let Ref::Seat(t) = target {
                    o.obj_at("defender").str("player", sstr(t)).end_obj();
                }
            }
            Action::Done => {
                o.str("kind", "declare_attack");
                if let Some(s) = codes.iter().find_map(|&x| match decode(x) {
                    Action::Attack { slot, .. } => Some(slot),
                    _ => None,
                }) {
                    o.str("attacker", &format!("o-{s}"));
                }
            }
            _ => {}
        }
        o.end_obj().end_obj();
    }
    parse_choose(&parse(o.end_arr().end_obj().end_obj().as_str().as_bytes()).unwrap())
}

fn canary(g: &mut Store, vw: u8) -> u64 {
    let (r, opp, mut h) = (g.regions(), usize::from(1 - vw), 0xcbf2_9ce4_8422_2325u64);
    for z in [
        zone::hand(opp),
        zone::library(opp),
        zone::library(usize::from(vw)),
    ] {
        for &si in zone::segment(r.order, r.zones, r.index, z) {
            h = (h ^ (u64::from(r.slots[usize::from(si)].card) << 16 | u64::from(si)))
                .wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

fn mutate_hidden(g: &mut Store, vw: u8) {
    let (r, opp) = (g.regions(), usize::from(1 - vw));
    for z in [zone::library(0), zone::library(1)] {
        let hd = r.zones[usize::from(r.index[usize::from(z)])];
        r.order[usize::from(hd.start)..usize::from(hd.start) + usize::from(hd.len)].reverse();
    }
    let (hh, lh) = (
        r.zones[usize::from(r.index[usize::from(zone::hand(opp))])],
        r.zones[usize::from(r.index[usize::from(zone::library(opp))])],
    );
    if hh.len > 0 && lh.len > 0 {
        let (hs, ls) = (
            usize::from(r.order[usize::from(hh.start)]),
            usize::from(r.order[usize::from(lh.start)]),
        );
        let tmp = r.slots[hs].card;
        (r.slots[hs].card, r.slots[ls].card) = (r.slots[ls].card, if tmp == 1 { 6 } else { 1 });
    }
}

#[test]
fn test_no_leak_anti_clairvoyance() {
    let prog = Arc::new(test_book());
    let (d0, d1): (Vec<u16>, Vec<u16>) = (
        (0..60).map(|i| [1, 3, 5, 6][i % 4]).collect(),
        (0..60).map(|i| [2, 4, 3, 6][i % 4]).collect(),
    );
    let (mut store, mut derived, mut scratch) = (Store::EMPTY, Derived::ZERO, Scratch::ZERO);
    store.set_rng(&Xoshiro256::from_seed(42));
    {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &*prog, &mut scratch);
        let mut cx =
            control::Ctx::<NoJournal, (), _, _>::new(&mut store, &mut derived, &mut log, &mut env);
        let setup = game::Setup {
            decks: &[&d0, &d1],
            life: 20,
            format: gx_prog::format::FormatId::Pauper as u8,
        };
        game::start_with(&mut cx, &setup, game::Options { autopay: true }).unwrap();
    }
    let cat = ShadowCatalog::custom(
        prog.clone(),
        NAMES.iter().map(|s| (*s).to_owned()).collect(),
    );
    let dl = |ds: &[u16]| Deck {
        deck_id: "d".into(),
        name: "T".into(),
        decklist: (1u16..=6)
            .map(|c| DeckEntry {
                name: cname(c).into(),
                count: ds.iter().filter(|&&x| x == c).count() as u32,
            })
            .collect(),
    };
    let mut checked = [0usize; 2];
    for step_no in 0..400u64 {
        let dec = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &*prog, &mut scratch);
            let Outcome::Decision(d) =
                control::step::<NoJournal, (), _, _>(&mut store, &mut derived, &mut (), &mut env)
                    .unwrap()
            else {
                break;
            };
            d
        };
        let codes = legal::posed(&scratch, &store, &dec).unwrap().to_vec();
        if matches!(
            dec.kind,
            control::DecisionKind::Priority | control::DecisionKind::DeclareAttackers
        ) {
            let (opp, r) = (usize::from(1 - dec.answerer), store.regions());
            if [zone::hand(opp), zone::library(0), zone::library(1)]
                .into_iter()
                .all(|z| !zone::segment(r.order, r.zones, r.index, z).is_empty())
            {
                let req_a = project(&mut store, &prog, dec, &codes, step_no);
                let mut fork = store;
                mutate_hidden(&mut fork, dec.answerer);
                let req_b = project(&mut fork, &prog, dec, &codes, step_no);
                assert_eq!(req_a, req_b);
                assert_ne!(
                    canary(&mut store, dec.answerer),
                    canary(&mut fork, dec.answerer)
                );
                let (own, other) = if dec.answerer == 0 {
                    (&d0, &d1)
                } else {
                    (&d1, &d0)
                };
                let gs = GameStart {
                    game_id: "nl".into(),
                    seat: sstr(dec.answerer).into(),
                    agent_seed: 99,
                    own_deck: dl(own),
                    opponent_deck: Some(dl(other)),
                    ..Default::default()
                };
                let cfg = ShadowConfig {
                    seed: 777,
                    verbose_stats: false,
                    ..ShadowConfig::default()
                };
                let (mut pa, mut pb) = (
                    ShadowPolicy::new_hbot(cfg.clone(), cat.clone()),
                    ShadowPolicy::new_hbot(cfg, cat.clone()),
                );
                pa.game_start(&gs);
                pb.game_start(&gs);
                assert_eq!(pa.choose(&req_a), pb.choose(&req_b));
                checked[usize::from(dec.answerer)] += 1;
            }
        }
        let ans = codes
            .iter()
            .position(|&c| {
                matches!(
                    decode(c),
                    Action::Keep | Action::PlayLand { .. } | Action::Cast { .. }
                )
            })
            .unwrap_or(0) as u16;
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &*prog, &mut scratch);
        let _ = control::apply::<NoJournal, (), _, _>(
            &mut store,
            &mut derived,
            &mut log,
            &mut env,
            dec.tag,
            ans,
        );
        if checked[0] >= 25 && checked[1] >= 25 {
            break;
        }
    }
    assert!(
        checked[0] + checked[1] >= 40 && checked[0] > 0 && checked[1] > 0,
        "got {checked:?}"
    );
}

#[test]
fn test_stubbed_cards_and_mapping() {
    let cat = ShadowCatalog::custom(
        Arc::new(test_book()),
        NAMES.iter().map(|s| (*s).to_owned()).collect(),
    );
    let gs = parse_game_start(&parse(br#"{"game_id":"s1","seat":"p0","agent_seed":123,"own_deck":{"deck_id":"d0","name":"S","decklist":[{"name":"Grove","count":20},{"name":"Bear","count":20},{"name":"UncompiledSprite","count":20}]},"opponent_deck":{"deck_id":"d1","name":"O","decklist":[{"name":"Meadow","count":30},{"name":"MysteryGolem","count":30}]}}"#).unwrap());
    let mut pol = ShadowPolicy::new_hbot(
        ShadowConfig {
            seed: 5,
            verbose_stats: true,
            ..ShadowConfig::default()
        },
        cat.clone(),
    );
    pol.game_start(&gs);
    assert_eq!(pol.stats().stubbed_cards, 2);
    let req = |st: u64, ps: &str, h: &str, bf: &str, cs: &str| {
        parse_choose(&parse(format!(
        r#"{{"game_id":"s1","decision":{{"acting_seat":"p0","seat_step":{st},"group":{{"group_id":{st},"substep_index":0,"substep_count":1}},"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":2,"phase_step":"{ps}","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"hand_count":7,"library_count":50,"hand":[{h}],"battlefield":[{bf}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"hand_count":7,"library_count":53,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{cs}]}}}}"#
    ).as_bytes()).unwrap())
    };
    let grove = r#"{"object_id":"h1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}"#;
    let sprite = r#"{"object_id":"b1","card_name":"UncompiledSprite","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["creature"],"keywords":["flying"],"mana_value":2,"power":3,"toughness":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    assert_eq!(pol.choose(&req(0, "precombat_main", &format!("{grove},{grove},{grove}"), "", r#"{"candidate_id":10,"semantic":{"kind":"mulligan","keep":false}},{"candidate_id":11,"semantic":{"kind":"mulligan","keep":true}}"#)), 11);
    let play = req(
        1,
        "precombat_main",
        grove,
        sprite,
        r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":7,"semantic":{"kind":"play_land","source":{"object_id":"h1"}}}"#,
    );
    assert_eq!(pol.choose(&play), 7);
    let mut staged = stage::stage_observation(&cat.build_session(&gs, 5), &play, 5).unwrap();
    let face = staged.prog.face(
        staged.buf.0.regions().slots[usize::from(staged.v2_to_obj["b1"].slot)].card,
        0,
    );
    assert_eq!((face.power, face.toughness), (3, 2));
    assert_ne!(face.keywords, 0);
    assert_eq!(pol.choose(&req(2, "declare_attackers", "", sprite, r#"{"candidate_id":20,"semantic":{"kind":"declare_attack","attacker":{"object_id":"b1"},"defender":null}},{"candidate_id":21,"semantic":{"kind":"declare_attack","attacker":{"object_id":"b1"},"defender":{"player":"p1"}}}"#)), 21);
    assert!(parse(pol.stats_json().unwrap().as_bytes()).is_ok() && pol.stats().mapped_ok >= 3);
}
