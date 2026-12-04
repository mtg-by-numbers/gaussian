//! Token making from card text, proved on real cards (w7-token, CR 111,
//! 701.7): each card is chosen by its shape (never by name), lowered,
//! compiled with its token faces (`gx-compile::tokens`), linked into the
//! program (`gx-bench::real::tokens`), cast and resolved through the engine
//! under the armed checking allocator (zero allocations). Prints counts
//! only. Skips, saying so, when the release is absent.
//!
//! - a spell that creates two creature tokens: two new objects in two slots
//!   (CR 111.1, 701.7a), owned and controlled by the caster (111.2), each
//!   with the recipe's characteristics (111.3) and summoning sick (302.6);
//! - a token that leaves the battlefield ceases to exist at the next check
//!   (CR 111.7, 704.5d);
//! - a spell that creates X tokens creates as many as the X announced
//!   (CR 107.3, 601.2b).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::{Row, keyword_bit, types};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, PlayerRef};
use gx_front::ir::tokens::{CreateTokens, TokenFace};
use gx_front::ir::value::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl World {
    /// Four seats, each library 40 cards cycling the program's card ids
    /// (token faces are not cards), paid automatically.
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start_with(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
                game::Options { autopay: true },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }
    /// Moves the first card `card` of seat `s`'s library to zone `to`.
    fn put(&mut self, s: u8, card: u16, to: u8) -> Ref {
        self.with(|cx| {
            let r = cx.g.regions();
            let slot = *zone::segment(r.order, r.zones, r.index, zone::library(usize::from(s)))
                .iter()
                .find(|&&x| r.slots[x as usize].card == card)
                .expect("the card is in the library");
            let o = Ref {
                slot,
                incarnation: r.slots[slot as usize].incarnation,
            };
            let b = cx.batch().unwrap();
            let dest = pack_dest(to, Pos::Top);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), dest, Cause::Effect), &[])
                .unwrap()
        })
    }
    /// Two of each land (card ids from 2) onto the battlefield, every seat.
    fn lands(&mut self) {
        for s in 0..4u8 {
            for id in 2..=self.book.len() as u16 {
                for _ in 0..2 {
                    self.put(s, id, zone::battlefield(4));
                }
            }
        }
    }
    /// Steps to the first priority decision that offers to cast card 1;
    /// `setup` runs at the first priority.
    fn until_cast(&mut self, setup: impl FnOnce(&mut Self)) -> (Decision, u16) {
        let mut setup = Some(setup);
        let mut o = self.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let (l, n) = self.list(&d);
            let find = |c: u8| l[..n].iter().position(|&x| class_of(x) == c);
            let at = match d.kind {
                DecisionKind::Mulligan => find(class::KEEP).unwrap_or(0),
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    find(class::DONE).unwrap_or(0)
                }
                DecisionKind::Priority => {
                    if let Some(f) = setup.take() {
                        f(self);
                    }
                    let (l, n) = self.list(&d);
                    let cast = l[..n].iter().position(|&c| {
                        class_of(c) == class::CAST
                            && self.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)]
                                .card
                                == 1
                    });
                    if let Some(i) = cast {
                        return (d, i as u16);
                    }
                    0
                }
                _ => 0,
            };
            o = self.apply(&d, at as u16);
        }
        panic!("the spell is never offered");
    }
    /// Passes every priority until the stack is empty; a choice takes its
    /// first entry, a mana window `DONE`.
    fn settle(&mut self, mut o: Outcome) -> Decision {
        for _ in 0..64 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let stack = self.g.zones[zone::stack(4) as usize].len;
            if d.kind == DecisionKind::Priority && stack == 0 {
                return d;
            }
            let (l, n) = self.list(&d);
            let at = l[..n]
                .iter()
                .position(|&c| class_of(c) == class::DONE)
                .unwrap_or(0);
            o = self.apply(&d, at as u16);
        }
        panic!("the stack never emptied");
    }
    /// Slots on the battlefield holding card `card` (the first 8), and how
    /// many there are; no allocation.
    fn on_battlefield(&self, card: u16) -> ([u16; 8], usize) {
        let bf = zone::battlefield(4);
        let (mut out, mut n) = ([0u16; 8], 0);
        for s in 0..self.g.slots.len() as u16 {
            let x = &self.g.slots[usize::from(s)];
            if x.zone == bf && x.card == card && !zone::bit(&self.g.free, usize::from(s)) {
                if let Some(o) = out.get_mut(n) {
                    *o = s;
                }
                n += 1;
            }
        }
        (out, n)
    }
    /// (power, toughness, colours, types, keywords) of slot `s`.
    fn chars(&mut self, s: u16) -> (i16, i16, u8, u16, u64) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(s);
            let e = chars::get(&v, s).unwrap();
            (
                chars::power(&v, s).unwrap(),
                chars::toughness(&v, s).unwrap(),
                chars::colours(&e),
                chars::types(&e),
                chars::keywords(&e),
            )
        })
    }
}

fn pool() -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

/// The one token-making effect of a spell whose whole body it is, made by
/// its caster, of a creature token with power and toughness above 0.
fn token_spell(l: &Lowered) -> Option<&CreateTokens> {
    let [Ability::Spell(b)] = l.card.abilities.as_slice() else {
        return None;
    };
    let ([Effect::CreateTokens(k)], []) = (b.effects.as_slice(), b.targets.as_slice()) else {
        return None;
    };
    let creature = k.face.types.contains(&CardType::Creature) && k.face.pt.is_some_and(|p| p.1 > 0);
    (k.who == PlayerRef::You && creature && compiled(l).is_some()).then_some(&**k)
}

/// `cards`, then one basic land of each colour (CR 305.6), ids from 2.
fn with_lands<'a>(pool: &'a [Lowered], cards: &[&'a Lowered]) -> Vec<&'a Lowered> {
    let mut v = cards.to_vec();
    for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let land = pool.iter().find(|l| {
            l.card.is(CardType::Land)
                && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                && l.card.subtypes == [name]
                && compiled(l).is_some()
        });
        v.push(land.expect("a basic land of each type"));
    }
    v
}

/// What a face's characteristics should read as.
fn want(f: &TokenFace) -> (i16, i16, u8, u16, u64) {
    let (p, t) = f.pt.unwrap_or((0, 0));
    let mut c = f.colours.iter().fold(0u8, |m, &c| m | 1 << (c as u8));
    if c.count_ones() > 1 {
        c |= 1 << 6;
    }
    let ty = f.types.iter().fold(0u16, |m, &t| m | 1 << (t as u32));
    let kw = f.abilities.iter().fold(0u64, |m, a| match a {
        Ability::Keyword(k) => m | keyword_bit(k.clone()),
        _ => m,
    });
    (p, t, c, ty, kw)
}

/// The card id the program gave the face of card 1's token effect.
fn token_id(w: &World) -> u16 {
    let r = w.book.row(1).expect("card 1");
    let op = r
        .ops
        .iter()
        .find_map(|op| {
            let i = gx_prog::op::Instr::decode(*op).ok()?;
            (i.op == gx_prog::op::Opcode::CreateToken).then_some(i.args[1])
        })
        .expect("a CREATE_TOKEN op");
    match op {
        gx_prog::op::Arg::Imm(id) => id,
        other => panic!("{other:?}"),
    }
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// CR 111.1, 111.2, 111.3, 701.7a, 302.6: two tokens, two slots, the
/// caster's, with the recipe's characteristics, summoning sick; then one
/// leaves the battlefield and ceases to exist (CR 111.7, 704.5d).
#[test]
fn a_spell_makes_two_creature_tokens_that_cease_when_they_leave() {
    const SPELL: &str = "0c8ab7bf-7b6a-4a34-b988-9f3f4d84a9ea";
    let Some(pool) = pool() else {
        println!("real_tokens: SKIP: {}", ogram::ABSENT);
        return;
    };
    let spell = by_id(&pool, SPELL);
    let k = token_spell(spell).expect("pinned two-token spell compiles");
    assert!(
        k.count == Value::Fixed(2) && !spell.card.cost.is_some_and(|c| c.x > 0),
        "pinned two-token spell shape"
    );
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell])).unwrap());
    let id = token_id(&w);
    assert!(usize::from(id) > w.book.len(), "a token face is not a card");
    let armed = gx_alloc::check::arm();
    let (d, at) = w.until_cast(|w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    let caster = d.seat;
    let o = w.apply(&d, at);
    let p = w.settle(o);
    let (made, n) = w.on_battlefield(id);
    assert_eq!(n, 2, "two tokens, two slots (CR 111.1)");
    for &s in &made[..n] {
        let x = w.g.slots[usize::from(s)];
        assert_eq!((x.owner(), x.controller()), (caster, caster), "CR 111.2");
        assert_ne!(x.status & status::SICK, 0, "summoning sick (CR 302.6)");
        assert_eq!(w.chars(s), want(&k.face), "the recipe's characteristics");
    }
    // One leaves the battlefield: it is in a graveyard until the next
    // check, then ceases to exist (CR 111.7, 704.5d).
    let gone = made[0];
    w.with(|cx| {
        let x = cx.g.regions().slots[usize::from(gone)];
        let o = Ref {
            slot: gone,
            incarnation: x.incarnation,
        };
        let b = cx.batch().unwrap();
        let gy = pack_dest(zone::graveyard(usize::from(caster)), Pos::Top);
        cx.emit_with(&Event::zone_move(b, o.to_u32(), gy, Cause::Effect), &[])
            .unwrap();
    });
    let gy = zone::graveyard(usize::from(caster));
    assert_eq!(w.g.slots[usize::from(gone)].zone, gy);
    let o = w.apply(&p, 0);
    let _ = w.settle(o);
    let x = w.g.slots[usize::from(gone)];
    assert!(
        x.zone != gy || zone::bit(&w.g.free, usize::from(gone)),
        "the token ceased to exist"
    );
    assert_eq!(w.on_battlefield(id).1, 1, "the other stays");
    assert_eq!(armed.disarm(), 0);
    println!("real_tokens: two tokens of face {id} proved");
}

/// CR 107.3, 601.2b, 701.7a: a spell that makes X tokens makes as many as
/// the X announced, in one batch.
#[test]
fn a_spell_makes_x_tokens() {
    const SPELL: &str = "25cb5c86-83cd-4a06-b0d1-a0f6fc9158a6";
    let Some(pool) = pool() else {
        println!("real_tokens: SKIP: {}", ogram::ABSENT);
        return;
    };
    let spell = by_id(&pool, SPELL);
    let k = token_spell(spell).expect("pinned X-token spell compiles");
    assert_eq!(k.count, Value::X, "pinned X-token spell shape");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell])).unwrap());
    let id = token_id(&w);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.until_cast(|w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    let xd = match w.apply(&d, at) {
        Outcome::Decision(x) => x,
        o => panic!("{o:?}"),
    };
    assert_eq!(xd.kind, DecisionKind::Choose, "X is announced (CR 601.2b)");
    let (l, n) = w.list(&xd);
    let x = 3u32;
    let i = l[..n]
        .iter()
        .position(|&c| arg_of(c) == x)
        .expect("X = 3 is affordable");
    let o = w.apply(&xd, i as u16);
    let _ = w.settle(o);
    let (made, n) = w.on_battlefield(id);
    assert_eq!(n, x as usize, "X tokens");
    for &s in &made[..n] {
        assert_eq!(w.chars(s), want(&k.face));
    }
    assert_eq!(armed.disarm(), 0);
    println!("real_tokens: X = {x} tokens of face {id} proved");
}

/// A token face is one row per distinct recipe in a program (deduplicated)
/// and named by its subtypes (CR 111.4): two cards making the same token
/// share its card id.
#[test]
fn token_faces_are_deduplicated_per_program() {
    const A: &str = "7df3e379-c217-416e-a1c8-46338608c49e";
    const B: &str = "a2373025-20c1-4416-91f7-e51f68dbd146";
    let Some(pool) = pool() else {
        println!("real_tokens: SKIP: {}", ogram::ABSENT);
        return;
    };
    let cards = [by_id(&pool, A), by_id(&pool, B)];
    let fa = &token_spell(cards[0])
        .expect("pinned token spell A compiles")
        .face;
    let fb = &token_spell(cards[1])
        .expect("pinned token spell B compiles")
        .face;
    assert_eq!(fa, fb, "both pinned spells make the same token");
    let face = fa;
    let book = RealBook::of(&[cards[0], cards[1]]).unwrap();
    assert_eq!(book.len(), 2, "two cards");
    let ids: Vec<u16> = [1u16, 2]
        .iter()
        .map(|&c| {
            book.row(c)
                .unwrap()
                .ops
                .iter()
                .find_map(|op| {
                    let i = gx_prog::op::Instr::decode(*op).ok()?;
                    match (i.op, i.args[1]) {
                        (gx_prog::op::Opcode::CreateToken, gx_prog::op::Arg::Imm(id)) => Some(id),
                        _ => None,
                    }
                })
                .unwrap()
        })
        .collect();
    assert_eq!(ids[0], ids[1], "one face, one card id");
    assert_eq!(ids[0], 3, "the first id past the cards");
    let row = book.row(3).expect("the face's row");
    assert_eq!(row.types & types::CREATURE, types::CREATURE);
    assert!(face.name().ends_with("Token"), "CR 111.4");
}
