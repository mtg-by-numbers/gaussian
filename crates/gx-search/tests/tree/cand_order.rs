//! (w) `Config::cand_order`: at a target decision the other candidates are
//! ordered by side and size (`rank`) instead of by edge key, `side` also
//! leaves out the other side, an object the answerer does not see ranks last,
//! the order is a function of the position and the key set, and `key` is
//! today's order. `net` orders by the network's policy score, highest first,
//! ties by key: a move with a large key that the network rates highest is a
//! candidate, and a shuffled list gives the same candidates.
//!
//! The position is built by hand on an empty four-seat store: seat 0 answers
//! and searches, owns slots 0 to 4 (low card numbers, so low keys) and the
//! opposing objects follow with higher card numbers; the facts the ranking
//! reads (controller and size) are the board's own table.

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class};
use gx_search::determinise::St;
use gx_search::sim::{CandOrder, MAX_CANDIDATES};
use gx_search::tree::key::{Cands, EdgeKey, candidates_in, key};
use gx_search::tree::pay::Ask;
use gx_search::tree::rank::Ranker;
use gx_search::tree::scored::{Held, wider};
use gx_state::play::store;
use gx_state::zone;

const ME: u8 = 0;
/// The strongest opposing object, last in key order.
const BIG: u16 = 10;

struct Board {
    g: Box<St>,
    size: [u32; 16],
}

/// Slots 0 to 4 are seat 0's; 5 to 7 seat 1's, 8 and 9 seat 2's, `BIG` seat
/// 2's too. Seat 2 has the least life.
fn board() -> Board {
    let mut g = Box::new(St::EMPTY);
    let bf = zone::battlefield(store::N);
    let mut size = [0u32; 16];
    #[allow(clippy::needless_range_loop)]
    for i in 0..=usize::from(BIG) {
        let (owner, card, sz) = match i {
            0..=4 => (0, i as u16 + 1, 1),
            5..=7 => (1, i as u16 + 6, 2 + i as u32 - 5),
            8 | 9 => (2, i as u16 + 6, 4),
            _ => (2, 16, 9),
        };
        let s = &mut g.slots[i];
        s.zone = bf;
        s.card = card;
        s.face = 0;
        s.known = 0xFF;
        s.set_owner(owner);
        s.set_controller(owner);
        size[i] = sz;
    }
    for (s, life) in [(0, 40), (1, 30), (2, 5), (3, 20)] {
        g.seats[s].life = life;
    }
    Board { g, size }
}

fn dec() -> Decision {
    Decision {
        seat: ME,
        answerer: ME,
        kind: DecisionKind::Choose,
        topic: Topic::Target,
        frame: 0,
        count: 2,
        tag: 0,
    }
}

fn obj(slot: u16) -> u32 {
    legal::code(class::CHOOSE, OBJECT_BASE + u32::from(slot))
}

fn seat(s: u8) -> u32 {
    legal::code(class::CHOOSE, u32::from(s))
}

/// The candidates of `codes` led by `codes[0]` under `order`.
fn cands(b: &Board, order: CandOrder, codes: &[u32]) -> Cands {
    let read = |s: u16| {
        let o = b.g.slots.get(usize::from(s))?;
        Some((o.controller(), b.size[usize::from(s)]))
    };
    let d = dec();
    let ask = Ask {
        dec: &d,
        searching: ME,
        codes,
        base: 0,
        cap: MAX_CANDIDATES,
        edge_state: true,
    };
    let r = (order != CandOrder::Key).then(|| Ranker::given(order, &read));
    candidates_in(&b.g, &ask, r.as_ref())
}

fn keys(c: &Cands) -> Vec<EdgeKey> {
    c.keys().collect()
}

fn has(b: &Board, c: &Cands, code: u32) -> bool {
    let k = key(&b.g, &dec(), ME, code, true).0;
    c.find(k).is_some()
}

/// Own objects first in the list, then the opposing ones; the lead is the
/// weakest opposing object.
fn crowded() -> Vec<u32> {
    let mut codes = vec![obj(5)];
    codes.extend((0..=4).map(obj));
    codes.extend((6..=BIG).map(obj));
    assert!(codes.len() > MAX_CANDIDATES);
    codes
}

#[test]
fn rank_offers_the_strongest_opposing_object_and_key_does_not() {
    let b = board();
    let codes = crowded();
    let by_key = cands(&b, CandOrder::Key, &codes);
    assert!(!has(&b, &by_key, obj(BIG)), "key order offered the last key");
    let ranked = cands(&b, CandOrder::Rank, &codes);
    assert!(has(&b, &ranked, obj(BIG)), "rank left out the strongest");
    assert_eq!(ranked.c[1].code, codes.iter().position(|&c| c == obj(BIG)).unwrap() as u16);
    assert_eq!(ranked.n as usize, MAX_CANDIDATES);
}

#[test]
fn an_own_lead_lists_own_objects_first() {
    let b = board();
    let mut codes = vec![obj(0)];
    codes.extend((5..=BIG).map(obj));
    codes.extend((1..=4).map(obj));
    let c = cands(&b, CandOrder::Rank, &codes);
    for i in 1..5 {
        let k = c.c[i].key;
        let own = (1..=4).any(|s| key(&b.g, &dec(), ME, obj(s), true).0 == k);
        assert!(own, "candidate {i} is not the lead's side");
    }
}

#[test]
fn the_weakest_live_opposing_seat_comes_right_after_an_opposing_lead() {
    let b = board();
    let mut codes = vec![obj(BIG)];
    codes.extend([seat(1), seat(2), seat(3), seat(0)]);
    codes.extend((0..=4).map(obj));
    let by_key = cands(&b, CandOrder::Key, &codes);
    assert!(!has(&b, &by_key, seat(2)));
    let c = cands(&b, CandOrder::Rank, &codes);
    assert_eq!(c.c[1].code, 2, "seat 2 has the least life");
    assert_eq!(c.c[1].key, key(&b.g, &dec(), ME, seat(2), true).0);
}

#[test]
fn side_leaves_out_own_objects_with_two_opposing_and_keeps_them_with_one() {
    let b = board();
    let codes = [obj(5), obj(6), obj(0), obj(1)];
    let c = cands(&b, CandOrder::Side, &codes);
    assert_eq!(c.n, 2);
    assert!(!has(&b, &c, obj(0)) && !has(&b, &c, obj(1)));
    assert_eq!(c.cut, 2);
    let rank = cands(&b, CandOrder::Rank, &codes);
    assert_eq!(rank.n, 4);
    let one = [obj(5), obj(0), obj(1)];
    let c = cands(&b, CandOrder::Side, &one);
    assert_eq!(c.n, 3, "one opposing candidate: the other side stays");
}

#[test]
fn an_object_the_answerer_does_not_see_ranks_last() {
    let mut b = board();
    let hidden = 11u16;
    let s = &mut b.g.slots[usize::from(hidden)];
    s.zone = zone::hand(1);
    s.card = 99;
    s.known = 0;
    s.set_owner(1);
    s.set_controller(1);
    b.size[usize::from(hidden)] = 50;
    let codes = [obj(5), obj(hidden), obj(0), obj(BIG)];
    let c = cands(&b, CandOrder::Rank, &codes);
    assert_eq!(c.c[3].code, 1, "the hidden object is last whatever its size");
    assert_eq!(c.c[1].code, 3);
}

#[test]
fn the_order_does_not_depend_on_the_list() {
    let b = board();
    let base = crowded();
    for order in [CandOrder::Key, CandOrder::Rank, CandOrder::Side] {
        let want = keys(&cands(&b, order, &base));
        let mut rest = base[1..].to_vec();
        for turn in 0..rest.len() {
            rest.rotate_left(1);
            let mut codes = vec![base[0]];
            codes.extend(rest.iter().copied());
            assert_eq!(keys(&cands(&b, order, &codes)), want, "{order:?} turn {turn}");
            codes[1..].reverse();
            assert_eq!(keys(&cands(&b, order, &codes)), want, "{order:?} reversed");
        }
    }
}

#[test]
fn key_order_is_ascending_by_key_after_the_lead() {
    let b = board();
    let c = cands(&b, CandOrder::Key, &crowded());
    let k = keys(&c);
    assert!(k[1..].windows(2).all(|w| w[0] < w[1]));
}

/// The network's score of each listed code: `BIG` highest, then the own
/// objects by slot, every other opposing object lowest (a stand-in for a
/// policy head, read per code and never per place in the list).
fn score(code: u32) -> i32 {
    match (0..=BIG).find(|&s| obj(s) == code) {
        Some(BIG) => 1_000,
        Some(s) if s <= 4 => 500 - i32::from(s),
        _ => 0,
    }
}

fn net_cands(b: &Board, codes: &[u32]) -> Cands {
    let logits: Vec<i32> = codes.iter().map(|&c| score(c)).collect();
    let d = dec();
    let ask = Ask {
        dec: &d,
        searching: ME,
        codes,
        base: 0,
        cap: MAX_CANDIDATES,
        edge_state: true,
    };
    let r = Ranker::scored(&logits);
    candidates_in(&b.g, &ask, Some(&r))
}

#[test]
fn net_offers_the_move_the_network_rates_highest_whatever_its_key() {
    let b = board();
    let codes = crowded();
    assert!(!has(&b, &cands(&b, CandOrder::Key, &codes), obj(BIG)));
    let c = net_cands(&b, &codes);
    assert_eq!(c.n as usize, MAX_CANDIDATES);
    assert_eq!(c.c[0].code, 0, "the base answer leads");
    assert_eq!(c.c[1].code, codes.iter().position(|&x| x == obj(BIG)).unwrap() as u16);
    // Then the own objects, by score: slots 0 to 3 (slot 4 is cut).
    let want: Vec<EdgeKey> = (0..=3).map(|s| key(&b.g, &dec(), ME, obj(s), true).0).collect();
    assert_eq!(&keys(&c)[2..], &want[..]);
    assert_eq!(c.cut as usize, codes.len() - MAX_CANDIDATES);
}

#[test]
fn net_ties_fall_back_to_the_key_order() {
    let b = board();
    let codes = crowded();
    let logits = vec![7; codes.len()];
    let d = dec();
    let ask = Ask { dec: &d, searching: ME, codes: &codes, base: 0, cap: MAX_CANDIDATES, edge_state: true };
    let r = Ranker::scored(&logits);
    let tied = candidates_in(&b.g, &ask, Some(&r));
    assert_eq!(keys(&tied), keys(&cands(&b, CandOrder::Key, &codes)));
}

#[test]
fn net_order_does_not_depend_on_the_list() {
    let b = board();
    let base = crowded();
    let want = keys(&net_cands(&b, &base));
    let mut rest = base[1..].to_vec();
    for turn in 0..rest.len() {
        rest.rotate_left(1);
        let mut codes = vec![base[0]];
        codes.extend(rest.iter().copied());
        assert_eq!(keys(&net_cands(&b, &codes)), want, "turn {turn}");
        codes[1..].reverse();
        assert_eq!(keys(&net_cands(&b, &codes)), want, "reversed");
    }
}

#[test]
fn net_scores_one_key_by_its_best_code() {
    // Two objects with one key (same card, same state): the better score of
    // the two places the key, wherever each is listed.
    let mut b = board();
    b.g.slots[9] = b.g.slots[8];
    let codes = [obj(5), obj(8), obj(9), obj(6), obj(7), obj(0), obj(1), obj(2)];
    let at = |hi: u16| {
        let d = dec();
        let logits: Vec<i32> = codes.iter().map(|&c| if c == obj(hi) { 90 } else { 10 - i32::from(c == obj(0)) }).collect();
        let ask = Ask { dec: &d, searching: ME, codes: &codes, base: 0, cap: 3, edge_state: true };
        let r = Ranker::scored(&logits);
        keys(&candidates_in(&b.g, &ask, Some(&r)))
    };
    assert_eq!(at(8), at(9));
    assert_eq!(at(8)[1], key(&b.g, &dec(), ME, obj(8), true).0);
}

/// The net is read only where there is something to cut: a list longer than
/// the limit made so by mana abilities and by codes of one key holds no more
/// distinct moves than the limit, and a list with one more distinct move does.
#[test]
fn net_reads_only_where_more_distinct_moves_than_the_limit() {
    let b = board();
    let d = dec();
    let ask = |codes: &'static [u32]| Ask {
        dec: &d,
        searching: ME,
        codes,
        base: 0,
        cap: MAX_CANDIDATES,
        edge_state: true,
    };
    let mana = legal::code(class::MANA, 0);
    let mut one_key = vec![obj(0), obj(1), obj(2), obj(3), obj(4), obj(5)];
    one_key.extend([mana, mana, obj(5), obj(5), obj(0)]);
    assert!(one_key.len() > MAX_CANDIDATES);
    let one_key: &'static [u32] = Box::leak(one_key.into_boxed_slice());
    assert!(!wider(&b.g, &ask(one_key)), "six distinct moves fit");
    let mut seven = one_key.to_vec();
    seven.push(obj(6));
    let seven: &'static [u32] = Box::leak(seven.into_boxed_slice());
    assert!(wider(&b.g, &ask(seven)), "a seventh distinct move");
    let a = Ask { cap: 3, ..ask(one_key) };
    assert!(wider(&b.g, &a), "the limit is the caller's cap");
}

/// The default order holds no net reading, and the candidates the net picks
/// hold the logit of each, found by code.
#[test]
fn held_logits_are_by_code_and_the_key_order_holds_none() {
    let b = board();
    let codes = crowded();
    assert_eq!(cands(&b, CandOrder::Key, &codes).held, None);
    let logits: Vec<i32> = codes.iter().map(|&c| score(c)).collect();
    let c = net_cands(&b, &codes);
    let h = Held::of(c.as_slice(), &logits, None).expect("every code has a row");
    let want: Vec<i32> = c.as_slice().iter().map(|x| logits[usize::from(x.code)]).collect();
    assert_eq!(&h.scores(c.as_slice()).unwrap()[..want.len()], &want[..]);
    // A candidate the read did not score is not guessed.
    let mut other = c;
    other.c[1].code = 11;
    assert_eq!(h.scores(other.as_slice()), None);
    assert!(Held::of(c.as_slice(), &logits[..2], None).is_none());
}
