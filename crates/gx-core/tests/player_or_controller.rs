//! `PlayerRef::PlayerOrControllerOf` and `prop::PLAYER_OR_CONTROLLER` (CR 115.4, 608.2h):
//! "that player or that permanent's controller" over any-target slots. Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{CREATURE, SORCERY};
use gx_compile::routine::{Compiled, compile};
use gx_core::control::game::{Setup, start};
use gx_core::control::{
    Ctx, Decision, DecisionKind as DK, Env, Outcome, StoreRng, Topic, apply, cast, step,
};
use gx_core::legal::{self, class, code, operand::OBJECT_BASE};
use gx_front::{json::parse, lower::filter::player_ref};
use gx_ir::{cost::*, effect::*, filter::*, flow::Cond, pay::*, value::Value};
use gx_prog::filter::prop;
use gx_prog::op::{Arg, Instr, Opcode, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Spell, Target as ProgTarget, Timing};
use gx_state::event::{Event, EventKind, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Part, Program, Static};

const DECK: [u16; 20] = [1; 20];
const ANY: [ProgTarget; 1] = [ProgTarget::plain(
    1 << gx_core::exec::zone_code::BATTLEFIELD,
    CREATURE,
    true,
)];

fn mk(kind: TargetKind, effects: Vec<Effect>) -> Body {
    let t = Target {
        kind,
        filter: Filter::Any,
        players: Players::All,
    };
    Body {
        targets: vec![t],
        effects,
        ..Body::default()
    }
}

fn arc_spark() -> Body {
    let who = PlayerRef::ControllerOf(ObjRef::Target(0));
    let mut rr = ManaCost::default();
    rr.pips[3] = 2;
    let pay = Pay {
        cost: Cost {
            parts: vec![CostPart::Mana(rr)],
        },
    };
    let copy = CopySpell {
        spell: ObjRef::Source,
        controller: who,
        times: Value::Fixed(1),
        retarget: true,
        except: gx_ir::tokens::CopyExcept::default(),
    };
    let then = vec![Effect::MayBy(who, vec![Effect::CopySpell(Box::new(copy))])];
    mk(
        TargetKind::Any,
        vec![
            Effect::Damage {
                to: Recipient::Target(0),
                amount: Value::Fixed(3),
            },
            Effect::PayBy(Box::new(PayBy {
                payer: who,
                pay,
                must: false,
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then,
                otherwise: vec![],
            },
        ],
    )
}

struct Book(Compiled, [Op; 1]);

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        if c == 2 {
            f.types = SORCERY;
        } else if c > 2 {
            (f.types, f.power, f.toughness) = (CREATURE, c as i16 - 1, c as i16 - 1);
        }
        f
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        (c == 2).then(|| self.spell_by_routine(100)).flatten()
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 100).then_some(Spell {
            targets: &ANY,
            timing: Timing::Sorcery,
            ops: &self.0.ops,
            consts: &self.0.words,
            regs: self.0.regs,
            routine: 100,
            ..Spell::EMPTY
        })
    }
    fn cost_ability(&self, k: u16) -> Option<Ability<'_>> {
        let effect = Spell {
            ops: &self.1,
            timing: Timing::Instant,
            regs: 1,
            routine: 100,
            ..Spell::EMPTY
        };
        (k == 100).then_some(Ability {
            any_player: false,
            cost: [0, 0, 0, 2, 0, 0, 0, 0],
            tap: false,
            mana: false,
            effect,
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    b: Book,
}

impl W {
    fn start(
        body: Body,
        perm_card: Option<u16>,
        red: u8,
    ) -> (Self, Decision, u8, u8, u16, Option<u16>) {
        let mut ret = [Op::ZERO; 1];
        gx_prog::op::assemble("RET", &mut ret).unwrap();
        let b = Book(compile(&body, &Subtypes::default()).unwrap(), ret);
        let mut w = Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            b,
        };
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let decks: [&[u16]; 4] = [&DECK; 4];
        let s = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        w.cx(|cx| start(cx, &s).unwrap());
        w.until(|w, d| d.kind == DK::Priority && w.g.turn_plan.cursor == 1);
        let (c, opp) = (w.g.turn_plan.active, (w.g.turn_plan.active + 1) % 4);
        let mut put = |slot, card: u16, z, ctl: u8| {
            let bw = u32::from(card) | u32::from(ctl) << 24;
            let o = w.cx(|cx| {
                let b = cx.batch().unwrap();
                let ev =
                    Event::zone_move(b, slot, pack_dest(z, Pos::Top), Cause::Create).with_b(bw);
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(ctl);
            o.slot
        };
        let sp = put(300, 2, zone::hand(c as usize), c);
        let pm = perm_card.map(|card| put(301, card, zone::battlefield(4), opp));
        let p = w.until(|w, d| d.kind == DK::Priority && w.g.turn_plan.cursor == 3 && d.seat == c);
        if red > 0 {
            let mw = mana::word(mana::key(0, 3, mana::GENERIC), red);
            w.cx(|cx| {
                let b = cx.batch().unwrap();
                let ev = Event::new(EventKind::AddMana, b).with_seat(opp).with_c(mw);
                cx.emit_with(&ev, &[]).unwrap()
            });
        }
        (w, p, c, opp, sp, pm)
    }
    fn cx<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Undo, (), n4::Store, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.b, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }
    fn act(&mut self, tag: Option<(u32, u16)>) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.b, &mut *self.x);
        let o = match tag {
            None => step::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env),
            Some((t, i)) => {
                apply::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env, t, i)
            }
        };
        match o.unwrap() {
            Outcome::Decision(d) => d,
            x => panic!("{x:?}"),
        }
    }
    fn until(&mut self, mut stop: impl FnMut(&Self, &Decision) -> bool) -> Decision {
        let mut d = self.act(None);
        while !stop(self, &d) {
            d = self.act(Some((d.tag, 0)));
        }
        d
    }
    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let i = (0..d.count)
            .find(|&i| {
                self.cx(|cx| {
                    let f = cx.frame(d.frame).unwrap();
                    legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                }) == want
            })
            .unwrap();
        self.act(Some((d.tag, i)))
    }
    fn cast(&mut self, p: &Decision, sp: u16, tgt: u32) -> Decision {
        let d = self.pick(p, code(class::CAST, cast::operand(sp, 0, 0)));
        let _ = self.pick(&d, code(class::CHOOSE, tgt));
        self.until(|w, d| d.kind == DK::Choose || w.g.zones[zone::stack(4) as usize].len == 0)
    }
}

#[test]
fn lower_compile_and_exec_player_or_controller() {
    let pr = |s: &str| player_ref(&parse(s.as_bytes()).unwrap());
    let (t0, t1) = (
        Ok(PlayerRef::ControllerOf(ObjRef::Target(0))),
        Ok(PlayerRef::ControllerOf(ObjRef::Target(1))),
    );
    assert_eq!(
        pr(r#"{"kind":"PlayerOrControllerOf","args":{"kind":"Targets","args":0}}"#),
        t0
    );
    assert_eq!(
        pr(
            r#"{"kind":"PlayerOrControllerOf","args":{"kind":"Target","args":{"slot":1,"index":0}}}"#
        ),
        t1
    );
    assert_eq!(
        pr(r#"{"kind":"PlayerOrControllerOf","args":{"kind":"Source"}}"#),
        Err("shape:player or controller of".into())
    );

    let gets = |b: Body| -> Vec<Arg> {
        compile(&b, &Subtypes::default())
            .unwrap()
            .ops
            .iter()
            .map(|&o| Instr::decode(o).unwrap())
            .filter(|i| i.op == Opcode::Get)
            .map(|i| i.args[2])
            .collect()
    };
    let (p_any, p_ctl) = (
        Arg::Imm(prop::PLAYER_OR_CONTROLLER.into()),
        Arg::Imm(prop::CONTROLLER.into()),
    );
    let (any_p, obj_p) = (
        gets(arc_spark()),
        gets(mk(
            TargetKind::Object(Zone::Battlefield),
            vec![Effect::LoseLife(
                PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Target(0))),
                Value::Fixed(1),
            )],
        )),
    );
    assert!(
        any_p.contains(&p_any)
            && !any_p.contains(&p_ctl)
            && obj_p.contains(&p_ctl)
            && !obj_p.contains(&p_any)
    );

    // Arc Spark: (a) opp pays & copies back, (b) declines, (c) 2/2 dies & 4/4 survives -> controller copies.
    for (pt, pays, dies) in [
        (None, true, false),
        (None, false, false),
        (Some(3), true, true),
        (Some(5), true, false),
    ] {
        let (mut w, p, c, opp, sp, pm) = W::start(arc_spark(), pt, 2);
        let armed = gx_alloc::check::arm();
        let ask = w.cast(
            &p,
            sp,
            pm.map_or(opp.into(), |s| u32::from(s) + OBJECT_BASE),
        );
        assert_eq!(
            (ask.kind, ask.topic, ask.seat),
            (DK::Choose, Topic::YesNo, opp)
        );
        let end = if pays {
            let copy = w.act(Some((ask.tag, 1)));
            assert_eq!(
                (copy.kind, copy.topic, copy.seat),
                (DK::Choose, Topic::YesNo, opp)
            );
            let retgt = w.act(Some((copy.tag, 1)));
            w.pick(&retgt, code(class::CHOOSE, c.into()));
            w.until(|w, d| d.kind == DK::Choose || w.g.zones[zone::stack(4) as usize].len == 0)
        } else {
            w.act(Some((ask.tag, 0)))
        };
        assert_eq!(
            (
                end.kind,
                w.g.seats[opp as usize].life,
                w.g.seats[c as usize].life
            ),
            (
                DK::Priority,
                if pm.is_some() { 20 } else { 17 },
                if pays { 17 } else { 20 }
            )
        );
        if let Some(s) = pm {
            assert_eq!(w.g.slots[s as usize].zone == zone::battlefield(4), !dies);
        }
        assert_eq!(armed.disarm(), 0);
    }

    // Departed permanent: destroy any target, then controller loses 2 life -> resolves via held LKI.
    let rift = mk(
        TargetKind::Any,
        vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::LoseLife(
                PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Target(0))),
                Value::Fixed(2),
            ),
        ],
    );
    let (mut w, p, c, opp, sp, pm) = W::start(rift, Some(3), 0);
    let pm = pm.unwrap();
    let armed = gx_alloc::check::arm();
    assert_eq!(
        w.cast(&p, sp, u32::from(pm) + OBJECT_BASE).kind,
        DK::Priority
    );
    assert_eq!(
        (
            w.g.slots[pm as usize].zone,
            w.g.seats[opp as usize].life,
            w.g.seats[c as usize].life
        ),
        (zone::graveyard(opp as usize), 18, 20)
    );
    assert_eq!(armed.disarm(), 0);
}
