//! Auras and Equipment from card text, played on real cards (w7-attached):
//! each card is chosen by its shape from the compiled pool (never by name),
//! compiled into the real-card program (`RealBook`, which serves the face
//! bytes: attachment kind, enchant restriction, protection, landwalk) and
//! played through the engine under the armed checking allocator (zero
//! allocations). Prints counts only. Skips, saying so, when the release is
//! absent.
//!
//! - an Aura (enchant creature, a pump on the enchanted creature) is cast
//!   with its target and resolves attached to it (CR 303.4f, 608.3c); a
//!   land, a non-creature permanent, is not offered (303.4a); the host's
//!   power and toughness rise (303.4m, 613.4c); the host leaves and the Aura
//!   goes to its owner's graveyard in the next state-based pass (704.5m);
//! - an Equipment is cast and enters unattached, is equipped at sorcery
//!   speed for its cost (702.6a), the bonus applies; equipping a second
//!   creature moves it and the first loses the bonus (301.5f); the host
//!   leaves and the Equipment stays, unattached (704.5n);
//! - a control Aura cast on an opponent's creature gives its caster control
//!   in layer 2 (613.1b); when the Aura leaves, control returns (611.3a);
//! - a protection creature is not a target of an Aura of that colour
//!   (702.16b, 702.16c), and an Aura of that colour attached to it by an
//!   effect is an illegal attachment (704.5m). No pool card in the compiled
//!   pool grants protection from a colour, so the second half attaches with
//!   an `Attach` event (CR 701.3a) to a creature that already has it, the
//!   stub for "gains protection".
//!
//! The host leaving is a move to its owner's graveyard by an effect (no
//! pool removal spell is needed for the rule under test).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::{Row, types};
use gx_compile::mech::attach;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::Action;
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::filter::CardType;
use gx_front::ir::keyword::Keyword;
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Object codes in a target `Choose` list start here (seats below).
const SLOT_BASE: u32 = legal::operand::OBJECT_BASE;
/// Copies of each basic land each seat puts onto the battlefield.
const LANDS: usize = 3;

/// A legal list, held without allocating (the allocator is armed).
#[derive(Clone, Copy)]
struct List {
    c: [u32; 256],
    n: usize,
}

impl core::ops::Deref for List {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        &self.c[..self.n]
    }
}

/// The source slot of a cast or activation code.
fn source(code: u32) -> u16 {
    match legal::operand::decode(code) {
        Action::Cast { slot, .. } | Action::Activate { slot, .. } => slot,
        _ => u16::MAX,
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    /// The first basic land's card id (five follow, WUBRG).
    land: u16,
}

impl World {
    /// Four seats, each library cycling the program's card ids, paid
    /// automatically (05 "Automatic payment").
    fn new(book: RealBook, land: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            land,
        };
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..90).map(|i| 1 + (i % ids)).collect();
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
    /// The posing frame's legal list.
    fn list(&mut self, d: &Decision) -> List {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        List {
            c: out,
            n: n.min(256).min(usize::from(d.count)),
        }
    }
    /// The live reference of `slot`.
    fn obj(&self, slot: u16) -> Ref {
        Ref {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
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
    /// [`LANDS`] of each basic land onto the battlefield, every seat.
    fn lands(&mut self) {
        for s in 0..4u8 {
            for id in self.land..self.land + 5 {
                for _ in 0..LANDS {
                    self.put(s, id, zone::battlefield(4));
                }
            }
        }
    }
    /// Moves `o` to its owner's graveyard by an effect.
    fn bury(&mut self, o: Ref) {
        let gy = zone::graveyard(usize::from(self.g.slots[usize::from(o.slot)].owner()));
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    /// Attaches `a` to `host` by an effect (CR 701.3a).
    fn attach(&mut self, a: Ref, host: Ref) {
        self.with(|cx| {
            let ev = Event::new(EventKind::Attach, 0)
                .with_a(a.to_u32())
                .with_b(host.to_u32());
            cx.emit(&ev).unwrap();
        });
    }
    /// Passes priority once (the next seat's priority runs the
    /// state-based checks, CR 704.3).
    fn pass(&mut self) {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision")
        };
        assert_eq!(d.kind, DecisionKind::Priority);
        self.apply(&d, 0);
    }
    /// Power, toughness and controller of `o` after the layer walk.
    fn chars(&mut self, o: Ref) -> (i16, i16, u8) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(o.slot);
            (
                chars::power(&v, s).unwrap(),
                chars::toughness(&v, s).unwrap(),
                chars::get(&v, s).unwrap().controller(),
            )
        })
    }
    fn zone_of(&self, o: Ref) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }
    fn attached(&self, o: Ref) -> u32 {
        self.g.slots[usize::from(o.slot)].attached
    }
    /// Steps from the current state to the first priority decision listing
    /// a `class` action; every seat keeps its hand and declares no attack
    /// or block. `setup` runs once, at the first priority. For an
    /// activation the active seat taps its lands first (CR 605.3a).
    fn until(&mut self, class: u8, setup: impl FnOnce(&mut Self)) -> (Decision, List) {
        let mut setup = Some(setup);
        let mut o = self.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let l = self.list(&d);
            let find = |c: u8| l.iter().position(|&x| class_of(x) == c);
            let at = match d.kind {
                DecisionKind::Mulligan => find(class::KEEP).unwrap_or(0),
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    find(class::DONE).unwrap_or(0)
                }
                DecisionKind::Priority => {
                    if let Some(f) = setup.take() {
                        f(self);
                    }
                    let l = self.list(&d);
                    if l.iter().any(|&c| class_of(c) == class) {
                        return (d, l);
                    }
                    let active = self.g.header.seat_fields[2];
                    let tap = l.iter().position(|&c| class_of(c) == class::MANA);
                    match tap {
                        Some(i) if class == class::ACTIVATE && d.seat == active => i,
                        _ => 0,
                    }
                }
                _ => 0,
            };
            o = self.apply(&d, at as u16);
        }
        panic!("no action of class {class:#x} offered");
    }
    /// Answers `d` with `i`, then passes every priority until the stack is
    /// empty; answers a mana window with `DONE` (the pool pays).
    fn resolve(&mut self, d: &Decision, i: u16) {
        let mut o = self.apply(d, i);
        for _ in 0..64 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let l = self.list(&d);
            let stack = self.g.zones[zone::stack(4) as usize].len;
            if d.kind == DecisionKind::Priority && stack == 0 {
                return;
            }
            let at = l
                .iter()
                .position(|&c| class_of(c) == class::DONE)
                .unwrap_or(0);
            o = self.apply(&d, at as u16);
        }
        panic!("the stack never emptied");
    }
    /// The entry of `l` whose class is `c` and whose source is card `card`.
    fn action(&self, l: &[u32], c: u8, card: u16) -> Option<u16> {
        l.iter()
            .position(|&x| {
                class_of(x) == c
                    && self
                        .g
                        .slots
                        .get(usize::from(source(x)))
                        .is_some_and(|s| s.card == card)
            })
            .map(|i| i as u16)
    }
    /// The object slots a target `Choose` list offers.
    fn offered(&mut self, d: &Decision) -> List {
        let l = self.list(d);
        let mut out = List { c: [0; 256], n: 0 };
        for &c in l.iter().filter(|&&c| arg_of(c) >= SLOT_BASE) {
            out.c[out.n] = arg_of(c) - SLOT_BASE;
            out.n += 1;
        }
        out
    }
    /// Answers a target `Choose` with the object in `slot`, then resolves.
    fn target(&mut self, d: &Decision, slot: u16) {
        let at = self
            .list(d)
            .iter()
            .position(|&c| arg_of(c) == SLOT_BASE + u32::from(slot))
            .expect("the object is offered");
        self.resolve(d, at as u16);
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// The lowered pool, or None (the release is absent).
fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_attached: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

/// `cards`, then one basic land of each colour (CR 305.6); returns the
/// program and the first land's id.
fn book<'a>(pool: &'a [Lowered], cards: &[&'a Lowered]) -> (RealBook, u16) {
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
    let land = cards.len() as u16 + 1;
    (RealBook::of(&v).expect("the cards compile"), land)
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// The pinned creature with no abilities, toughness 2 or more, one card type.
fn vanilla(pool: &[Lowered]) -> &Lowered {
    const ID: &str = "03ce2235-50d9-4f67-b588-166b9b37c664";
    let l = by_id(pool, ID);
    assert!(
        l.card.is(CardType::Creature)
            && l.card.types.len() == 1
            && l.card.abilities.is_empty()
            && l.card.pt.is_some_and(|p| p.1 >= 2)
            && compiled(l).is_some_and(|r| r.mana_value <= 3),
        "pinned vanilla creature {ID} compiles"
    );
    l
}

/// The fixed pump of an "attached" static, if that is all it is.
fn pump(s: &StaticAbility) -> Option<(i16, i16)> {
    match (&s.scope, s.changes.as_slice()) {
        (
            Scope::Attached,
            [
                Change::Pump {
                    power: Amount::Fixed(p),
                    toughness: Amount::Fixed(t),
                },
            ],
        ) if *p >= 0 && *t >= 0 && p + t > 0 => Some((*p, *t)),
        _ => None,
    }
}

/// A pinned Aura whose abilities are enchant creature and one static that
/// `st` accepts, mono-coloured `colour` (any when None), mana value at most 4.
fn aura<'a>(
    pool: &'a [Lowered],
    id: &str,
    colour: Option<u8>,
    st: impl Fn(&StaticAbility) -> bool,
) -> &'a Lowered {
    let l = by_id(pool, id);
    let shape = matches!(l.card.abilities.as_slice(),
        [Ability::Keyword(Keyword::Enchant(_)), Ability::Static(s)]
        | [Ability::Static(s), Ability::Keyword(Keyword::Enchant(_))] if st(s));
    assert!(
        shape
            && compiled(l).is_some_and(|r| {
                r.mech.attach == attach::AURA
                    && r.mech.enchant == types::CREATURE
                    && r.mana_value <= 4
                    && r.colours.count_ones() == 1
                    && colour.is_none_or(|c| r.colours == c)
            }),
        "pinned Aura {id} compiles with expected shape"
    );
    l
}

/// The pinned Equipment whose abilities are equip and one pump on the
/// equipped creature, castable and equipped twice from fifteen lands.
fn equipment(pool: &[Lowered]) -> (&Lowered, (i16, i16)) {
    const ID: &str = "07fdc0b0-7131-411d-b0a8-f667165a64b8";
    let l = by_id(pool, ID);
    let (s, cost) = match l.card.abilities.as_slice() {
        [Ability::Static(s), Ability::Keyword(Keyword::Equip(m))]
        | [Ability::Keyword(Keyword::Equip(m)), Ability::Static(s)] => (s, m),
        _ => panic!("pinned Equipment {ID} shape"),
    };
    let pt = pump(s).expect("pump");
    let r = compiled(l).expect("pinned Equipment compiles");
    let equip = cost.generic;
    assert!(
        r.mech.attach == attach::EQUIPMENT
            && r.mana_value <= 4
            && equip <= 4
            && u32::from(r.mana_value) + 2 * u32::from(equip) <= 10,
        "pinned Equipment {ID} cost and attach"
    );
    (l, pt)
}

/// CR 303.4a, 303.4m, 303.4f, 608.3c, 704.5m: a real pump Aura.
#[test]
fn a_real_aura_resolves_attached_pumps_its_host_and_dies_with_it() {
    const AURA: &str = "090d88a9-7f2d-4bd1-a30a-7c48d05068be";
    let Some(pool) = pool() else { return };
    let a = aura(&pool, AURA, None, |s| pump(s).is_some());
    let Some(Ability::Static(s)) = a
        .card
        .abilities
        .iter()
        .find(|x| matches!(x, Ability::Static(_)))
    else {
        unreachable!()
    };
    let (dp, dt) = pump(s).unwrap();
    let bear = vanilla(&pool);
    // Ids: 1 Aura, 2 creature, lands from 3.
    let (b, land) = book(&pool, &[a, bear]);
    assert!(!b.has_landwalk());
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut hosts = [Ref::NONE; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            hosts[usize::from(s)] = w.put(s, 2, zone::battlefield(4));
        }
    });
    let caster = d.seat;
    let at = w.action(&l, class::CAST, 1).expect("the Aura is castable");
    let aura_slot = source(l[usize::from(at)]);
    let t = decision(w.apply(&d, at));
    assert_eq!(t.kind, DecisionKind::Choose);
    let offered = w.offered(&t);
    assert!(!offered.is_empty());
    for &s in offered.iter() {
        let card = w.g.slots[s as usize].card;
        assert_eq!(
            card, 2,
            "303.4a: only creatures are offered, not slot {s} (card {card})"
        );
    }
    let host = hosts[usize::from(caster)];
    let before = w.chars(host);
    w.target(&t, host.slot);
    let me = w.obj(aura_slot);
    assert_eq!(w.zone_of(me), zone::battlefield(4), "608.3c: it enters");
    assert_eq!(
        w.attached(me),
        host.to_u32(),
        "303.4f: attached to its target"
    );
    let after = w.chars(host);
    assert_eq!(
        (after.0, after.1),
        (before.0 + dp, before.1 + dt),
        "303.4m, 613.4c"
    );
    w.bury(host);
    w.pass();
    assert_eq!(
        w.zone_of(me),
        zone::graveyard(usize::from(caster)),
        "704.5m: to its owner's graveyard"
    );
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: aura +{dp}/+{dt} cast, attached, buried with its host");
}

/// CR 702.6a, 301.5f, 704.5n: a real Equipment.
#[test]
fn a_real_equipment_is_equipped_moves_and_stays_when_its_host_leaves() {
    let Some(pool) = pool() else { return };
    let (e, (dp, dt)) = equipment(&pool);
    let bear = vanilla(&pool);
    // Ids: 1 Equipment, 2 creature, lands from 3.
    let (b, land) = book(&pool, &[e, bear]);
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut mine = [[Ref::NONE; 2]; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            for m in &mut mine[usize::from(s)] {
                *m = w.put(s, 2, zone::battlefield(4));
            }
        }
    });
    let seat = usize::from(d.seat);
    let at = w
        .action(&l, class::CAST, 1)
        .expect("the Equipment is castable");
    let eq_slot = source(l[usize::from(at)]);
    w.resolve(&d, at);
    let eq = w.obj(eq_slot);
    assert_eq!(w.zone_of(eq), zone::battlefield(4));
    assert_eq!(w.attached(eq), Ref::NONE.to_u32(), "it enters unattached");
    let [one, two] = mine[seat];
    let base = w.chars(one);
    for (host, other) in [(one, two), (two, one)] {
        let (d, l) = w.until(class::ACTIVATE, |_| {});
        assert_eq!(
            usize::from(d.seat),
            seat,
            "602.5d: its controller, sorcery speed"
        );
        let at = w.action(&l, class::ACTIVATE, 1).expect("equip is offered");
        let t = decision(w.apply(&d, at));
        assert_eq!(t.kind, DecisionKind::Choose);
        w.target(&t, host.slot);
        assert_eq!(w.attached(eq), host.to_u32(), "702.6a: attached");
        let (p, q, _) = w.chars(host);
        assert_eq!((p, q), (base.0 + dp, base.1 + dt), "301.5f: the bonus");
        let (p, q, _) = w.chars(other);
        assert_eq!((p, q), (base.0, base.1), "301.5f: the other has none");
    }
    w.bury(two);
    w.pass();
    assert_eq!(w.zone_of(eq), zone::battlefield(4), "704.5n: it stays");
    assert_eq!(w.attached(eq), Ref::NONE.to_u32(), "704.5n: unattached");
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: equipment +{dp}/+{dt} cast, equipped twice, left unattached");
}

/// CR 613.1b, 611.3a: a real control Aura.
#[test]
fn a_real_control_aura_takes_its_host_and_gives_it_back() {
    const CTRL_AURA: &str = "cd0d7141-46d2-4aa3-bc77-6b3b4513803e";
    let Some(pool) = pool() else { return };
    let a = aura(&pool, CTRL_AURA, None, |s| {
        s.scope == Scope::Attached && s.changes == [Change::Control]
    });
    let bear = vanilla(&pool);
    let (b, land) = book(&pool, &[a, bear]);
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut hosts = [Ref::NONE; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            hosts[usize::from(s)] = w.put(s, 2, zone::battlefield(4));
        }
    });
    let caster = d.seat;
    let foe = (caster + 1) % 4;
    let at = w.action(&l, class::CAST, 1).expect("the Aura is castable");
    let aura_slot = source(l[usize::from(at)]);
    let t = decision(w.apply(&d, at));
    let host = hosts[usize::from(foe)];
    assert_eq!(w.chars(host).2, foe);
    w.target(&t, host.slot);
    let me = w.obj(aura_slot);
    assert_eq!(w.attached(me), host.to_u32());
    assert_eq!(w.chars(host).2, caster, "613.1b: its caster controls it");
    w.bury(me);
    w.pass();
    assert_eq!(w.chars(host).2, foe, "611.3a: control returns");
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: control aura took and returned its host");
}

/// CR 702.16b, 702.16c, 704.5m: protection from a colour against an Aura
/// of that colour.
#[test]
fn a_real_protection_creature_cannot_be_enchanted_by_its_colour() {
    const PROT: &str = "01d70534-7c26-4a54-9eca-d0ebbefc2159";
    const AURA: &str = "090d88a9-7f2d-4bd1-a30a-7c48d05068be";
    let Some(pool) = pool() else { return };
    let prot = by_id(&pool, PROT);
    let [Ability::Keyword(Keyword::Protection(m))] = prot.card.abilities.as_slice() else {
        panic!("pinned protection creature {PROT} shape");
    };
    assert!(
        prot.card.is(CardType::Creature) && m.count_ones() == 1 && compiled(prot).is_some(),
        "pinned protection creature {PROT} compiles"
    );
    let a = aura(&pool, AURA, Some(*m), |s| pump(s).is_some());
    let bear = vanilla(&pool);
    // Ids: 1 Aura, 2 creature, 3 protection creature, lands from 4.
    let (b, land) = book(&pool, &[a, bear, prot]);
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut guards = [Ref::NONE; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            w.put(s, 2, zone::battlefield(4));
            guards[usize::from(s)] = w.put(s, 3, zone::battlefield(4));
        }
    });
    let at = w.action(&l, class::CAST, 1).expect("the Aura is castable");
    let aura_slot = source(l[usize::from(at)]);
    let t = decision(w.apply(&d, at));
    let offered = w.offered(&t);
    assert!(offered.iter().any(|&s| w.g.slots[s as usize].card == 2));
    assert!(
        !offered.iter().any(|&s| w.g.slots[s as usize].card == 3),
        "702.16b: a protection creature is no target of its colour"
    );
    // Cast it on a plain creature, then move it to the protection
    // creature by an effect: an illegal attachment (stub for a grant).
    let plain = offered[0] as u16;
    w.target(&t, plain);
    let me = w.obj(aura_slot);
    assert_eq!(w.zone_of(me), zone::battlefield(4));
    let guard = guards[usize::from(d.seat)];
    w.attach(me, guard);
    w.pass();
    assert_eq!(
        w.zone_of(me),
        zone::graveyard(usize::from(d.seat)),
        "702.16c, 704.5m: an illegal host"
    );
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: protection refused the Aura as a target and as a host");
}

/// The Commander games (`gx_bench::real_cmdr`) take the "Aura or
/// Equipment" family round-robin like any other: per seed, the attachment
/// cards in the decks, how many were cast, how many equip activations went
/// on the stack and how many `Attach` events the journal window holds
/// (CR 303.4f, 701.3a, 702.6a). Every game still ends with a winner and no
/// allocation (asserted by `tests/real_commander.rs`; counted here).
fn commander_games(seeds: std::ops::RangeInclusive<u64>) {
    const FAMILY: &str = "Aura or Equipment";
    for seed in seeds {
        let Some(r) = gx_bench::transition::n4::real_cmdr_play(seed, 240).expect("the game runs")
        else {
            println!("real_attached: SKIP: {}", ogram::ABSENT);
            return;
        };
        let ids = (1..=r.families.len()).filter(|&i| r.families[i - 1] == FAMILY);
        let (mut auras, mut equipment, mut cast, mut equips) = (0, 0, 0, 0);
        for id in ids {
            let kind = r.real.book.row(id as u16).map_or(0, |x| x.mech.attach);
            if kind == attach::AURA {
                auras += 1;
            } else {
                equipment += 1;
            }
            cast += r.reach.counts.cast[id];
            equips += r.reach.counts.activated[id];
        }
        let ring = &r.reach.ring;
        let attaches = (ring.oldest()..ring.len())
            .filter_map(|i| ring.event(i))
            .filter(|e| e.kind & 0x7f == EventKind::Attach as u8)
            .count();
        assert_eq!(r.stats.allocs, 0, "seed {seed}");
        assert!(r.stats.over && r.stats.winners != 0, "seed {seed}");
        println!(
            "real_attached: commander seed {seed} auras={auras} equipment={equipment} cast={cast} equip_activations={equips} attach_events={attaches} journal_from={}",
            ring.oldest()
        );
    }
}

/// The eight seeds in four tests of two (Bazel runs them as two targets).
#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_1_2_shard_a() {
    commander_games(1..=2);
}

#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_3_4_shard_a() {
    commander_games(3..=4);
}

#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_5_6_shard_b() {
    commander_games(5..=6);
}

#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_7_8_shard_b() {
    commander_games(7..=8);
}
