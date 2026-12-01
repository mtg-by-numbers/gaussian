//! Static scopes that need a program filter, proved on real cards (w7-filters,
//! CR 611.3a, 613.6): each card is chosen by its shape (never by name),
//! lowered, compiled with the program's one subtype table and read through
//! the layer walk under the armed checking allocator (zero allocations).
//! Prints counts only. Skips, saying so, when the release is absent.
//!
//! - a subtype lord (CR 205.3): a creature with the subtype is pumped, one
//!   without it is not;
//! - a colour anthem (CR 105.2): a creature of the colour is pumped, one of
//!   another is not.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::Row;
use gx_compile::statics::Op;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_front::ir::ability::Ability;
use gx_front::ir::filter::{CardType, Filter, ObjSet, Zone};
use gx_front::ir::statics::Scope as IrScope;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::Event;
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    next: u16,
}

impl W {
    /// A four-seat game at its first priority decision; every library
    /// cycles the program's card ids.
    fn new(book: RealBook) -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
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
    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }
    /// Puts card `card` onto the battlefield under `owner`, not summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> Ref {
        let slot = self.next;
        self.next += 1;
        let r = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }
    /// Power, toughness and keywords of `o` after the layer walk.
    fn chars(&mut self, o: Ref) -> (i16, i16, u64) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(o.slot);
            (
                chars::power(&v, s).unwrap(),
                chars::toughness(&v, s).unwrap(),
                chars::get(&v, s).map_or(0, |e| chars::keywords(&e)),
            )
        })
    }
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

/// The lowered pool and the release directory, or None (absent).
fn pool() -> Option<(std::path::PathBuf, Vec<Lowered>)> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached(&rel).expect("the faces decode");
    Some((dir, cards))
}

/// A vanilla creature with positive toughness that passes `keep`.
fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

fn vanilla<'a>(
    pool: &'a [Lowered],
    id: &str,
    keep: impl Fn(&Lowered, &Row) -> bool,
) -> &'a Lowered {
    let l = by_id(pool, id);
    assert!(
        l.card.is(CardType::Creature)
            && l.card.types.len() == 1
            && l.card.abilities.is_empty()
            && l.card.pt.is_some_and(|p| p.0 > 0 && p.1 > 0)
            && compiled(l).is_some_and(|r| keep(l, &r)),
        "pinned vanilla creature {id} compiles"
    );
    l
}

/// What a scope's filter says, when it is only conjuncts of one subtype and
/// one colour, a creature type and the controller: (subtype, colour bit).
fn atoms(f: &Filter, out: &mut (Option<String>, Option<u8>)) -> bool {
    match f {
        Filter::Any | Filter::Permanent | Filter::Zone(Zone::Battlefield) => true,
        Filter::Type(CardType::Creature) | Filter::Controller(_) => true,
        Filter::AllOf(v) => v.iter().all(|x| atoms(x, out)),
        Filter::Subtype(s) if out.0.is_none() => {
            out.0 = Some(s.clone());
            true
        }
        Filter::Colour(c) if out.1.is_none() => {
            out.1 = Some(1 << *c as u8);
            true
        }
        _ => false,
    }
}

/// A creature or non-creature card whose one static pumps the creatures
/// its scope's program filter names, and nothing else: its pump and the
/// scope's (subtype, colour).
fn filtered_lord(pool: &[Lowered], colour: bool) -> Option<(&Lowered, (i16, i16), String, u8)> {
    pool.iter().find_map(|l| {
        let r = compiled(l)?;
        let [Ability::Static(s)] = l.card.abilities.as_slice() else {
            return None;
        };
        let IrScope::Objects(ObjSet::Zone { filter, .. }) = &s.scope else {
            return None;
        };
        let mut a = (None, None);
        if !atoms(filter, &mut a) || a.0.is_some() == colour || a.1.is_some() != colour {
            return None;
        }
        let [st] = r.statics.as_slice() else {
            return None;
        };
        let mut pump = (0, 0);
        for p in &st.parts {
            let f = p.scope.prog.as_ref()?;
            if f.reads_subtypes() == colour {
                return None;
            }
            match p.op {
                Op::ModPt { p: dp, t: dt } => pump = (pump.0 + dp, pump.1 + dt),
                _ => return None,
            }
        }
        (pump.0 > 0 && pump.1 >= 0).then(|| (l, pump, a.0.unwrap_or_default(), a.1.unwrap_or(0)))
    })
}

/// A lord, a member and a non-member of the lord's scope on one side; the
/// member gets the pump and the non-member nothing.
fn proves(pool: &[Lowered], lord: &Lowered, pump: (i16, i16), member: &Lowered, other: &Lowered) {
    let book = RealBook::of(&[lord, member, other]).expect("the cards compile");
    let mut w = W::new(book);
    let armed = gx_alloc::check::arm();
    let a = w.active();
    let _src = w.create(1, a);
    let m = w.create(2, a);
    let n = w.create(3, a);
    let (m, n) = (w.chars(m), w.chars(n));
    assert_eq!(armed.disarm(), 0);
    let (bm, bn) = (member.card.pt.expect("pt"), other.card.pt.expect("pt"));
    assert_eq!((m.0, m.1), (bm.0 + pump.0, bm.1 + pump.1), "the member");
    assert_eq!((n.0, n.1), bn, "the non-member");
    let _ = pool;
}

/// CR 205.3, 611.3a: a lord over a subtype pumps a creature with it and
/// not one without.
#[test]
fn a_subtype_lord_pumps_only_that_subtype() {
    const CASES: &[(&str, &str, &str)] = &[(
        "83e2b251-bd60-4c5c-b9e2-32c22b28fb8b",
        "0d3d0da2-73fe-4f8a-b13c-23981eb7e2ee",
        "0056e07b-416b-487e-9e6c-3697db402dd4",
    )];
    let Some((_, pool)) = pool() else {
        println!("real_filters: SKIP: {}", ogram::ABSENT);
        return;
    };
    for &(lord_id, member_id, other_id) in CASES {
        let l = by_id(&pool, lord_id);
        let (lord, pump, sub, _) =
            filtered_lord(std::slice::from_ref(l), false).expect("pinned subtype lord compiles");
        let has = |x: &Lowered, _: &Row| x.card.subtypes.contains(&sub);
        let m = vanilla(&pool, member_id, has);
        let n = vanilla(&pool, other_id, |x, r| !has(x, r));
        proves(&pool, lord, pump, m, n);
    }
    println!("real_filters: subtype lords proved {}", CASES.len());
}

/// CR 105.2, 611.3a: an anthem for a colour pumps a creature of it and not
/// one of another colour.
#[test]
fn a_colour_anthem_pumps_only_that_colour() {
    const CASES: &[(&str, &str, &str)] = &[
        (
            "eb4188bb-62df-4309-bde1-f66318fe2f05",
            "014d00fc-434a-4b06-84b2-afd930677d61",
            "0056e07b-416b-487e-9e6c-3697db402dd4",
        ),
        (
            "fc5d3341-cbce-49e5-93cc-8add92479dca",
            "008290c2-499d-425b-9a6c-c4aeb47c33ff",
            "0056e07b-416b-487e-9e6c-3697db402dd4",
        ),
    ];
    let Some((_, pool)) = pool() else {
        println!("real_filters: SKIP: {}", ogram::ABSENT);
        return;
    };
    for &(lord_id, member_id, other_id) in CASES {
        let l = by_id(&pool, lord_id);
        let (lord, pump, _, bit) =
            filtered_lord(std::slice::from_ref(l), true).expect("pinned colour anthem compiles");
        let m = vanilla(&pool, member_id, |_, r| r.colours & 0x1f == bit);
        let n = vanilla(&pool, other_id, |_, r| r.colours & bit == 0);
        proves(&pool, lord, pump, m, n);
    }
    println!("real_filters: colour anthems proved {}", CASES.len());
}
