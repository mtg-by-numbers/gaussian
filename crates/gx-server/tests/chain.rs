//! Several answers of one seat as one transaction (D16; W6-12): a
//! declaration's ids and its closing `done` go through
//! `Session::answer_chain` once: all apply or none, the record is appended
//! once with every row, and a later group is sent only while the engine
//! still asks for it. Skips, saying so, when the card release is absent.

gx_alloc::install!();

use std::sync::{Arc, Mutex};

use gx_core::control::DecisionKind;
use gx_core::legal::{class, class_of};
use gx_server::bot::Policy;
use gx_server::posed::Posed;
use gx_server::record::{Row, Sink};
use gx_server::session::{N, Refusal, Session};
use gx_server::wire;

#[derive(Clone, Default)]
struct Mem(Arc<Mutex<Vec<Vec<Row>>>>);

impl Sink for Mem {
    fn append(&mut self, rows: &[Row], _: Option<u8>) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .push(rows.to_vec());
        Ok(())
    }
}

/// Plays random bots until a declaration of attackers lists an attack.
fn to_attack<P: gx_view::ce::part::Program>(s: &mut Session<P>, seed: u64) -> Option<Posed> {
    let mut bots: [Policy; N] = core::array::from_fn(|i| Policy::random(seed, i as u8));
    for _ in 0..4000 {
        let p = s.posed()?.clone();
        // More attacks than defenders: two creatures can attack, so the
        // declaration stays open after one of them.
        let attacks = p
            .codes
            .iter()
            .filter(|&&c| class_of(c) == class::ATTACK)
            .count();
        let attack = attacks >= N;
        if p.decision.kind == DecisionKind::DeclareAttackers && attack {
            return Some(p);
        }
        let seat = p.decision.answerer;
        let mut ask = None;
        for q in 0..N as u8 {
            for line in s.take_out(q) {
                let v = wire::read(&line).ok()?;
                if q == seat && wire::kind(&v) == "decision" {
                    ask = wire::read_ask(&v).ok();
                }
            }
        }
        let ask = match ask {
            Some(a) => a,
            None => s
                .resync(seat)
                .iter()
                .filter_map(|l| wire::read(l).ok())
                .find(|v| wire::kind(v) == "decision")
                .and_then(|v| wire::read_ask(&v).ok())?,
        };
        let a = bots[usize::from(seat)].choose(&ask);
        s.answer(seat, &a).ok()?;
    }
    None
}

/// D16: a declaration's attack and its `done` are one transaction: a bad
/// id after the `done` restores the session to before the attack (hash,
/// entries, posed decision; nothing sent, nothing recorded); the good chain
/// applies both groups with one append of both rows; a later group the
/// engine no longer asks for is not sent and is not an error.
#[test]
fn a_declaration_and_its_close_are_one_transaction() {
    let Some(r) = gx_server::real::program().unwrap_or_else(|e| panic!("{e}")) else {
        println!("chain: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut found = None;
    for seed in 1..200u64 {
        let setup = gx_server::real::setup(r, seed, true);
        let mut s = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
        if let Some(p) = to_attack(&mut s, seed) {
            found = Some((s, p));
            break;
        }
    }
    let (mut s, p) = found.unwrap_or_else(|| panic!("no game reached an attack"));
    let mem = Mem::default();
    s.set_sink(Box::new(mem.clone()));
    for q in 0..N as u8 {
        s.take_out(q);
    }
    let seat = p.decision.answerer;
    let attack = p
        .codes
        .iter()
        .copied()
        .find(|&c| class_of(c) == class::ATTACK);
    let done = p
        .codes
        .iter()
        .copied()
        .find(|&c| class_of(c) == class::DONE);
    let (Some(attack), Some(done)) = (attack, done) else {
        panic!("a declaration lists an attack and done: {:?}", p.codes)
    };
    let before = (s.chain(), s.entries(), s.posed().map(|x| x.decision.tag));

    let bad = s.answer_chain(seat, p.decision.tag, &[vec![attack], vec![done, u32::MAX]]);
    assert!(
        matches!(
            bad,
            Err(Refusal::NotListed { .. } | Refusal::NotYours { .. } | Refusal::Over)
        ),
        "{bad:?}"
    );
    assert_eq!(
        (s.chain(), s.entries(), s.posed().map(|x| x.decision.tag)),
        before,
        "all or none"
    );
    assert!((0..N as u8).all(|q| s.waiting(q) == 0), "nothing was sent");
    assert!(
        mem.0.lock().map(|v| v.is_empty()).unwrap_or(false),
        "nothing was recorded"
    );

    let n = s
        .answer_chain(
            seat,
            p.decision.tag,
            &[vec![attack], vec![done], vec![done]],
        )
        .unwrap_or_else(|e| panic!("{}", e.reason()));
    assert_eq!(
        n, 2,
        "the third group is not asked for once the declaration closed"
    );
    let appends = mem.0.lock().map(|v| v.clone()).unwrap_or_default();
    assert_eq!(appends.len(), 1, "one append for the whole chain");
    let rows: Vec<_> = appends.concat().iter().map(|r| r.entry).collect();
    assert_eq!(rows, s.entries().get(before.1.len()..).unwrap_or_default());
    assert_eq!(rows.len(), 2);
}
