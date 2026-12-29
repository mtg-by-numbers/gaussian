//! CR 702.73a, 205.3m, 603.2, 607.2: a changeling creature spell on the stack
//! has every creature type, so it triggers "whenever you cast a creature spell
//! of the chosen type" (and does not trigger "whenever you cast a
//! non-<chosen-type> creature spell").

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::chosen::CHOSEN_TYPE_LINK;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, cast, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Atom, Clause, Filter, Subtypes, atom, cmp, patch, sig};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{On, Spell, Timing, Trigger, seat};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;

type S = n4::Store;
type D = n4::Derived;
type C<'a, 'e> = Ctx<'a, 'e, Undo, (), S, StoreRng>;

const DECK: [u16; 20] = [1; 20];

const CARD_WATCHER_EQ: u16 = 2;
const CARD_WATCHER_NE: u16 = 3;
const CARD_CHANGELING: u16 = 4;
const CARD_OTHER_CREATURE: u16 = 5;
const CARD_MATCHING_CREATURE: u16 = 6;

const RT_WATCHER_EQ: u16 = 90;
const RT_WATCHER_NE: u16 = 91;

const CHOSEN_SUBTYPE: u16 = 42;
const OTHER_SUBTYPE: u16 = 17;

fn asm(text: &str) -> Vec<Op> {
    let mut buf = [Op::ZERO; 16];
    let n = assemble(text, &mut buf).expect("valid ops");
    buf[..n].to_vec()
}

fn creature_of_chosen_type_filter(cmp_code: u8) -> Filter {
    let mut f = Filter::ANY;
    let mask = u128::from(CREATURE) << sig::TYPES;
    f.clauses[0] = Clause {
        mask,
        want: mask,
        patch: patch::NONE,
    };
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::CHOSEN_TYPE,
        cmp: cmp_code,
        value: 1,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct Book {
    ret_op: Vec<Op>,
    draw_ops: Vec<Op>,
}

impl Book {
    fn new() -> Self {
        Self {
            ret_op: asm("RET"),
            draw_ops: asm("DRAW ctx.controller, #1\nRET"),
        }
    }

    fn watcher_trigger(&self, routine: u16, cmp_code: u8) -> Trigger<'_> {
        Trigger {
            on: On::Cast,
            seat: seat::YOU,
            this: 0,
            filter: creature_of_chosen_type_filter(cmp_code),
            effect: Spell {
                timing: Timing::Instant,
                ops: &self.draw_ops,
                regs: 1,
                routine,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            CHOSEN_SUBTYPE | OTHER_SUBTYPE => ty::CREATURE,
            _ => 0,
        }
    }

    fn subtypes(&self, card: u16, face: u8) -> Subtypes {
        if face != 0 {
            return [0; gx_prog::filter::SUBTYPE_CELLS];
        }
        match card {
            CARD_OTHER_CREATURE => [OTHER_SUBTYPE, 0, 0, 0, 0, 0],
            CARD_MATCHING_CREATURE => [CHOSEN_SUBTYPE, 0, 0, 0, 0, 0],
            // Changeling has NO printed subtype matching CHOSEN_SUBTYPE.
            CARD_CHANGELING => [0; gx_prog::filter::SUBTYPE_CELLS],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }

    fn face(&self, c: u16, _: u8) -> Face {
        match c {
            CARD_WATCHER_EQ | CARD_WATCHER_NE => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            CARD_CHANGELING => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::CHANGELING,
                ..Face::default()
            },
            CARD_OTHER_CREATURE | CARD_MATCHING_CREATURE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn spell(&self, c: u16, f: u8) -> Option<Spell<'_>> {
        if f != 0 {
            return None;
        }
        match c {
            CARD_CHANGELING | CARD_OTHER_CREATURE | CARD_MATCHING_CREATURE => Some(Spell {
                cost: [0; 8],
                timing: Timing::Sorcery,
                ops: &self.ret_op,
                regs: 1,
                routine: 60 + c,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(60)?, 0)
    }

    fn trigger(&self, c: u16, f: u8, i: u8) -> Option<Trigger<'_>> {
        if f != 0 || i != 0 {
            return None;
        }
        match c {
            CARD_WATCHER_EQ => Some(self.watcher_trigger(RT_WATCHER_EQ, cmp::EQ)),
            CARD_WATCHER_NE => Some(self.watcher_trigger(RT_WATCHER_NE, cmp::NE)),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        match r {
            RT_WATCHER_EQ => Some(self.watcher_trigger(RT_WATCHER_EQ, cmp::EQ)),
            RT_WATCHER_NE => Some(self.watcher_trigger(RT_WATCHER_NE, cmp::NE)),
            _ => None,
        }
    }
}

struct W {
    g: Box<S>,
    d: Box<D>,
    x: Box<Scratch>,
    b: Book,
}

impl W {
    fn start(seed: u64) -> Self {
        let mut w = Self {
            g: Box::new(S::EMPTY),
            d: Box::new(D::ZERO),
            x: Box::new(Scratch::ZERO),
            b: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(seed));
        let dk: [&[u16]; 4] = [&DECK; 4];
        let setup = Setup {
            decks: &dk,
            life: 40,
            format: 0,
        };
        w.cx(|c| game::start_with(c, &setup, Options { autopay: true }).unwrap());
        w.main1(0);
        w
    }

    fn cx<T>(&mut self, f: impl FnOnce(&mut C<'_, '_>) -> T) -> T {
        let (mut r, mut l) = (StoreRng, ());
        let mut e = Env::new(&mut r, &self.b, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut l, &mut e))
    }

    fn run(&mut self, act: Option<(&Decision, u16)>) -> Decision {
        let mut r = StoreRng;
        let mut e = Env::new(&mut r, &self.b, &mut *self.x);
        let o = match act {
            Some((d, i)) => {
                apply::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut e, d.tag, i)
            }
            None => step::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut e),
        };
        let Outcome::Decision(d) = o.unwrap() else {
            panic!("game ended unexpectedly")
        };
        d
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let idx = (0..d.count)
            .find(|&i| {
                self.cx(|c| {
                    let f = c.frame(d.frame).unwrap();
                    legal::nth(c, f, d.kind, u32::from(i)).unwrap() == want
                })
            })
            .expect("action must be legal");
        self.run(Some((d, idx)))
    }

    fn main1(&mut self, seat: u8) -> Decision {
        let (mut d, sk) = (self.run(None), zone::stack(4) as usize);
        while (
            d.kind,
            self.g.turn_plan.cursor,
            self.g.turn_plan.active,
            d.seat,
            self.g.zones[sk].len,
        ) != (DecisionKind::Priority, step_id::MAIN1, seat, seat, 0)
        {
            d = self.run(Some((&d, 0)));
        }
        d
    }

    fn put_card(&mut self, card: u16, dest: u8, seat: u8) -> ObjRef {
        self.cx(|cx| {
            let b = cx.batch().unwrap();
            let sl = (0..cx.g.slots.len())
                .find(|&i| cx.g.slots[i].zone == zone::NONE)
                .expect("free slot");
            let ev = Event::zone_move(b, sl as u32, pack_dest(dest, Pos::Top), Cause::Create)
                .with_b(u32::from(card) | (u32::from(seat) << 24));
            cx.emit_with(&ev, &[]).unwrap()
        })
    }

    fn set_chosen_type(&mut self, obj: ObjRef, subtype: u16) {
        self.cx(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::LinkSet, b)
                .with_a(obj.to_u32())
                .with_b(u32::from(CHOSEN_TYPE_LINK) | (u32::from(subtype) << 16));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn hand_len(&self, seat: usize) -> u16 {
        self.g.zones[zone::hand(seat) as usize].len
    }

    fn cast_and_resolve(&mut self, sl: usize) {
        self.g.control.flags = 0;
        let d = self.run(None);
        let mut d = self.pick(&d, code(class::CAST, cast::operand(sl as u16, 0, 0)));
        let sk = zone::stack(4) as usize;
        loop {
            if d.kind == DecisionKind::Priority && d.seat == 0 && self.g.zones[sk].len == 0 {
                return;
            }
            d = self.run(Some((&d, 0)));
        }
    }
}

/// CR 702.73a, 205.3m, 603.2: a changeling creature spell with no printed
/// subtypes triggers "whenever you cast a creature spell of the chosen type"
/// and draws a card; a non-changeling creature spell of another type does not.
#[test]
fn changeling_spell_triggers_chosen_type_cast_trigger() {
    let mut w = W::start(7);
    let watcher = w.put_card(CARD_WATCHER_EQ, zone::battlefield(4), 0);
    w.set_chosen_type(watcher, CHOSEN_SUBTYPE);

    let changeling = w.put_card(CARD_CHANGELING, zone::hand(0), 0);
    let other = w.put_card(CARD_OTHER_CREATURE, zone::hand(0), 0);
    let matching = w.put_card(CARD_MATCHING_CREATURE, zone::hand(0), 0);

    let armed = gx_alloc::check::arm();

    // 1. Non-changeling creature of another type: leaves hand (-1), no draw (0).
    let before = w.hand_len(0);
    w.cast_and_resolve(usize::from(other.slot));
    assert_eq!(
        w.hand_len(0),
        before - 1,
        "non-changeling of another type must not trigger chosen-type cast trigger"
    );

    // 2. Non-changeling creature with printed CHOSEN_SUBTYPE: leaves hand (-1), draws (+1).
    let before = w.hand_len(0);
    w.cast_and_resolve(usize::from(matching.slot));
    assert_eq!(
        w.hand_len(0),
        before,
        "creature with printed chosen subtype must trigger and draw"
    );

    // 3. Changeling creature with no printed subtypes: leaves hand (-1), draws (+1).
    let before = w.hand_len(0);
    w.cast_and_resolve(usize::from(changeling.slot));
    assert_eq!(
        w.hand_len(0),
        before,
        "changeling creature spell must trigger chosen-type cast trigger and draw (CR 702.73a)"
    );

    assert_eq!(armed.disarm(), 0, "zero heap allocations during gameplay");
}

/// CR 702.73a, 205.3m, 603.2: a changeling creature spell is of the chosen
/// type, so it must NOT trigger "whenever you cast a non-<chosen-type>
/// creature spell" (`NE`), while a non-changeling of another type MUST trigger.
#[test]
fn changeling_spell_does_not_trigger_non_chosen_type_cast_trigger() {
    let mut w = W::start(11);
    let watcher = w.put_card(CARD_WATCHER_NE, zone::battlefield(4), 0);
    w.set_chosen_type(watcher, CHOSEN_SUBTYPE);

    let changeling = w.put_card(CARD_CHANGELING, zone::hand(0), 0);
    let other = w.put_card(CARD_OTHER_CREATURE, zone::hand(0), 0);

    let armed = gx_alloc::check::arm();

    // Changeling IS of the chosen type: must NOT trigger NE (-1 from hand, 0 drawn).
    let before = w.hand_len(0);
    w.cast_and_resolve(usize::from(changeling.slot));
    assert_eq!(
        w.hand_len(0),
        before - 1,
        "changeling must not trigger non-chosen-type cast trigger (CR 702.73a)"
    );

    // Non-changeling of another type: MUST trigger NE (-1 from hand, +1 drawn).
    let before = w.hand_len(0);
    w.cast_and_resolve(usize::from(other.slot));
    assert_eq!(
        w.hand_len(0),
        before,
        "non-changeling of another type must trigger non-chosen-type cast trigger"
    );

    assert_eq!(armed.disarm(), 0, "zero heap allocations during gameplay");
}

/// CR 607.2, 702.73a: when no creature type was chosen (`chosen_type == 0`),
/// even a changeling matches nothing for `EQ` and matches `NE`.
#[test]
fn changeling_with_no_chosen_type_matches_ne_only() {
    let mut w = W::start(19);
    let _watcher_eq = w.put_card(CARD_WATCHER_EQ, zone::battlefield(4), 0);
    let _watcher_ne = w.put_card(CARD_WATCHER_NE, zone::battlefield(4), 0);
    // Neither watcher has a chosen type set.

    let changeling = w.put_card(CARD_CHANGELING, zone::hand(0), 0);

    let armed = gx_alloc::check::arm();

    // EQ does not trigger (0), NE triggers (+1), cast leaves hand (-1) -> net 0.
    let before = w.hand_len(0);
    w.cast_and_resolve(usize::from(changeling.slot));
    assert_eq!(
        w.hand_len(0),
        before,
        "with no chosen type, changeling must fire NE once and never EQ"
    );

    assert_eq!(armed.disarm(), 0, "zero heap allocations during gameplay");
}
