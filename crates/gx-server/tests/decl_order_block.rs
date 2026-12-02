//! A block declaration is a set too (CR 509.1), but its ids are applied by
//! attacker row, then blocker slot, not in option-list order (issue 728):
//! while a menace attacker is owed its second blocker (CR 702.111b,
//! 509.1b) the decision lists no other attacker's row, so a second
//! attacker's block between the two blockers of the first would be refused.
//! Four seats play invented cards; every engine call runs armed.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::filter::CardType;
use gx_front::ir::keyword::Keyword;
use gx_front::lower::Lowered;
use gx_server::bot::Policy;
use gx_server::session::{Answer, N, Refusal, Session, Setup};
use gx_server::wire::{self, Ask};

fn invented(id: &str, menace: bool) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card: Card {
            types: vec![CardType::Creature],
            cost: Some(ManaCost::default()),
            pt: Some((1, 1)),
            abilities: if menace {
                vec![Ability::Keyword(Keyword::Menace)]
            } else {
                Vec::new()
            },
            ..Card::default()
        },
        ..Default::default()
    }
}

/// Card ids: 1 a free creature with menace, 2 a free creature without.
fn book() -> RealBook {
    let m = invented("invented-menace-raider", true);
    let p = invented("invented-plain-raider", false);
    RealBook::of(&[&m, &p]).unwrap_or_else(|e| panic!("{e}"))
}

fn session(seed: u64, pattern: &[u16]) -> Session<RealBook> {
    let deck: Vec<u16> = (0..40usize).map(|i| pattern[i % pattern.len()]).collect();
    let setup = Setup {
        decks: vec![deck; N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay: false,
        ..Default::default()
    };
    Session::new(book(), vec![String::new(); 3], setup).unwrap_or_else(|e| panic!("{e}"))
}

/// The block options of `a` as (slot, attacker row, id).
fn blocks(a: &Ask) -> Vec<(u16, u32, u32)> {
    a.options
        .iter()
        .filter(|o| o.act == "block")
        .map(|o| {
            let (slot, row) = gx_core::control::combat::split(gx_core::legal::arg_of(o.id));
            (slot, row, o.id)
        })
        .collect()
}

fn rows(a: &Ask) -> Vec<u32> {
    let mut r: Vec<u32> = blocks(a).iter().map(|b| b.1).collect();
    r.sort_unstable();
    r.dedup();
    r
}

/// The slots able to block every row of `a`.
fn common_slots(a: &Ask) -> Vec<u16> {
    let b = blocks(a);
    let rs = rows(a);
    let mut slots: Vec<u16> = b.iter().map(|x| x.0).collect();
    slots.sort_unstable();
    slots.dedup();
    slots.retain(|&s| rs.iter().all(|&r| b.iter().any(|x| x.0 == s && x.1 == r)));
    slots
}

fn id_of(a: &Ask, slot: u16, row: u32) -> u32 {
    blocks(a)
        .iter()
        .find(|b| b.0 == slot && b.1 == row)
        .map(|b| b.2)
        .unwrap_or_else(|| panic!("no block option for slot {slot} row {row}"))
}

/// Plays fixed bots until a block declaration lists at least two attacker
/// rows and `slots` blockers able to block every one of them.
fn to_blocks(seed: u64, pattern: &[u16], slots: usize) -> Option<(Session<RealBook>, u8, Ask)> {
    let mut s = session(seed, pattern);
    let mut bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
    while s.decisions() < 6000 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let (seat, a) = ask?;
        if a.kind == "declare_blockers" && rows(&a).len() >= 2 && common_slots(&a).len() >= slots {
            return Some((s, seat, a));
        }
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer).ok()?;
    }
    None
}

/// The rows of the declaration that owe a second blocker once one creature
/// blocks them (the declaration then lists no `done`), found by answering
/// one block on a replay of the same game.
fn menace_rows(seed: u64, pattern: &[u16], slots: usize) -> Vec<u32> {
    let (_, _, a) = to_blocks(seed, pattern, slots).unwrap_or_else(|| panic!("no replay"));
    let slot = common_slots(&a)[0];
    let mut out = Vec::new();
    for r in rows(&a) {
        let (mut s, seat, a) =
            to_blocks(seed, pattern, slots).unwrap_or_else(|| panic!("no replay"));
        s.answer(
            seat,
            &Answer {
                tag: a.tag,
                ids: vec![id_of(&a, slot, r)],
            },
        )
        .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
        let next = (0..N as u8)
            .flat_map(|q| s.take_out(q))
            .filter_map(|l| {
                let v = wire::read(&l).unwrap_or_else(|e| panic!("{e}"));
                (wire::kind(&v) == "decision")
                    .then(|| wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}")))
            })
            .last();
        if next.is_some_and(|n| n.options.iter().all(|o| o.act != "done")) {
            out.push(r);
        }
    }
    out
}

/// The first seed whose block declaration lists `slots` common blockers and
/// whose rows satisfy `ok` (given the menace rows), with those rows.
fn found(
    pattern: &[u16],
    slots: usize,
    ok: impl Fn(&[u32], &[u32]) -> bool,
) -> (u64, Vec<u32>, Vec<u32>) {
    for seed in 1..=60 {
        let Some((_, _, a)) = to_blocks(seed, pattern, slots) else {
            continue;
        };
        let m = menace_rows(seed, pattern, slots);
        let rest: Vec<u32> = rows(&a).into_iter().filter(|r| !m.contains(r)).collect();
        if ok(&m, &rest) {
            return (seed, m, rest);
        }
    }
    panic!("no seed posed the block declaration")
}

/// Sends `ids` as one answer on a fresh replay and returns the session's
/// recorded answers, or the refusal.
fn send(
    seed: u64,
    pattern: &[u16],
    slots: usize,
    ids: &dyn Fn(&Ask) -> Vec<u32>,
) -> Result<Vec<u32>, Refusal> {
    let (mut s, seat, a) = to_blocks(seed, pattern, slots).unwrap_or_else(|| panic!("no replay"));
    s.answer(
        seat,
        &Answer {
            tag: a.tag,
            ids: ids(&a),
        },
    )?;
    Ok(s.answers().to_vec())
}

/// Both orders of `order` (and `order` as given) are accepted and record
/// the same answers; the last `order.len()` of them are `order` sorted by
/// attacker row, then blocker slot.
fn assert_row_major(seed: u64, pattern: &[u16], slots: usize, order: &[(u16, u32)]) {
    let ids =
        |a: &Ask, o: &[(u16, u32)]| o.iter().map(|&(s, r)| id_of(a, s, r)).collect::<Vec<u32>>();
    let fwd = send(seed, pattern, slots, &|a| ids(a, order))
        .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
    let mut rev = order.to_vec();
    rev.reverse();
    let back = send(seed, pattern, slots, &|a| ids(a, &rev))
        .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
    assert_eq!(fwd, back);
    let mut keyed = order.to_vec();
    keyed.sort_by_key(|&(s, r)| (r, s));
    let (_, _, a) = to_blocks(seed, pattern, slots).unwrap_or_else(|| panic!("no replay"));
    assert_eq!(&fwd[fwd.len() - order.len()..], &ids(&a, &keyed)[..]);
}

/// CR 509.1, 702.111b: a menace attacker blocked by the first and third
/// blockers and another attacker by the one between them is accepted in
/// either order, and the engine applies it row by row.
#[test]
fn a_menace_double_block_with_an_interleaved_third_blocker_is_accepted() {
    let pat = [1u16, 2, 2];
    let (seed, m, rest) = found(&pat, 3, |m, r| !m.is_empty() && !r.is_empty());
    let (_, _, a) = to_blocks(seed, &pat, 3).unwrap_or_else(|| panic!("no replay"));
    let sl = common_slots(&a);
    assert_row_major(
        seed,
        &pat,
        3,
        &[(sl[0], m[0]), (sl[1], rest[0]), (sl[2], m[0])],
    );
}

/// CR 702.111b: two menace attackers each get their two blockers, however
/// the ids interleave.
#[test]
fn two_menace_attackers_each_get_their_blockers_in_any_order() {
    let pat = [1u16];
    let (seed, m, _) = found(&pat, 4, |m, _| m.len() >= 2);
    let (_, _, a) = to_blocks(seed, &pat, 4).unwrap_or_else(|| panic!("no replay"));
    let sl = common_slots(&a);
    let (r1, r2) = (m[0], m[1]);
    assert_row_major(
        seed,
        &pat,
        4,
        &[(sl[0], r1), (sl[1], r2), (sl[2], r1), (sl[3], r2)],
    );
}

/// An id the decision does not list is refused naming it, and the session
/// is unchanged.
#[test]
fn an_unlisted_block_id_is_still_refused_naming_it() {
    let pat = [1u16, 2, 2];
    let (seed, _, _) = found(&pat, 3, |m, r| !m.is_empty() && !r.is_empty());
    let (mut s, seat, a) = to_blocks(seed, &pat, 3).unwrap_or_else(|| panic!("no replay"));
    let sl = common_slots(&a);
    let r = rows(&a)[0];
    let bad = a.options.iter().map(|o| o.id).max().unwrap_or(0) + 100;
    let before = s.answers().len();
    let res = s.answer(
        seat,
        &Answer {
            tag: a.tag,
            ids: vec![id_of(&a, sl[1], r), bad, id_of(&a, sl[0], r)],
        },
    );
    assert_eq!(res, Err(Refusal::NotListed { id: bad }));
    assert_eq!(s.answers().len(), before);
}
