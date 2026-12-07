//! A panic in a handler closes its game (audit W5-16, backlog B74). A
//! program that panics once armed makes [`Host::handle`] panic on the next
//! answer. The transition is then half applied (the session is restored
//! only on an `Err`, never on unwind), so the game is not played on: it is
//! removed from the host, a connection's socket is closed and every other
//! connection is told and closed, and every bot thread ends. The tests
//! wait on the server (its socket's end, its change signal), never on a
//! fixed sleep; the one ceiling only turns a hang into a failure.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gx_bench::real::RealBook;
use gx_core::control::DecisionKind;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::lower::Lowered;
use gx_prog::spell;
use gx_server::bot::Policy;
use gx_server::host::{Host, Key};
use gx_server::net::{self, Shared};
use gx_server::session::{N, Session, Setup};
use gx_server::wire;
use gx_view::ce::part::{Face, Part, Program, Static};

/// Only a hang reaches it.
const CEILING: Duration = Duration::from_secs(120);

/// The invented program; every read panics once `armed`.
struct Boom {
    book: RealBook,
    armed: Arc<AtomicBool>,
}

std::thread_local! {
    /// The test's own thread never panics (it joins the bot seat).
    static IMMUNE: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

impl Boom {
    fn check(&self) {
        if self.armed.load(Ordering::SeqCst) && !IMMUNE.with(core::cell::Cell::get) {
            panic!("net_panic: the armed program panics");
        }
    }
}

impl Program for Boom {
    fn face(&self, card: u16, face: u8) -> Face {
        self.check();
        self.book.face(card, face)
    }
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        self.check();
        self.book.subtypes(card, face)
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        self.check();
        self.book.statics(card, face)
    }
    fn layout(&self, card: u16) -> u8 {
        self.book.layout(card)
    }
    fn has_faces(&self) -> bool {
        self.book.has_faces()
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        self.check();
        self.book.part(routine, part)
    }
    fn spell(&self, card: u16, face: u8) -> Option<spell::Spell<'_>> {
        self.check();
        self.book.spell(card, face)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<spell::Spell<'_>> {
        self.check();
        self.book.spell_by_routine(routine)
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<spell::Ability<'_>> {
        self.check();
        self.book.ability(card, face, i)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<spell::Ability<'_>> {
        self.check();
        self.book.ability_by_routine(routine)
    }
    fn has_triggers(&self) -> bool {
        self.book.has_triggers()
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<spell::Trigger<'_>> {
        self.check();
        self.book.trigger(card, face, i)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<spell::Trigger<'_>> {
        self.check();
        self.book.trigger_by_routine(routine)
    }
}

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// Card 1 a land (`{T}`: add one), card 2 a vanilla 2/2 for `{2}`.
fn book() -> RealBook {
    let land = invented(
        "invented-land",
        Card {
            types: vec![CardType::Land],
            abilities: vec![Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddMana(vec![(Mana::B, 1)])],
                    ..Default::default()
                },
            }],
            ..Card::default()
        },
    );
    let bear = invented(
        "invented-creature",
        Card {
            types: vec![CardType::Creature],
            cost: Some(ManaCost {
                generic: 2,
                ..ManaCost::default()
            }),
            pt: Some((2, 2)),
            ..Card::default()
        },
    );
    RealBook::of(&[&land, &bear]).unwrap_or_else(|e| panic!("{e}"))
}

/// A hosted four-seat game over the arming program; its key, the seat the
/// first decision is posed to, and the arming flag.
fn hosted() -> (Arc<Shared<Boom>>, Key, u8, Arc<AtomicBool>) {
    let armed = Arc::new(AtomicBool::new(false));
    let prog = Boom {
        book: book(),
        armed: Arc::clone(&armed),
    };
    let setup = Setup {
        decks: vec![(0..40u16).map(|i| 1 + i % 2).collect(); N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed: 1,
        autopay: false,
        ..Default::default()
    };
    let mut s = Session::new(prog, vec![String::new(); 2], setup).unwrap_or_else(|e| panic!("{e}"));
    // Past the mulligans to a priority decision: answering it lists the
    // next seat's castable spells, which reads the program.
    let mut bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
    let seat = loop {
        let p = s.posed().unwrap_or_else(|| panic!("a decision"));
        let seat = p.decision.answerer;
        if p.decision.kind == DecisionKind::Priority {
            break seat;
        }
        let mut ask = None;
        for q in 0..N as u8 {
            for line in s.take_out(q) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if q == seat && wire::kind(&v) == "decision" {
                    ask = wire::read_ask(&v).ok();
                }
            }
        }
        let ask = ask.unwrap_or_else(|| panic!("seat {seat} was sent its decision"));
        let a = bots[usize::from(seat)].choose(&ask);
        s.answer(seat, &a)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    };
    let mut host = Host::default();
    let tokens: [String; N] = core::array::from_fn(|i| format!("token-{i}"));
    let k = host.add("g1", s, tokens);
    (Shared::new(host), k, seat, armed)
}

fn held(shared: &Shared<Boom>, k: Key) -> bool {
    shared.lock().has(k)
}

/// Waits on the server's change signal until `done` holds under the lock;
/// false only if the ceiling passes first.
fn wait_for(shared: &Shared<Boom>, done: impl Fn(&Host<Boom>) -> bool) -> bool {
    let mut g = shared.lock();
    while !done(&g) {
        let (next, out) = shared
            .changed
            .wait_timeout(g, CEILING)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g = next;
        if out.timed_out() {
            return done(&g);
        }
    }
    true
}

/// Connects seat `seat`; with `ask`, reads to its first decision.
fn connect(
    addr: std::net::SocketAddr,
    seat: u8,
    ask: bool,
) -> (
    TcpStream,
    BufReader<TcpStream>,
    Option<gx_server::wire::Ask>,
) {
    let mut w = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let _ = w.set_read_timeout(Some(CEILING));
    let mut r = BufReader::new(w.try_clone().unwrap_or_else(|e| panic!("{e}")));
    writeln!(w, "{}", wire::hello("g1", seat, &format!("token-{seat}")))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut first = None;
    while ask && first.is_none() {
        let mut line = String::new();
        let n = r.read_line(&mut line).unwrap_or_else(|e| panic!("{e}"));
        assert!(n > 0, "closed before the first decision");
        let v = wire::read(line.trim_end()).unwrap_or_else(|e| panic!("{e}"));
        if wire::kind(&v) == "decision" {
            first = wire::read_ask(&v).ok();
        }
    }
    (w, r, first)
}

/// Reads to the end of the connection; every line seen.
fn read_to_end(r: &mut BufReader<TcpStream>) -> Vec<String> {
    let mut seen = Vec::new();
    loop {
        let mut line = String::new();
        match r.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => seen.push(line),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
            Err(e) => panic!("the connection stayed open: {e}"),
        }
    }
    seen
}

/// A connected seat whose answer makes the handler panic: its connection
/// is closed by the server, the game is closed (a panic mid-transition
/// leaves the session in doubt, so no seat plays on it), a seat of another
/// connection is told and closed too, and the connection threads end.
#[test]
fn a_handler_panic_closes_the_game_and_every_connection() {
    let (shared, k, seat, armed) = hosted();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve(listener, s));
    let other = (seat + 1) % N as u8;
    let (mut w, mut r, ask) = connect(addr, seat, true);
    let (_wo, mut ro, _) = connect(addr, other, false);
    let ask = ask.unwrap_or_else(|| panic!("the seat to answer was posed a decision"));
    assert!(
        wait_for(&shared, |h| h.games.get(&k).is_some_and(|g| g.joined
            [usize::from(seat)]
            && g.joined[usize::from(other)])),
        "both seats joined"
    );
    armed.store(true, Ordering::SeqCst);
    let answer = Policy::fixed().choose(&ask);
    writeln!(w, "{}", wire::answer(&answer)).unwrap_or_else(|e| panic!("{e}"));
    read_to_end(&mut r);
    let told = read_to_end(&mut ro);
    let why = told
        .iter()
        .find(|l| l.contains("game closed"))
        .unwrap_or_else(|| panic!("the other seat is told the game closed: {told:?}"));
    assert!(
        why.contains(&format!("seat {seat} handler panicked"))
            && why.contains("the armed program panics"),
        "the refusal names the seat and the panic's message: {why}"
    );
    assert!(!held(&shared, k), "the game's place is freed");
    assert!(
        wait_for(&shared, |_| shared.conns.load(Ordering::SeqCst) == 0),
        "every connection thread ended"
    );
    armed.store(false, Ordering::SeqCst);
    assert!(
        shared
            .lock()
            .hello(&wire::hello("g1", seat, &format!("token-{seat}")))
            .is_err(),
        "no seat joins a closed game"
    );
}

/// A table of four bots, one of whose answers makes the handler panic: the
/// game is closed and every bot thread ends (none is left parked on a
/// decision posed to a dead seat), and its place is free.
#[test]
fn a_handler_panic_in_a_bot_closes_the_game() {
    let (shared, k, seat, armed) = hosted();
    IMMUNE.with(|c| c.set(true));
    for q in (0..N as u8).filter(|&q| q != seat) {
        net::spawn_bot(&shared, k, q, Policy::fixed());
    }
    armed.store(true, Ordering::SeqCst);
    net::spawn_bot(&shared, k, seat, Policy::fixed());
    assert!(
        wait_for(&shared, |_| shared.bots.load(Ordering::SeqCst) == 0),
        "every bot thread ended"
    );
    armed.store(false, Ordering::SeqCst);
    assert!(!held(&shared, k), "the game's place is freed");
}
