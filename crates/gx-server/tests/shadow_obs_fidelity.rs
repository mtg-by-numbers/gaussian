//! Observation fidelity (R-OBS-1) over the shadow stager: staged state read back through the
//! seat view equals the observation, field by field (`gx_server::shadow::fidelity`).
//! `replay_wire_captures` (ignored) replays SpellBench v2 captures named in `SHADOW_CAPTURES`
//! (colon-separated files) and prints every mismatch, then the counts by field.

gx_alloc::install!();

use std::sync::Arc;

use gx_core::legal::operand::{Action, decode};
use gx_front::json::parse;
use gx_prog::subtype_kinds::ty;
use gx_server::sbagent::msg::{Choose, StackRec, parse_choose, parse_game_start};
use gx_server::shadow::fidelity::{Tally, check, replay};
use gx_server::shadow::{ShadowCatalog, ShadowSession, StagedState, stage};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::chars;
use gx_view::derive::Buffer;

#[test]
#[ignore = "reads wire captures named in SHADOW_CAPTURES"]
fn replay_wire_captures() {
    let Some(paths) = std::env::var_os("SHADOW_CAPTURES") else {
        println!("replay_wire_captures: SKIP: SHADOW_CAPTURES unset");
        return;
    };
    let cat = ShadowCatalog::load_real().expect("card release");
    let mut t = Tally::default();
    for p in std::env::split_paths(&paths) {
        let text = std::fs::read_to_string(&p).expect("capture");
        // Each mismatch on one line, `M`-prefixed, to grep by turn or field.
        replay(&cat, text.lines(), &mut t, &mut |req, ms| {
            let obs = &req.decision.observation;
            for m in ms {
                let name = obs
                    .players
                    .iter()
                    .flat_map(|p| &p.battlefield)
                    .find(|b| b.obj.object_id == m.object)
                    .and_then(|b| b.obj.card_name.as_deref())
                    .unwrap_or("");
                let at = (obs.turn, &obs.phase_step, &obs.viewer);
                println!("M {at:?} {} {name:?} {} want {} got {}", m.object, m.field, m.want, m.got);
            }
        });
    }
    println!(
        "decisions {} permanents {} stage_errors {}",
        t.decisions, t.permanents, t.stage_errors
    );
    for (f, n) in &t.by_field {
        println!("{f:<20} {n}");
        for e in &t.examples[f] {
            println!("    {e}");
        }
    }
    for (k, n) in &t.keywords {
        println!("{k:<40} {n}");
    }
    println!("observed_unstaged {}", t.unstaged);
    for (r, n) in &t.lossy {
        println!("lossy {r:<36} {n}");
    }
}

/// Stand-in cards (the names echo no card): a 1/1 and a 1/3 creature, a 1/1 creature token
/// by definition, an artifact, an Equipment that gives what it equips +2/+2, a 1/1 flyer, and
/// an Equipment that gives what it equips -5/-5.
struct Cards;
const BANNER: [Static; 1] = [Static { routine: 10, parts: 1, zones: 0 }];
const SHROUD: [Static; 1] = [Static { routine: 11, parts: 1, zones: 0 }];
impl Program for Cards {
    fn face(&self, c: u16, _: u8) -> Face {
        let (types, power, toughness) = match c {
            1 | 3 | 6 => (ty::CREATURE, 1, 1),
            2 => (ty::CREATURE, 1, 3),
            4 | 5 | 7 => (ty::ARTIFACT, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            mana_value: 1,
            attach: if c == 5 || c == 7 { attach::EQUIPMENT } else { 0 },
            keywords: if c == 6 { chars::kw::FLYING } else { 0 },
            ..Face::default()
        }
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] {
        match c {
            5 => &BANNER,
            7 => &SHROUD,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let n = match (routine, i) {
            (10, 0) => 2,
            (11, 0) => -5,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: n,
            t: n,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
    }
}

fn session() -> ShadowSession {
    let names = ["Hound", "Warden", "Wisp Token", "Charm", "Banner", "Sentry", "Shroud"];
    let cat = ShadowCatalog::custom(Arc::new(Cards), names.map(str::to_owned).to_vec());
    let gs = parse_game_start(
        &parse(br#"{"game_id":"of","seat":"p0","agent_seed":3,"own_deck":{"deck_id":"d0","name":"A","decklist":[{"name":"Hound","count":20},{"name":"Warden","count":16},{"name":"Charm","count":4}]},"opponent_deck":{"deck_id":"d1","name":"B","decklist":[{"name":"Hound","count":40}]}}"#).unwrap(),
    );
    cat.build_session(&gs, 5)
}

/// One battlefield permanent of a synthetic observation.
#[derive(Clone, Copy)]
struct P<'a> {
    id: &'a str,
    name: &'a str,
    owner: &'a str,
    ctl: &'a str,
    token: bool,
    pt: Option<(i32, i32)>,
    counters: &'a str,
    keywords: &'a str,
    tapped: bool,
    damage: u32,
    attached: Option<&'a str>,
}

const BASE: P<'static> = P {
    id: "",
    name: "Hound",
    owner: "p0",
    ctl: "p0",
    token: false,
    pt: Some((1, 1)),
    counters: "",
    keywords: "",
    tapped: false,
    damage: 0,
    attached: None,
};

impl P<'_> {
    fn json(&self) -> String {
        let (types, pt) = match self.pt {
            Some((p, t)) => (r#""creature""#, format!(r#","power":{p},"toughness":{t}"#)),
            None => (r#""artifact""#, String::new()),
        };
        let att = self
            .attached
            .map_or(String::new(), |h| format!(r#","attached_to":{{"object_id":"{h}"}}"#));
        format!(
            r#"{{"object_id":"{}","card_name":"{}","owner_seat":"{}","controller_seat":"{}","zone":"battlefield","token":{},"characteristics":{{"types":[{types}],"keywords":[{}],"mana_value":1{pt}}},"permanent":{{"tapped":{},"summoning_sick":false,"damage":{},"counters":{{{}}}{att}}}}}"#,
            self.id, self.name, self.owner, self.ctl, self.token, self.keywords, self.tapped, self.damage, self.counters
        )
    }
}

/// A turn-8 priority observation for p0 in `phase`: each seat's permanents, then p0's
/// `(life, mana pool json, graveyard json)` and p1's hidden hand count.
fn choose(phase: &str, p0: &[P<'_>], p1: &[P<'_>], (life, hand, pool, gy): (i32, u32, &str, &str)) -> Choose {
    let bf = |ps: &[P<'_>]| ps.iter().map(P::json).collect::<Vec<_>>().join(",");
    let raw = format!(
        r#"{{"game_id":"of","decision":{{"acting_seat":"p0","seat_step":4,"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":8,"phase_step":"{phase}","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":{life},"hand_count":0,"library_count":20,"mana_pool":{{{pool}}},"hand":[],"battlefield":[{}],"graveyard":[{gy}],"exile":[]}},{{"seat":"p1","life":20,"hand_count":{hand},"library_count":20,"mana_pool":{{}},"hand":[],"battlefield":[{}],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{{"candidate_id":0,"semantic":{{"kind":"pass"}}}}]}}}}"#,
        bf(p0),
        bf(p1)
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

const QUIET: (i32, u32, &str, &str) = (20, 0, "", "");

fn size(st: &StagedState, id: &str) -> (i16, i16) {
    let ch = chars::get(&st.buf.1.view(), usize::from(st.v2_to_obj[id].slot)).unwrap();
    (ch.power, ch.toughness)
}

/// Passes priority until the next turn begins (through this turn's cleanup, CR 514.2).
fn to_next_turn(st: &mut StagedState) {
    let turn = st.buf.0.turn_plan.turn_no;
    for _ in 0..64 {
        if st.buf.0.turn_plan.turn_no != turn {
            break;
        }
        let pass = st.codes.iter().position(|&c| decode(c) == Action::Pass).unwrap_or(0);
        assert!(st.apply(pass).is_some(), "the game reached no next decision");
    }
    assert_ne!(st.buf.0.turn_plan.turn_no, turn);
    let (g, d, x) = &mut *st.buf;
    chars::pull(&*g, d, &st.prog, x).unwrap();
}

/// The keywords `chars` gives `id`.
fn kws(st: &StagedState, id: &str) -> u64 {
    let ch = chars::get(&st.buf.1.view(), usize::from(st.v2_to_obj[id].slot)).unwrap();
    chars::keywords(&ch)
}

/// The live records scoped to `id`, as their registers.
fn records_on(st: &StagedState, id: &str) -> Vec<[i16; 3]> {
    let (g, obj) = (&st.buf.0, st.v2_to_obj[id].to_u32());
    (0..g.ce.len())
        .filter(|&k| g.ce_free[k / 32] >> (k % 32) & 1 == 0 && g.ce[k].scope == obj)
        .map(|k| g.ce[k].regs)
        .collect()
}

/// A 1/1 and a 1/3 observed at 5/5 and 13/15 read 5/5 and 13/15; a 1/1 with two +1/+1
/// counters observed at 7/7 gets +4/+4 (its counters are not counted twice); cleanup ends
/// each change (1/1, 1/3, and 3/3 with its counters); a fork keeps them.
#[test]
fn observed_sizes_last_until_end_of_turn() {
    let sess = session();
    let p0 = [
        P { id: "a", pt: Some((5, 5)), ..BASE },
        P { id: "b", name: "Warden", pt: Some((13, 15)), ..BASE },
        P { id: "c", pt: Some((7, 7)), counters: r#""+1/+1":2"#, ..BASE },
    ];
    let req = choose("end", &p0, &[P { id: "d", owner: "p1", ctl: "p1", ..BASE }], QUIET);
    let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
    let want = [("a", (5, 5)), ("b", (13, 15)), ("c", (7, 7)), ("d", (1, 1))];
    for (id, pt) in want {
        assert_eq!(size(&st, id), pt, "{id}");
    }
    assert_eq!(records_on(&st, "c"), [[4, 4, 0]]);
    assert_eq!(records_on(&st, "d"), Vec::<[i16; 3]>::new());
    assert_eq!(check(&st, &req.decision.observation), []);

    let mut fork = Box::new((
        gx_state::store::n4::Store::EMPTY,
        gx_state::store::n4::Derived::ZERO,
        gx_state::scratch::n4::Scratch::ZERO,
    ));
    fork.0.clone_from(&st.buf.0);
    chars::pull(&fork.0, &mut fork.1, &st.prog, &mut fork.2).unwrap();
    let slot = usize::from(st.v2_to_obj["b"].slot);
    let ch = chars::get(&fork.1.view(), slot).unwrap();
    assert_eq!((ch.power, ch.toughness), (13, 15));

    to_next_turn(&mut st);
    for (id, pt) in [("a", (1, 1)), ("b", (1, 3)), ("c", (3, 3)), ("d", (1, 1))] {
        assert_eq!(size(&st, id), pt, "{id} after cleanup");
    }
}

/// A token pumped this turn returns to its base next turn: a token by definition, and a token
/// copy of a known card (its card's size). A token with no base on the wire keeps its observed
/// size as its base.
#[test]
fn a_pumped_token_returns_to_its_base() {
    let sess = session();
    let p0 = [
        P { id: "w", name: "Wisp Token", token: true, pt: Some((4, 4)), ..BASE },
        P { id: "e", name: "Hound Embalmed Token", token: true, pt: Some((6, 6)), ..BASE },
        P { id: "u", name: "Riddle Token", token: true, pt: Some((3, 3)), ..BASE },
    ];
    let req = choose("end", &p0, &[], QUIET);
    let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
    for (id, pt) in [("w", (4, 4)), ("e", (6, 6)), ("u", (3, 3))] {
        assert_eq!(size(&st, id), pt, "{id}");
    }
    assert_eq!(check(&st, &req.decision.observation), []);
    to_next_turn(&mut st);
    for (id, pt) in [("w", (1, 1)), ("e", (1, 1)), ("u", (3, 3))] {
        assert_eq!(size(&st, id), pt, "{id} after cleanup");
    }
}

/// Observed keywords `chars` lacks are granted until end of turn.
#[test]
fn observed_keywords_last_until_end_of_turn() {
    let sess = session();
    let p0 = [P { id: "a", keywords: r#""deathtouch","haste""#, ..BASE }];
    let req = choose("end", &p0, &[], QUIET);
    let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
    let both = chars::kw::DEATHTOUCH | chars::kw::HASTE;
    assert_eq!(kws(&st, "a") & both, both);
    assert_eq!(check(&st, &req.decision.observation), []);
    to_next_turn(&mut st);
    assert_eq!(kws(&st, "a") & both, 0);
}

/// A permanent the wire gives no size still gets its observed keywords: an artifact observed
/// indestructible is, until end of turn.
#[test]
fn keywords_reach_a_permanent_with_no_size() {
    let sess = session();
    let p0 = [P { id: "q", name: "Charm", pt: None, keywords: r#""indestructible""#, ..BASE }];
    let req = choose("end", &p0, &[], QUIET);
    let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
    assert_eq!(kws(&st, "q") & chars::kw::INDESTRUCTIBLE, chars::kw::INDESTRUCTIBLE);
    assert_eq!(check(&st, &req.decision.observation), []);
    to_next_turn(&mut st);
    assert_eq!(kws(&st, "q") & chars::kw::INDESTRUCTIBLE, 0);
}

/// A printed keyword the wire leaves out (lost this turn) is removed until end of turn, and
/// the printed one returns after cleanup; one a keyword counter on the wire grants is kept
/// though the keyword list leaves it out.
#[test]
fn lost_keywords_last_until_end_of_turn() {
    let sess = session();
    let p0 = [
        P { id: "f", name: "Sentry", ..BASE },
        P { id: "g", name: "Sentry", keywords: r#""flying""#, ..BASE },
        P { id: "c", counters: r#""flying":1"#, ..BASE },
    ];
    let req = choose("end", &p0, &[], QUIET);
    let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
    assert_eq!(kws(&st, "f") & chars::kw::FLYING, 0);
    for id in ["g", "c"] {
        assert_eq!(kws(&st, id) & chars::kw::FLYING, chars::kw::FLYING, "{id}");
        assert_eq!(records_on(&st, id), Vec::<[i16; 3]>::new(), "{id}");
    }
    assert_eq!(check(&st, &req.decision.observation), []);
    to_next_turn(&mut st);
    assert_eq!(kws(&st, "f") & chars::kw::FLYING, chars::kw::FLYING);
}

/// A card the program does not know keeps its observed size as its base: equipped with +2/+2,
/// a 5/5 stands on a 3/3 base of its own, so it is still 5/5 after cleanup (not 7/7), and an
/// unequipped object of the same card keeps a 5/5 base.
#[test]
fn a_stub_under_an_attachment_keeps_its_observed_size() {
    let sess = session();
    let p0 = [
        P { id: "r", name: "Riddle Beast", pt: Some((5, 5)), ..BASE },
        P { id: "k", name: "Banner", pt: None, attached: Some("r"), ..BASE },
        P { id: "n", name: "Riddle Beast", pt: Some((5, 5)), ..BASE },
        P { id: "h", pt: Some((3, 3)), ..BASE },
        P { id: "j", name: "Banner", pt: None, attached: Some("h"), ..BASE },
    ];
    let req = choose("end", &p0, &[], QUIET);
    let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
    for id in ["r", "n", "h"] {
        assert_eq!(size(&st, id), if id == "h" { (3, 3) } else { (5, 5) }, "{id}");
        assert_eq!(records_on(&st, id), Vec::<[i16; 3]>::new(), "{id}");
    }
    assert_eq!(check(&st, &req.decision.observation), []);
    to_next_turn(&mut st);
    for (id, pt) in [("r", (5, 5)), ("n", (5, 5)), ("h", (3, 3))] {
        assert_eq!(size(&st, id), pt, "{id} after cleanup");
    }
}

/// A change past what one record's i16 registers hold takes two: a 1/1 under -5/-5 observed at
/// 32767/32767 is +32771/+32771 over its staged -4/-4.
#[test]
fn a_change_past_the_register_range_takes_two_records() {
    let sess = session();
    let p0 = [
        P { id: "x", pt: Some((32767, 32767)), ..BASE },
        P { id: "z", name: "Shroud", pt: None, attached: Some("x"), ..BASE },
    ];
    let req = choose("end", &p0, &[], QUIET);
    let st = stage::stage_observation(&sess, &req, 9).unwrap();
    assert_eq!(size(&st, "x"), (32767, 32767));
    assert_eq!(records_on(&st, "x"), [[32767, 32767, 0], [4, 4, 0]]);
    assert_eq!(check(&st, &req.decision.observation), []);
}

/// The real program uses no routine id of the shadow keyword range, so every grant and
/// removal routine exists.
#[test]
fn the_real_program_has_the_keyword_routines() {
    let cat = match ShadowCatalog::load_real() {
        Ok(cat) => cat,
        Err(e) if std::env::var_os("GX_ORACLE_REQUIRE").is_none() => {
            return println!("the_real_program_has_the_keyword_routines: SKIP: {e}");
        }
        Err(e) => panic!("GX_ORACLE_REQUIRE set but load_real failed: {e}"),
    };
    let gs = parse_game_start(&parse(br#"{"game_id":"r","seat":"p0","agent_seed":1,"own_deck":{"deck_id":"d","name":"A","decklist":[]}}"#).unwrap());
    let prog = &cat.build_session(&gs, 1).prog;
    assert!((0..17).all(|b| prog.kw_grant_routine(b).is_some()));
    assert!((0..19).all(|b| prog.kw_remove_routine(b).is_some()));
    assert_eq!(prog.kw_grant_routine(17), None);
}

/// The synthetic set: every field the check reads, staged and read back without a mismatch;
/// and each field changed on the wire alone is named by the check (it is not blind to it).
#[test]
fn staged_state_reads_back_as_the_observation() {
    let sess = session();
    let p0 = [
        P { id: "a", pt: Some((5, 4)), counters: r#""+1/+1":1"#, tapped: true, damage: 1, ..BASE },
        P { id: "b", name: "Warden", keywords: r#""lifelink""#, pt: Some((1, 3)), ..BASE },
        P { id: "q", name: "Charm", pt: None, attached: Some("a"), ..BASE },
        P { id: "s", owner: "p1", ..BASE },
    ];
    let p1 = [P { id: "w", name: "Wisp Token", owner: "p1", ctl: "p1", token: true, ..BASE }];
    let gy = r#"{"object_id":"g1","card_name":"Hound","owner_seat":"p0","controller_seat":"p0","zone":"graveyard","characteristics":{"types":["creature"],"mana_value":1}}"#;
    let seat = (17, 2, r#""W":1,"U":2"#, gy);
    for phase in ["precombat_main", "end"] {
        let req = choose(phase, &p0, &p1, seat);
        let st = stage::stage_observation(&sess, &req, 9).unwrap();
        let obs = &req.decision.observation;
        assert_eq!(check(&st, obs), [], "{phase}");

        let mut wrong = obs.clone();
        let (me, a) = (&mut wrong.players[0], 0);
        (me.life, me.hand_count, me.library_count) = (3, 1, 2);
        let gone = me.graveyard[0].clone();
        me.exile.push(gone);
        me.graveyard.clear();
        (me.poison, me.energy) = (1, 2);
        me.mana_pool.insert("G".into(), 1);
        let pa = &mut me.battlefield[a];
        (pa.tapped, pa.damage, pa.attached_to) = (false, 0, Some("b".into()));
        (pa.obj.power, pa.obj.toughness) = (Some(6), Some(6));
        pa.obj.keywords.push("flying".into());
        pa.counters.insert("+1/+1".into(), 2);
        (pa.obj.controller_seat, pa.obj.is_token) = ("p1".into(), true);
        me.battlefield[2].attached_to = None;
        let pb = &mut me.battlefield[1];
        pb.obj.keywords = vec!["glimmerstep".into()];
        pb.obj.colors.push("green".into());
        pb.obj.types.push("artifact".into());
        pb.attacking = true;
        pb.counters.insert("glimmer".into(), 1);
        let mut zz = me.battlefield[3].clone();
        zz.obj.object_id = "zz".into();
        me.battlefield.push(zz);
        let ps = &mut me.battlefield[3];
        (ps.obj.face_down, ps.phased_out) = (true, true);
        wrong.stack.push(StackRec::default());
        let got: std::collections::BTreeSet<_> = check(&st, &wrong).iter().map(|m| m.field).collect();
        let want = [
            "attached_to", "attacking", "battlefield_size", "colours", "controller", "counters",
            "counters_unmapped", "damage", "energy", "exile_size", "face_down", "graveyard_size",
            "hand_size", "keywords_extra", "keywords_missing", "keywords_unmapped", "library_size",
            "life", "mana_pool", "missing", "phased_out", "poison", "power", "stack_size", "tapped",
            "token", "toughness", "types",
        ];
        assert_eq!(got, want.into_iter().collect(), "{phase}");
    }
}

/// Generated cases, every combination of card (two printed sizes and a token by definition),
/// +1/+1 counters (0 to 2), observed change (shrinks, none, pumps, power only), controller and
/// step: the staged size is the observed one, the check finds nothing, and from the end step
/// cleanup leaves the printed size plus counters.
#[test]
fn observed_size_grid() {
    let sess = session();
    let cards = [("Hound", (1, 1)), ("Warden", (1, 3)), ("Wisp Token", (1, 1))];
    let changes = [(-1, 0), (0, -2), (0, 0), (4, 4), (12, 12), (3, 0)];
    for (name, (bp, bt)) in cards {
        for (n, (dp, dt)) in (0..3).flat_map(|n| changes.map(|c| (n, c))) {
            let pt = (bp + n + dp, bt + n + dt);
            if pt.1 <= 0 {
                continue;
            }
            let counters = if n > 0 { format!(r#""+1/+1":{n}"#) } else { String::new() };
            for (ctl, phase) in ["p0", "p1"].iter().flat_map(|c| ["precombat_main", "end"].map(|p| (*c, p))) {
                let x = P { id: "x", name, owner: ctl, ctl, token: name.ends_with("Token"), pt: Some(pt), counters: &counters, ..BASE };
                let (mine, theirs) = if ctl == "p0" { (vec![x], vec![]) } else { (vec![], vec![x]) };
                let req = choose(phase, &mine, &theirs, QUIET);
                let case = format!("{name} +{n} counters, change {dp}/{dt}, {ctl}, {phase}");
                let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
                assert_eq!(size(&st, "x"), (pt.0 as i16, pt.1 as i16), "{case}");
                assert_eq!(check(&st, &req.decision.observation), [], "{case}");
                if phase == "end" {
                    to_next_turn(&mut st);
                    assert_eq!(size(&st, "x"), ((bp + n) as i16, (bt + n) as i16), "{case}, next turn");
                }
            }
        }
    }
}
