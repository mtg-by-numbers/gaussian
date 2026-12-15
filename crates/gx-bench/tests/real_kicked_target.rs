//! A real kicked-only target spell (CR 702.33g, 601.2c), chosen from the
//! compiled pool by shape, never by name: a spell with one always target and
//! a `kicked_only` target after it, both battlefield objects. In a four-seat
//! game of real cards (armed: zero allocations) its caster is given the mana
//! and a legal object for each target, and casts it twice. Kicked, the cast
//! poses the kick decision and then two target decisions; unkicked, the kick
//! decision and then one, and it returns to priority. Both resolve. Prints
//! counts only. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::casting::Casting;
use gx_front::ir::effect::{Target, TargetKind};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::filter::{CardType, Filter};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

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
    /// Four seats, each library 60 cards cycling the program's card ids,
    /// paid automatically.
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..60).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            gx_core::control::game::start_with(
                cx,
                &gx_core::control::game::Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
                gx_core::control::game::Options { autopay: true },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, Rng>) -> R) -> R {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, Rng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, Rng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, Rng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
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
    /// `n` lands (card ids from `from`, cycling five) onto seat `s`'s
    /// battlefield.
    fn lands(&mut self, s: u8, from: u16, n: usize) {
        for i in 0..n {
            self.put(s, from + (i % 5) as u16, zone::battlefield(4));
        }
    }
    fn stack_len(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }
    /// The entry this harness answers a decision with: keep a hand, declare
    /// no attacker or blocker, `DONE` in a mana window, else the first.
    fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        let find = |c: u8| l[..n].iter().position(|&x| class_of(x) == c);
        let at = match d.kind {
            DecisionKind::Mulligan => find(class::KEEP),
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => find(class::DONE),
            DecisionKind::Choose => find(class::DONE),
            _ => None,
        };
        at.unwrap_or(0) as u16
    }
    /// Steps to the first priority decision; `setup` runs there.
    fn first_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..200 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no priority");
    }
    /// From `d`, the first priority decision that offers to cast card 1.
    fn until_cast(&mut self, mut d: Decision) -> (Decision, u16) {
        for _ in 0..4000 {
            if d.kind == DecisionKind::Priority {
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
            }
            let at = self.plain(&d);
            d = decision(self.apply(&d, at));
        }
        panic!("the spell is never offered");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn pool() -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn compiled(l: &Lowered) -> Option<gx_compile::layout::Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

/// The card types a target's filter names: one type or any of several.
fn types_of(f: &Filter) -> Option<Vec<CardType>> {
    match f {
        Filter::Type(t) => Some(vec![*t]),
        Filter::AnyOf(v) => v
            .iter()
            .map(|x| match x {
                Filter::Type(t) => Some(*t),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

fn battlefield_object(t: &Target) -> Option<Vec<CardType>> {
    match t.kind {
        TargetKind::Object(zone)
        | TargetKind::KickedOnly(gx_front::ir::effect::TargetBase::Object(zone))
            if zone == gx_front::ir::filter::Zone::Battlefield =>
        {
            types_of(&t.filter)
        }
        _ => None,
    }
}

/// The spell's targets' types when it is a kicker spell of one always
/// target and one kicked-only target after it, both battlefield objects,
/// that compiles with the second marked `kicked_only`.
fn kicked_pair(l: &Lowered) -> Option<[Vec<CardType>; 2]> {
    let kicker = l
        .card
        .abilities
        .iter()
        .any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Kicker(_))));
    // The printed-kicker marker (#5218) follows the spell.
    let abilities: Vec<&Ability> = l
        .card
        .abilities
        .iter()
        .filter(|a| !matches!(a, Ability::Keyword(Keyword::Kicker)))
        .collect();
    let [.., Ability::Spell(b)] = abilities.as_slice() else {
        return None;
    };
    let [first, second] = b.targets.as_slice() else {
        return None;
    };
    if !kicker || matches!(first.kind, TargetKind::KickedOnly(_)) {
        return None;
    }
    if !matches!(second.kind, TargetKind::KickedOnly(_)) {
        return None;
    }
    let row = compiled(l)?;
    let marked: Vec<bool> = row.targets.iter().map(|t| t.kicked_only).collect();
    (marked == [false, true] && row.x == 0).then_some(())?;
    Some([battlefield_object(first)?, battlefield_object(second)?])
}

/// The simplest permanent of the pool with one of `types`: one type, no
/// triggered or activated ability, fewest abilities, compiles.
fn vanilla<'a>(pool: &'a [Lowered], types: &[CardType]) -> Option<&'a Lowered> {
    pool.iter()
        .filter(|l| {
            l.card.types.len() == 1
                && types.contains(&l.card.types[0])
                && l.card
                    .abilities
                    .iter()
                    .all(|a| !matches!(a, Ability::Triggered { .. } | Ability::Activated { .. }))
                && compiled(l).is_some()
        })
        .min_by_key(|l| (l.card.abilities.len(), l.oracle_id.clone()))
}

/// The five basic lands (CR 305.6), in the book after the other cards.
fn basics(pool: &[Lowered]) -> Vec<&Lowered> {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .iter()
        .map(|name| {
            pool.iter()
                .find(|l| {
                    l.card.is(CardType::Land)
                        && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                        && l.card.subtypes == [*name]
                        && compiled(l).is_some()
                })
                .expect("a basic land of each type")
        })
        .collect()
}

impl World {
    /// Casts card 1 (kick answered `kick`) with card 2 and 3 on the
    /// battlefield as its targets' objects; first candidate for each target.
    /// The target decisions posed after the kick decision, and the stack
    /// size once the cast is done.
    fn cast(&mut self, kick: u32) -> (u32, u32) {
        let d = self.first_priority();
        for s in 0..4u8 {
            self.lands(s, 4, 10);
            self.put(s, 1, zone::hand(usize::from(s)));
        }
        self.put(0, 2, zone::battlefield(4));
        self.put(0, 3, zone::battlefield(4));
        let (d, at) = self.until_cast(d);
        let mut d = decision(self.apply(&d, at));
        assert_eq!(d.kind, DecisionKind::Choose, "the kick is asked first");
        let (l, n) = self.list(&d);
        let at = l[..n]
            .iter()
            .position(|&c| class_of(c) == class::CHOOSE && arg_of(c) == kick)
            .expect("the kick answer is offered");
        d = decision(self.apply(&d, at as u16));
        let mut targets = 0;
        while d.kind == DecisionKind::Choose {
            targets += 1;
            assert!(targets <= 2, "no more than two targets");
            d = decision(self.apply(&d, 0));
        }
        assert_eq!(d.kind, DecisionKind::Priority, "601.2i: the cast is done");
        let on_stack = self.stack_len();
        for _ in 0..64 {
            if self.stack_len() == 0 {
                break;
            }
            let at = self.plain(&d);
            d = decision(self.apply(&d, at));
        }
        assert_eq!(self.stack_len(), 0, "the spell resolved");
        (targets, on_stack)
    }
}

/// CR 702.33g, 601.2c: a kicked cast chooses both targets, an unkicked one
/// only the always target; each resolves.
#[test]
fn a_kicked_only_target_is_chosen_only_when_kicked() {
    let Some(pool) = pool() else {
        println!("real_kicked_target: SKIP: {}", ogram::ABSENT);
        return;
    };
    let (spell, types) = pool
        .iter()
        .find_map(|l| kicked_pair(l).map(|t| (l, t)))
        .expect("a compiled kicker spell with a kicked-only target after an always target");
    let a = vanilla(&pool, &types[0]).expect("a permanent for the always target");
    let c = vanilla(&pool, &types[1]).expect("a permanent for the kicked-only target");
    let mut cards = vec![spell, a, c];
    cards.extend(basics(&pool));
    let mut seen = [(0, 0); 2];
    for kick in [1u32, 0] {
        let mut w = World::new(RealBook::of(&cards).unwrap());
        let armed = gx_alloc::check::arm();
        let r = w.cast(kick);
        assert_eq!(armed.disarm(), 0);
        seen[usize::from(kick == 0)] = r;
    }
    assert_eq!(seen[0], (2, 1), "kicked: two targets");
    assert_eq!(seen[1], (1, 1), "unkicked: one target");
    println!(
        "real_kicked_target: kicked cast chose {} targets, unkicked {}",
        seen[0].0, seen[1].0
    );
}
