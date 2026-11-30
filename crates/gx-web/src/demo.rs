//! `gx-web::demo`: a small table of invented cards for showing, in the
//! browser, what the real-card release does not reach yet: tokens with
//! +1/+1 counters made by an X spell (CR 107.3a, 122.1a), an Aura that
//! attaches (CR 303.4), a targeted instant on the stack (CR 601.2c), and two
//! upkeep triggers of one seat that it orders (CR 603.3b).
//!
//! The cards are scenario `def` lines (16, "Card table"), served by
//! `gx-scenario`'s `ScenarioProgram`; names are invented, no card text.
//! Seat 0's deck holds the five spells and lands; the other seats hold only
//! lands, so the board stays readable.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use gx_scenario::dsl;
use gx_scenario::run::engine::{Mutation, ScenarioProgram};
use gx_server::session::{N, Setup};
use gx_view::trig_index::stub;

/// The card table (16's `def` grammar). `#2` is the hound's card id and
/// `#65026` the heron's (`trig_index::stub::UPKEEP_GAIN`), as [`CARDS`]
/// binds them.
const DEFS: &str = r#"scenario web-demo
cites 601.2c
source cr-rule 601.2c
seats 4
format multiplayer
def "Moss Mill" land activated {T} "ADD_MANA ctx.controller, k0; RET" adds {G}
def "Grove Hound" creature 2/2 keywords vigilance
def "Hound Call" sorcery cost {G} x does "CREATE_TOKEN r1, #2, ctx.controller; ADD_COUNTERS r1, #1, ctx.x; RET"
def "Heron Call" sorcery cost {G} does "CREATE_TOKEN r1, #65026, ctx.controller; CREATE_TOKEN r2, #65026, ctx.controller; RET"
def "Thorn Ward" enchantment aura cost {G} target creature
def "Pebble Toss" instant cost {G} target creature does "ADD_COUNTERS r0, #1, #1; RET"
def "Dawn Heron" creature 1/1 keywords flying ability "Stub Upkeep Gain"

[setup]
"#;

/// Each def's card id, in `DEFS` order.
const CARDS: [u16; 7] = [1, 2, 3, 4, 5, 6, stub::UPKEEP_GAIN];

/// Seat 0's deck: (def index, copies), shuffled by the session's seed.
const DECK0: [(usize, usize); 5] = [(0, 24), (2, 8), (3, 6), (4, 6), (5, 6)];

/// The demo's program, card names (by id - 1) and setup.
pub fn game(seed: u64, autopay: bool) -> Result<(ScenarioProgram, Vec<String>, Setup), String> {
    let sc = dsl::parse(DEFS).map_err(|e| format!("demo table: {e:?}"))?;
    let defs: Vec<&dsl::Def> = sc.defs.iter().map(|d| &d.item).collect();
    let mut prog =
        ScenarioProgram::new(&defs, Mutation::None).map_err(|(i, e)| format!("def {i}: {e}"))?;
    let mut names = vec![String::new(); usize::from(stub::UPKEEP_GAIN)];
    for (row, (&card, d)) in CARDS.iter().zip(&defs).enumerate() {
        prog.bind(card, row)?;
        if let Some(n) = names.get_mut(usize::from(card) - 1) {
            n.clone_from(&d.name);
        }
    }
    let mut deck0 = Vec::new();
    for (row, copies) in DECK0 {
        let card = CARDS.get(row).copied().unwrap_or(1);
        deck0.extend(std::iter::repeat_n(card, copies));
    }
    let mut decks = vec![deck0];
    decks.extend((1..N).map(|_| vec![CARDS[0]; 60]));
    let setup = Setup {
        decks,
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay,
        start_choice: true,
        ..Default::default()
    };
    Ok((prog, names, setup))
}
