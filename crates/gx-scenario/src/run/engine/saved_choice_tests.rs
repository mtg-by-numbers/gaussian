//! A game saved at a question that is no longer asked: a shield for all of the damage beside protection
//! (`gx-core::replace::protection`; CR 616.1, 702.16e). Every answer the question offered still leads
//! on, and no damage is left. And one at a question that lists more answers now, behind the old ones.

use super::*;
use gx_blob::StoreCodec as _;
use gx_core::control as ctl;

const PASSES: &str = "p1 pass\np2 pass\np3 pass\np4 pass\n";

/// A creature with protection from green, a shield for all damage, with `second` one for 1 damage too,
/// and a green spell that deals it 3 damage.
fn board(second: bool) -> String {
    let more = if second {
        format!("p1 cast @drop target @knight\n{PASSES}")
    } else {
        String::new()
    };
    format!(
        "scenario a-saved-question
cites 702.16e
source cr-rule 702.16e
seats 4
format commander
def \"Mist Ward\" instant cost {{0}} target creature does \"SHIELD r0, #65535, #0; RET\" replacement-routine damage prevent all affected=source
def \"Drop Ward\" instant cost {{0}} target creature does \"SHIELD r0, #1, #0; RET\" replacement-routine damage prevent all affected=source
def \"Leaf Quake\" sorcery colour G cost {{0}} filter \"creature\" does \"BATCH_OPEN; FOR_EACH_OBJ r0, #0, #4; DEAL_DAMAGE ctx.self, r0, #3; NEXT #1; BATCH_CLOSE; RET\"
def \"Pale Knight\" creature 2/9 protection G

[setup]
card p2 battlefield \"Pale Knight\" as @knight
card p1 hand \"Mist Ward\" as @ward
card p1 hand \"Drop Ward\" as @drop
card p1 hand \"Leaf Quake\" as @leaf
turn p1 main1
priority p1

[actions]
p1 cast @ward target @knight
{PASSES}{more}p1 cast @leaf
{PASSES}"
    )
}

fn four(e: &mut CoreEngine) -> &mut Game<n4::Store> {
    match &mut e.game {
        Some(Either::N4(g)) => g,
        _ => panic!("a four-seat game"),
    }
}

fn acts(e: &mut CoreEngine, text: &str) -> Result<(), String> {
    let sc = dsl::parse(text).expect("the scenario parses");
    for s in &sc.steps {
        if let dsl::Step::Act(a) = &s.item {
            e.apply(a).map_err(|r| format!("{r:?}"))?;
        }
    }
    Ok(())
}

/// Saves the game and loads it again.
fn reload(g: &mut Game<n4::Store>) {
    let mut b = vec![0u8; n4::Store::MAX_BYTES];
    let n = g.g.encode(&mut b).expect("the save");
    let mut into = Box::new(n4::Store::EMPTY);
    into.decode(&b[..n]).expect("the load");
    (g.g, g.d) = (into, Box::new(n4::Derived::ZERO));
}

/// The damage on the creature.
fn damage(g: &Game<n4::Store>) -> i64 {
    let (card, bf) = (g.handles["knight"].card, gx_state::zone::battlefield(4));
    let knight = g.g.slots.iter().find(|s| s.card == card && s.zone == bf);
    knight.expect("the creature").damage.into()
}

/// Takes every answer of the open question about damage, "pass over" too, and all that follow; how
/// many ends there are.
fn walk(g: &mut Game<n4::Store>, path: &mut Vec<u16>) -> usize {
    let dec = g.pending().expect("a step").expect("the game goes on");
    if dec.topic != ctl::Topic::Replacement {
        assert_eq!(damage(g), 0, "{path:?}");
        return 1;
    }
    let mut ends = 0;
    for k in 0..dec.count {
        let kept = (g.g.clone(), g.d.clone());
        path.push(k);
        g.control(|g, d, log, env| {
            ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, k)
        })
        .unwrap_or_else(|why| panic!("{path:?}: {why:?}"));
        ends += walk(g, path);
        path.pop();
        (g.g, g.d) = kept;
    }
    ends
}

#[test]
fn a_saved_question_about_a_shield_for_all_damage_still_takes_every_answer() {
    let before = Mutation::ProtectionEndless(mutant::protection_endless::M::EndlessShieldOrdered);
    for (second, least) in [(false, 2), (true, 5)] {
        let mut e = CoreEngine::mutant(before);
        let sc = dsl::parse(&board(second)).expect("the scenario parses");
        e.setup(&sc).expect("setup");
        acts(&mut e, &board(second)).expect("up to the question");
        // The save, read by the engine that no longer asks.
        e.mutation = Mutation::None;
        let g = four(&mut e);
        reload(g);
        let ends = walk(g, &mut Vec::new());
        assert!(ends >= least, "the question stays: {ends}");
    }
}

/// Two sources deal a creature 2 damage each, protection covers the first, and a shield for the next
/// 3 damage gives life. Before the parts of the shield were listed (CR 615.7), the answers were: all
/// it can, or protection first. Both keep their place in the list, so an index saved or recorded
/// then still means what it did; the part comes behind them.
#[test]
fn a_shield_beside_protection_keeps_the_places_of_its_old_answers() {
    let text = format!(
        "scenario a-saved-list
cites 615.7
source cr-rule 615.7
seats 4
format commander
def \"Mending Ward\" instant cost {{0}} target creature does \"SHIELD r0, #3, #0; RET\" replacement-routine damage prevent 3 affected=source gains-prevented
def \"Leaf Brute\" creature 1/9 colour G
def \"Ash Brute\" creature 1/9 colour R
def \"Pale Knight\" creature 0/9 protection G
def \"Joint Blow\" sorcery cost {{0}} target creature filter \"creature you-control\" does \"BATCH_OPEN; FOR_EACH_OBJ r1, #0, #4; DEAL_DAMAGE r1, r0, #2; NEXT #1; BATCH_CLOSE; RET\"

[setup]
card p2 battlefield \"Pale Knight\" as @knight
card p1 battlefield \"Leaf Brute\" as @leaf
card p1 battlefield \"Ash Brute\" as @ash
card p1 hand \"Mending Ward\" as @ward
card p1 hand \"Joint Blow\" as @blow
turn p1 main1
priority p1

[actions]
p1 cast @ward target @knight
{PASSES}p1 cast @blow target @knight
{PASSES}"
    );
    // The damage dealt and what the shield has left: 2 and 1 prevented, 0 and 2, 1 and 2.
    for (k, dealt, left) in [(0, 1, 0), (1, 0, 1), (2, 0, 0)] {
        let mut e = CoreEngine::mutant(Mutation::None);
        let sc = dsl::parse(&text).expect("the scenario parses");
        e.setup(&sc).expect("setup");
        acts(&mut e, &text).expect("up to the question");
        let g = four(&mut e);
        reload(g);
        let dec = g.pending().expect("a step").expect("the question");
        assert_eq!((dec.topic, dec.count), (ctl::Topic::Replacement, 3));
        g.control(|g, d, log, env| {
            ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, k)
        })
        .expect("the answer is taken");
        let s = &g.g;
        let shield = if s.shields_free[0] & 1 == 0 {
            s.shields[0].remaining
        } else {
            0
        };
        assert_eq!((damage(g), shield), (dealt, left), "answer {k}");
    }
}
