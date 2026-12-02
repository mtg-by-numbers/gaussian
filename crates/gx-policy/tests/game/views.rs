//! The masked and clairvoyant views of real positions: a masked policy
//! reads nothing of another seat's hidden cards, and the clairvoyant view
//! differs from the masked one exactly in the hidden zones.

use gx_core::control::{Decision, Outcome};
use gx_encode::view::{Object, Place};
use gx_encode::{Board, FullView, Pending, SeatView, kit};
use gx_policy::seed::tag;
use gx_policy::{ClairvoyantPolicy, Ctx, Info, Policy, Tier, answer, answer_clairvoyant, draw};
use gx_state::event::EmitStore;

use super::harness::{Game, load};

/// Every sampled position needs this many decisions between it and the next.
const EVERY: u64 = 29;
const SAMPLES: usize = 40;

fn hash(h: u64, s: &str) -> u64 {
    s.bytes()
        .fold(h, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

static SPY: Info = Info {
    name: "spy",
    tier: Tier::Experimental,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: 8,
};

/// Hashes everything a masked policy can reach through its arguments.
#[derive(Default)]
struct Spy {
    seen: u64,
}

impl Policy for Spy {
    fn info(&self) -> &'static Info {
        &SPY
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.seen = 0;
    }
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, _cx: &Ctx) -> u16 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        h = hash(h, &format!("{} {} {}", v.turn(), v.step(), v.stack_len()));
        for r in 0..v.seats() as u8 {
            h = hash(h, &format!("{:?}", v.seat_facts(r)));
        }
        for o in v.objects() {
            h = hash(h, &format!("{o:?}"));
        }
        for a in v.options(p).expect("the answerer's own decision").iter() {
            h = hash(h, &format!("{a:?}"));
        }
        self.seen = h;
        0
    }
}

/// The same reads through a clairvoyant policy's view.
#[derive(Default)]
struct Seer {
    seen: u64,
}

impl ClairvoyantPolicy for Seer {
    fn info(&self) -> &'static Info {
        &SPY
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.seen = 0;
    }
    fn choose(&mut self, v: &FullView<'_>, p: &Pending<'_>, _cx: &Ctx) -> u16 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for o in v.objects() {
            h = hash(h, &format!("{o:?}"));
        }
        for a in v.options(p).expect("the answerer's own decision").iter() {
            h = hash(h, &format!("{a:?}"));
        }
        self.seen = h;
        0
    }
}

/// What differs between a masked object and the full one at its position:
/// only what the viewer did not know.
fn same_but_identity(m: &Object, f: &Object) -> bool {
    let mut f2 = *f;
    f2.known = m.known;
    f2.card = m.card;
    f2.commander = m.commander;
    f2.types = m.types;
    f2.power = m.power;
    f2.toughness = m.toughness;
    f2.mana_value = m.mana_value;
    f2 == *m
}

/// One position's checks. `masked` and `full` are built from the same store.
fn check_position(g: &mut impl EmitStore, d: &Decision, codes: &[u32]) -> (usize, usize) {
    let p = Pending::of(d, codes);
    let masked: Vec<Object>;
    let facts;
    let mcount;
    {
        let v = SeatView::new(Board::new(&mut *g, None), d.answerer);
        masked = v.objects().collect();
        mcount = v.object_count();
        facts = (0..v.seats() as u8)
            .map(|r| v.seat_facts(r))
            .collect::<Vec<_>>();
        assert_eq!(masked.len(), mcount);
        for o in &masked {
            assert_ne!(o.place, Place::Library, "a masked view lists no library");
            if o.place == Place::Hand {
                assert_eq!(
                    o.zone_seat,
                    Some(0),
                    "a masked view lists only its own hand"
                );
            }
            if !o.known {
                assert_eq!(o.card, 0, "an unknown object shows as card 0");
            }
        }
    }
    let f = FullView::new(Board::new(&mut *g, None), d.answerer);
    let all: Vec<Object> = f.objects().collect();
    assert_eq!(all.len(), f.object_count());
    assert!(
        all.iter().all(|o| o.known),
        "a full view knows every object"
    );
    assert!(
        all.iter().enumerate().all(|(i, o)| usize::from(o.at) == i),
        "positions are the list order"
    );
    // The masked list comes first, at the same positions, differing in
    // identity only where the seat did not know the object.
    let mut revealed = 0;
    for (m, o) in masked.iter().zip(&all) {
        assert!(same_but_identity(m, o), "masked {m:?} vs full {o:?}");
        if m.known {
            assert_eq!(m, o, "a known object is the same in both");
        } else {
            assert_ne!(o.card, 0, "the full view names it");
            revealed += 1;
        }
    }
    // The tail is the hidden zones: other hands and every library, and its
    // size per seat is the public count the masked view shows.
    let tail = &all[mcount..];
    for (r, fact) in facts.iter().enumerate() {
        let r = r as u8;
        let hand = tail
            .iter()
            .filter(|o| o.place == Place::Hand && o.zone_seat == Some(r))
            .count();
        let lib = tail
            .iter()
            .filter(|o| o.place == Place::Library && o.zone_seat == Some(r))
            .count();
        assert_eq!(
            hand,
            if r == 0 { 0 } else { usize::from(fact.hand) },
            "seat {r} hand"
        );
        assert_eq!(lib, usize::from(fact.library), "seat {r} library");
        assert_eq!(
            f.seat_facts(r),
            *fact,
            "public numbers are the masked view's"
        );
    }
    assert!(
        tail.iter()
            .all(|o| matches!(o.place, Place::Hand | Place::Library) && o.card != 0)
    );
    assert_eq!(
        f.options(&p).map(|o| o.len()).ok(),
        f.masked().options(&p).map(|o| o.len()).ok()
    );
    (revealed, tail.len())
}

#[test]
fn a_masked_policy_reads_no_hidden_card_and_the_full_view_differs_in_the_hidden_zones() {
    let c = load();
    let (mut w, mut d) = Game::start(&c, 21);
    let (mut decisions, mut samples) = (0u64, 0usize);
    let (mut revealed, mut tail, mut moved, mut full_changed) = (0usize, 0usize, 0u32, 0u32);
    while samples < SAMPLES {
        let codes = w.codes(&d);
        if decisions.is_multiple_of(EVERY) && w.turn() >= 2 {
            samples += 1;
            let (r, t) = check_position(&mut *w.g, &d, &codes);
            revealed += r;
            tail += t;
            // A masked policy's reads do not change when the hidden cards
            // are permuted; the clairvoyant policy's do.
            let cx = Ctx {
                seed: 21,
                seat: d.answerer,
                ordinal: decisions as u32,
                turn: w.turn(),
            };
            let (mut spy, mut seer) = (Spy::default(), Seer::default());
            answer(&mut spy, &mut *w.g, None, &d, &codes, &cx);
            answer_clairvoyant(&mut seer, &mut *w.g, None, &d, &codes, &cx);
            let (before, before_full) = (spy.seen, seer.seen);
            let undo = kit::permute(&mut *w.g, d.answerer, 0x5eed ^ decisions);
            answer(&mut spy, &mut *w.g, None, &d, &codes, &cx);
            answer_clairvoyant(&mut seer, &mut *w.g, None, &d, &codes, &cx);
            kit::restore(&mut *w.g, &undo);
            assert_eq!(
                spy.seen, before,
                "a masked policy's reads changed with a hidden card"
            );
            moved += u32::from(undo.moved > 0);
            full_changed += u32::from(seer.seen != before_full);
        }
        let i = draw(
            &Ctx {
                seed: 21,
                seat: d.answerer,
                ordinal: decisions as u32,
                turn: 0,
            },
            tag::CHANCE,
            codes.len() as u32,
        ) as u16;
        match w.apply(&d, i) {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
        decisions += 1;
    }
    println!(
        "views: {samples} positions, {revealed} hidden objects revealed in public zones, {tail} objects in hidden zones, {moved} permuted, {full_changed} seen by the full view"
    );
    assert!(samples >= 10, "enough positions: {samples}");
    assert!(tail > 0, "the hidden zones held cards");
    assert!(
        moved > 0 && full_changed > 0,
        "the permutation reached the full view ({moved}, {full_changed})"
    );
}

/// A block option names the attacker in its combat row, as a list position.
#[test]
fn a_block_option_names_the_attacker_it_blocks() {
    use gx_core::control::DecisionKind;
    use gx_core::legal::class;
    use gx_encode::view::Named;
    use gx_state::zone::status;

    let c = load();
    let mut blocks = 0usize;
    for seed in 21..27u64 {
        let (mut w, mut d) = Game::start(&c, seed);
        let mut decisions = 0u64;
        loop {
            let codes = w.codes(&d);
            if d.kind == DecisionKind::DeclareBlockers {
                let p = Pending::of(&d, &codes);
                let g = &mut *w.g;
                let v = SeatView::new(Board::new(g, None), d.answerer);
                let objs: Vec<Object> = v.objects().collect();
                let mut by_row: Vec<(i32, u16)> = Vec::new();
                for a in v.options(&p).expect("the answerer's own decision").iter() {
                    if a.class != class::BLOCK {
                        assert_eq!(a.attacker, Named::None, "only a block names an attacker");
                        continue;
                    }
                    blocks += 1;
                    let Named::Object(i) = a.attacker else {
                        panic!("a block names a listed attacker, got {:?}", a.attacker);
                    };
                    let o = &objs[usize::from(i)];
                    assert_eq!(o.place, Place::Battlefield);
                    assert_ne!(o.status & status::ATTACKING, 0, "the attacker attacks");
                    assert_ne!(o.controller, 0, "the attacker is not the blocker's");
                    match by_row.iter().find(|(r, _)| *r == a.value) {
                        Some((_, j)) => assert_eq!(*j, i, "one row, one attacker"),
                        None => by_row.push((a.value, i)),
                    }
                }
            }
            let i = draw(
                &Ctx {
                    seed,
                    seat: d.answerer,
                    ordinal: decisions as u32,
                    turn: 0,
                },
                tag::CHANCE,
                codes.len() as u32,
            ) as u16;
            match w.apply(&d, i) {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
            decisions += 1;
        }
    }
    assert!(blocks > 0, "no block option was seen");
}
