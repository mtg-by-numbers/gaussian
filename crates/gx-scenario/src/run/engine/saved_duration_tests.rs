//! A save from before `dur::WHILE_PHASED_IN` (CR 702.26f; 06 "Durations"): it holds "for as long
//! as it remains on the battlefield" as `dur::WHILE_ON_BATTLEFIELD`, and plays on as it did then.

use super::*;
use gx_blob::StoreCodec as _;
use gx_state::event::emit::dur;

/// Whether an effect with duration `kind` is in the store.
fn lasts(kind: u8) -> impl Fn(&n4::Store) -> bool {
    move |g| g.ce.iter().any(|r| r.dur_kind == kind)
}

/// Plays `text` on an engine whose cards lower `with`, saves the game at its first facts and loads
/// it, then plays the rest; each fact that does not hold, by line. `None` with no card data.
fn saved(text: &str, with: Mutation, stored: &dyn Fn(&n4::Store) -> bool) -> Option<Vec<u32>> {
    let sc = dsl::parse(text).expect("the scenario parses");
    let mut e = CoreEngine::mutant(with);
    match e.setup(&sc) {
        Err(Lined {
            item: Refusal::NotImpl(m),
            ..
        }) => {
            eprintln!("skipped: {m}");
            return None;
        }
        r => r.expect("setup"),
    }
    let (mut loaded, mut wrong) = (false, Vec::new());
    for s in &sc.steps {
        match &s.item {
            dsl::Step::Act(a) => {
                e.apply(a).expect("an action");
            }
            dsl::Step::Expect(x) => {
                if !loaded {
                    let Some(Either::N4(g)) = &mut e.game else {
                        panic!("a four-seat game");
                    };
                    assert!(stored(&g.g), "the save holds what the test is about");
                    let mut b = vec![0u8; n4::Store::MAX_BYTES];
                    let n = g.g.encode(&mut b).expect("the save");
                    let mut into = Box::new(n4::Store::EMPTY);
                    into.decode(&b[..n]).expect("the load");
                    let mut again = vec![0u8; n4::Store::MAX_BYTES];
                    let m = into.encode(&mut again).expect("the second save");
                    assert!(b[..n] == again[..m], "saved again byte for byte");
                    (g.g, g.d) = (into, Box::new(n4::Derived::ZERO));
                    e.mutation = Mutation::None;
                    loaded = true;
                }
                if !matches!(e.observe(x), Observed::Holds) {
                    wrong.push(s.line);
                }
            }
            _ => {}
        }
    }
    Some(wrong)
}

/// A creature takes another for as long as it remains, and phases out.
const TOOK: &str = r#"scenario a-real-control-effect-ends-as-its-source-phases-out
cites 702.26f 611.2b
source cr-rule 702.26f
seats 4
format commander
tag effect control status keyword multiplayer oracle
def "Glade Thief" oracle 026ef98e-4f0a-4a6d-b74f-d17ac8b10e37
def "Plain Giant" oracle 342199e0-15b6-4824-83da-25caef2592b3
def "Veil Away" oracle 42bb7ea9-f6e4-4551-8d93-3b1eae84b865

[setup]
card p1 battlefield "Glade Thief" as @thief counter +1/+1 2
card p2 battlefield "Plain Giant" as @giant counter +1/+1 1
card p1 hand "Veil Away" as @veil
mana p1 {U}{2}{W}{W}
card p1 library "Filler Card" x 12
card p2 library "Filler Card" x 12
card p3 library "Filler Card" x 12
card p4 library "Filler Card" x 12
turn p1 main1
priority p1

[actions]
p1 activate @thief target @giant
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
controller @giant p1

[actions]
p1 cast @veil target @thief target done
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
phased-out @thief
phased-in @giant
controller @giant p2

[actions]
p1 pass-to p2 main1

[expect]
phased-out @thief
controller @giant p2
"#;

/// A land is a Plains until a creature leaves, which phases out.
const LEAVES: &str = r#"scenario a-real-effect-until-its-source-leaves-outlasts-its-phasing
cites 702.26d
source cr-rule 702.26d
seats 4
format commander
tag effect layers status combat multiplayer oracle
def "Field Runner" oracle 8dac693b-c5c5-4d80-9739-a3b95949a213
def "Cinder Ground" oracle a3fb7228-e76b-4e96-a40e-20b5fed75685
def "Drift Aura" oracle 6e422d5e-d9f5-492d-b82a-31f7274d4153

[setup]
card p1 battlefield "Field Runner" as @src
card p1 battlefield "Drift Aura" as @aura attached @src
card p2 battlefield "Cinder Ground" as @land
card p1 library "Filler Card" x 12
card p2 library "Filler Card" x 12
card p3 library "Filler Card" x 12
card p4 library "Filler Card" x 12
turn p1 main1
priority p1

[actions]
p1 pass-to p1 begin-combat
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @src p2
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose target @land
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose yes

[expect]
subtype @land Plains

[actions]
p1 pass-to p2 main1
p2 pass-to p1 main1

[expect]
phased-out @src
subtype @land Plains

[actions]
p1 pass-to p2 main1
p2 pass-to p1 main1

[expect]
phased-in @src
subtype @land Plains
"#;

#[test]
fn an_old_save_plays_on_as_it_did() {
    use mutant::eng_phased_durations::M;
    let old = Mutation::EngPhasedDurations(M::WhileHereGoesOn);
    // The old save: what was taken stays taken, which only the control facts notice.
    if let Some(wrong) = saved(TOOK, old, &lasts(dur::WHILE_ON_BATTLEFIELD)) {
        let control = |l: &u32| {
            let line = TOOK.lines().nth(*l as usize - 1).unwrap_or_default();
            line.starts_with("controller @giant p2")
        };
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert!(wrong.iter().all(control), "{wrong:?}");
    }
    // A save made now ends the effect; "until it leaves" is stored as ever, and goes on.
    for (text, kind) in [
        (TOOK, dur::WHILE_PHASED_IN),
        (LEAVES, dur::WHILE_ON_BATTLEFIELD),
    ] {
        if let Some(wrong) = saved(text, Mutation::None, &lasts(kind)) {
            assert!(wrong.is_empty(), "{wrong:?}");
        }
    }
}

/// CR 122.1: a counter whose id lies above the keyword counters' (`counter::KEYWORD_TO`) is saved,
/// loaded and saved again as it is, and is still that counter in the game played on.
#[test]
fn a_save_with_a_counter_above_the_keyword_ids_plays_on() {
    let text = r#"scenario a-save-with-a-counter-above-the-keyword-ids
cites 122.1
source cr-rule 122.1
seats 4
format commander
tag counters oracle multiplayer
def "Grave Kite" oracle 65b7a7ca-0e39-4612-9bcd-743bf903544a

[setup]
card p1 battlefield "Grave Kite" as @kite counter carrion 2
card p1 library "Filler Card" x 8
turn p1 main1
priority p1

[expect]
counter @kite carrion 2
stats @kite 1 1

[actions]
p1 activate @kite
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
counter @kite carrion 0
stats @kite 2 2
"#;
    let high = |g: &n4::Store| {
        let to = u32::from(gx_state::event::counter::KEYWORD_TO);
        g.slots.iter().any(|s| s.counters_0 & 0xff >= to)
    };
    if let Some(wrong) = saved(text, Mutation::None, &high) {
        assert_eq!(wrong, Vec::<u32>::new());
    }
}
