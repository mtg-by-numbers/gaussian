//! A colour prevention shield our own agent chose is staged again until the turn
//! changes (CR 611.2a, 615.1; #6640): the wire does not list it.

gx_alloc::install!();

use gx_core::control::DecisionKind;
use gx_front::json::parse;
use gx_front::lower::index::Index;
use gx_server::sbagent::msg::{Choose, parse_choose, parse_game_start};
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{
    Decider, ShadowCatalog, ShadowConfig, ShadowPolicy, ShadowSession, StagedState, stage,
};
use gx_state::event::EmitStore;
use gx_state::store::d07_replacement::Shield;

/// A spell that asks for a colour and shields against its sources this turn (Oracle id).
const SPELL: &str = "8e414ad6-ba19-44a1-a291-2e420734a6dd";
const COLOURS: [&str; 5] = ["white", "blue", "black", "red", "green"];

/// Stages every priority decision and keeps its live shield rows; picks `colour`.
struct Watch {
    colour: usize,
    seen: std::rc::Rc<std::cell::RefCell<Vec<Vec<Shield>>>>,
}
impl Decider for Watch {
    fn reset(&mut self, _: u64, _: u8) {}
    fn decide(&mut self, s: &mut StagedState, _: &Choose) -> Option<usize> {
        self.seen.borrow_mut().push(live(s));
        Some(0)
    }
    fn decide_choice(&mut self, _: &ShadowSession, _: &Choose, _: u64) -> Option<u64> {
        Some(self.colour as u64)
    }
}

fn live(s: &mut StagedState) -> Vec<Shield> {
    let r = s.buf.0.regions();
    let free = |k: usize| r.shields_free[k / 32] & (1 << (k % 32)) != 0;
    (0..r.shields.len()).filter(|&k| !free(k)).map(|k| r.shields[k]).collect()
}

/// The release's name of the spell, or `None` (said) without a release.
fn name() -> Option<(ShadowCatalog, String)> {
    let need = std::env::var_os("GX_ORACLE_REQUIRE").is_some();
    let cat = match ShadowCatalog::load_real() {
        Ok(cat) => cat,
        Err(e) if !need => {
            println!("shadow_shields: SKIP: {e}");
            return None;
        }
        Err(e) => panic!("GX_ORACLE_REQUIRE set but load_real failed: {e}"),
    };
    let dir = gx_front::ogram::default_dir().expect("the release is present");
    let rel = gx_front::ogram::Release::open(&dir).expect("the release opens");
    let index = Index::open(&rel).expect("the index opens");
    let name = index.name_of(SPELL).expect("the spell is indexed").to_owned();
    Some((cat, name))
}

fn start(name: &str) -> gx_server::sbagent::msg::GameStart {
    let deck = format!(r#""decklist":[{{"name":"{name}","count":4}}]"#);
    parse_game_start(&parse(format!(
        r#"{{"game_id":"sh","seat":"p0","agent_seed":3,"own_deck":{{"deck_id":"a","name":"A",{deck}}},"opponent_deck":{{"deck_id":"b","name":"B",{deck}}}}}"#
    ).as_bytes()).unwrap())
}

/// A decision of p0 on `turn`: `kind` and its candidates, the spell on the stack or not.
fn ask(turn: u32, (kind, source): (&str, &str), stack: &str, cands: &str) -> Choose {
    let seat = |s: &str| {
        format!(
            r#"{{"seat":"{s}","life":20,"hand_count":0,"library_count":20,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}}"#
        )
    };
    let source = if source.is_empty() {
        String::new()
    } else {
        format!(r#","source":{{"card_name":"{source}","object_id":"sp"}}"#)
    };
    parse_choose(&parse(format!(
        r#"{{"game_id":"sh","decision":{{"acting_seat":"p0","seat_step":1,"context":{{"kind":"{kind}"{source}}},"observation":{{"viewer":"p0","turn":{turn},"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{},{}],"stack":[{stack}],"known":[]}},"candidates":[{cands}]}}}}"#,
        seat("p0"), seat("p1"),
    ).as_bytes()).unwrap())
}

fn colours() -> String {
    let one = |(i, c): (usize, &&str)| {
        format!(r#"{{"candidate_id":{i},"semantic":{{"kind":"choose_color","color":"{c}"}}}}"#)
    };
    COLOURS.iter().enumerate().map(one).collect::<Vec<_>>().join(",")
}

const PASS: &str = r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":1,"semantic":{"kind":"pass"}}"#;

/// The row the engine itself leaves when the spell resolves and `colour` is chosen.
fn engine_row(cat: &ShadowCatalog, name: &str, colour: usize) -> Shield {
    let sess = cat.build_session(&start(name), 5);
    let stack = format!(
        r#"{{"object_id":"sp","card_name":"{name}","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell","copy":false,"targets":[],"modes":[0],"x_value":null}}"#
    );
    let req = ask(4, ("priority", ""), &stack, PASS);
    let mut st = stage::stage_observation(&sess, &req, 9).unwrap();
    let mut asked = false;
    for _ in 0..8 {
        let choose = st.decision.kind == DecisionKind::Choose;
        asked |= choose;
        st.apply(if choose { colour } else { 0 }).expect("a decision follows");
        if let [row] = live(&mut st)[..] {
            assert!(asked, "the spell asks for its colour");
            return row;
        }
    }
    panic!("the spell left no shield");
}

#[test]
fn a_chosen_colour_shield_is_staged_until_the_turn_changes() {
    let Some((cat, name)) = name() else { return };
    for (colour, word) in COLOURS.iter().enumerate() {
        let seen = std::rc::Rc::default();
        let watch = Watch { colour, seen: std::rc::Rc::clone(&seen) };
        let mut p = ShadowPolicy::new(ShadowConfig::default(), cat.clone(), watch);
        p.game_start(&start(&name));
        p.choose(&ask(4, ("priority", ""), "", PASS));
        // A mana source's colour is no shield.
        p.choose(&ask(4, ("choice", "Unlisted"), "", &colours()));
        p.choose(&ask(4, ("priority", ""), "", PASS));
        p.choose(&ask(4, ("choice", &name), "", &colours()));
        p.choose(&ask(4, ("priority", ""), "", PASS));
        p.choose(&ask(4, ("priority", ""), "", PASS));
        p.choose(&ask(5, ("priority", ""), "", PASS));
        let seen = seen.borrow();
        let n: Vec<usize> = seen.iter().map(Vec::len).collect();
        assert_eq!(n, [0, 0, 1, 1, 0], "{word}");
        // The same row as the engine's own, but for the spell that is gone.
        let want = Shield { source: 0, ..engine_row(&cat, &name, colour) };
        assert_eq!((seen[2][0], seen[3][0]), (want, want), "{word}");
    }
}
