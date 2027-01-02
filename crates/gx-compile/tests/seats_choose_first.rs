//! No compiled routine has the players choose and act one by one (CR 101.4, 608.2e): what each player
//! chooses is chosen by all of them in turn order before the first of them acts, so a loop over the
//! seats asks or acts, never both (#7791).
//!
//! The walk looks at every `FOR_EACH_SEAT` of every routine of every compiled card and of every dungeon room. An op asks when it
//! is of the group `Choice`, or poses a question of its own ([`asks`]); every other op that is no flow,
//! register or query op acts, so a new op is an act until it is named. [`RIGHT`] lists the cards whose
//! text has each player finish before the next.

gx_alloc::install!();

use gx_compile::case::CaseBar;
use gx_compile::class::ClassBar;
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_front::{lower, ogram};
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{self, Arg, Ctx, Instr, OpGroup, Opcode};

/// Cards that are right as they are, each with why.
const RIGHT: &[(&str, &str)] = &[
    ("07799012", "each player faces a villainous choice in turn and does it at once (CR 701.55d)"),
    ("25c0bbc8", "each opponent who lost 3 life faces a villainous choice in turn and does it at once (CR 701.55d)"),
    ("905610cd", "each opponent faces a villainous choice in turn and does it at once (CR 701.55d)"),
    ("fb68c1ae", "each player faces a villainous choice in turn and does it at once (CR 701.55d)"),
    ("2274c7ae", "the controller alone chooses, from each library in turn"),
];

/// Whether `op` asks a player something.
fn asks(op: Opcode) -> bool {
    use Opcode as O;
    op.info().group == OpGroup::Choice && op != O::Target && op != O::Mode && op != O::ChooseRandom
        || matches!(op, O::PayCost | O::Search | O::Discard | O::Scry | O::Surveil)
}

/// Whether `op` changes something another player sees. A payment is made as it is chosen (CR 118.12),
/// a scry or surveil is each player's own look at cards all of them have looked at (701.22c), and
/// what an owner does to the order of their library nobody sees (401.4). An answer put out of sight is part of
/// the choice (101.4), and a test of a set's members changes nothing.
fn acts(i: &Instr) -> bool {
    use Opcode as O;
    let op = i.op;
    // The zone operand's low byte is the zone, 0 the library; the place in it stands above (0 its top, 1 its
    // bottom, 0x80 and more a place counted from the top, CR 401.7). In such a loop the cards are there
    // already: a set of several owners' cards moves at once before it, and each owner arranges their own.
    if op == O::MoveSet && matches!(i.args[1], Arg::Imm(z) if z & 0xFF == 0) {
        return false;
    }
    let quiet = matches!(
        op.info().group,
        OpGroup::Control | OpGroup::Register | OpGroup::Query | OpGroup::Choice
    );
    let quiet = quiet || matches!(op, O::HideAnswer | O::InSet);
    !quiet && !matches!(op, O::PayCost | O::Search | O::Scry | O::Surveil | O::LookAt | O::TakeTop)
}

/// The seat loops of `ops` that ask and act: where each stands, and what it asks and does.
fn mixed(ops: &[Op]) -> Vec<(usize, Vec<Opcode>)> {
    let ins: Vec<Instr> = ops.iter().map(|o| Instr::decode(*o).expect("a compiled op")).collect();
    let mut out = Vec::new();
    for (at, i) in ins.iter().enumerate() {
        let (Opcode::ForEachSeat, Arg::Imm(end)) = (i.op, i.args[2]) else { continue };
        let body = &ins[at + 1..usize::from(end)];
        // The controller alone chooses, for one player after another: what they say aloud tells no one who still chooses.
        let mine = body.iter().filter(|i| asks(i.op)).all(|i| i.args[2] == Arg::Ctx(Ctx::Controller));
        let acts = |i: &&Instr| acts(i) && !(mine && i.op == Opcode::RevealAnswers);
        if body.iter().any(|i| asks(i.op)) && body.iter().any(|i| acts(&i)) {
            let both = body.iter().filter(|i| asks(i.op) || acts(i));
            out.push((at, both.map(|i| i.op).collect()));
        }
    }
    out
}

#[test]
fn every_player_chooses_before_the_first_one_acts() {
    let Some(dir) = ogram::default_dir() else {
        println!("seats-choose-first: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    st.set_card_names(cards.iter().enumerate().map(|(i, l)| (l.name.as_str(), i as u16 + 1)));
    let (mut walked, mut wrong, mut met) = (0usize, Vec::new(), Vec::new());
    // The rooms of a dungeon are programs too (CR 309.4c).
    let dungeons = lower::dungeon::cards(&rel).expect("the dungeons lower");
    for l in cards.iter().chain(dungeons.cards.iter()) {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<ClassBar> = (l.levels.iter())
            .map(|lv| ClassBar { cost: lv.cost, first: lv.first })
            .collect();
        let case = l.case.map(|m| CaseBar { to_solve: m.to_solve, solved_first: m.solved_first });
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) else { continue };
        for r in &rows {
            let abilities = r.abilities.iter().map(|a| &a.ops);
            let triggers = r.triggers.iter().map(|t| &t.ops);
            for ops in std::iter::once(&r.ops).chain(abilities).chain(triggers) {
                walked += 1;
                for (at, what) in mixed(ops) {
                    let id = l.oracle_id.to_string();
                    match RIGHT.iter().find(|x| id.starts_with(x.0)) {
                        Some(x) => met.push(x.0),
                        None => wrong.push(format!("{id}: the loop at op {at}: {what:?}")),
                    }
                }
            }
        }
    }
    println!("seats-choose-first: {walked} routines, {} wrong", wrong.len());
    assert!(walked != 0, "no card of the release compiles");
    assert!(
        wrong.is_empty(),
        "{} loop(s) where a player acts before the next has chosen; write them through \
         `routine::players::together`, `gather` or `unless`:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    let gone: Vec<_> = RIGHT.iter().filter(|x| !met.contains(&x.0)).collect();
    assert!(gone.is_empty(), "no such loop any more, remove from `RIGHT`: {gone:?}");
}

/// The walk tells a loop that asks and acts from one that asks and one after it that acts.
#[test]
fn the_walk_tells_the_two_loops_apart() {
    let found = |text: &str| {
        let mut ops = [Op::ZERO; 16];
        let n = op::assemble(text, &mut ops).expect("assembles");
        mixed(&ops[..n]).len()
    };
    let ask = "FOR_EACH_SEAT r0, #0, #3\nCHOOSE_MAY r1, r0";
    assert_eq!(found(&format!("{ask}\nNEXT #0\nRET")), 0);
    assert_eq!(found("FOR_EACH_SEAT r0, #0, #3\nCHOOSE_MAY r1, r0\nDRAW r0, #1\nNEXT #0\nRET"), 1);
    assert_eq!(found("FOR_EACH_SEAT r0, #0, #3\nDRAW r0, #1\nNEXT #0\nRET"), 0);
    assert_eq!(found("FOR_EACH_SEAT r0, #0, #3\nDISCARD r0, #1, #0\nNEXT #0\nRET"), 1);
}

/// "Each player may discard their hand, then draw `n` cards": five printed cards are drawn after
/// every hand is gone (CR 101.4, 121.2c). A number read as it is drawn is refused, since the
/// plain loop would have one player discard and draw before the next (608.2e, 608.2h).
#[test]
fn a_hand_given_up_for_a_number_of_cards_that_is_not_printed_is_refused() {
    let who = PlayerSet::One(PlayerRef::Bound(0));
    let hand = || ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(who),
        filter: Filter::Card,
    };
    let of = |n: Value| {
        let steps = vec![
            Effect::Discard(Box::new(Discard::Cards {
                players: who,
                count: Value::Count(Box::new(hand())),
                random: false,
            })),
            Effect::Draw(who, n),
        ];
        let each = ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::MayBy(PlayerRef::Bound(0), steps)],
        };
        let body = Body {
            effects: vec![Effect::ForEachPlayer(Box::new(each))],
            ..Default::default()
        };
        compile(&body, &Subtypes::default()).map(|c| mixed(&c.ops).len())
    };
    assert_eq!(of(Value::Fixed(5)).expect("a printed number"), 0);
    for n in [Value::Count(Box::new(hand())), Value::X] {
        let e = of(n.clone()).expect_err("no printed number");
        let why = format!("{e:?}");
        assert!(why.contains("several players discard their hands at once"), "{n:?}: {why}");
    }
}
