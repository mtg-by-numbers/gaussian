//! `gx-scenario::run::engine::observe::objects`: the per-object and per-zone
//! readers behind `[expect]` (16-scenarios.md, the run loop's "engine
//! observe"): handle lookups, counts, counters, and the loyalty/defense
//! reader. A pure move out of `observe.rs`; it never writes the run's state.

use super::super::tape::ScenarioTape;
use super::super::{Counts, Game, Layout};
use super::check;
use crate::dsl::Zone;
use crate::run::Observed;
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg as OpArg, Instr, Opcode};
use gx_state::journal::Full;
use gx_state::store::ObjRef;
use gx_state::zone;

impl<G: Layout> Game<G> {
    /// A fact about the live object a handle named; a stale handle differs (CR 400.7).
    /// A fact about the object a handle named: the setup object while it is
    /// still live, else the slot that holds the handle's card now (`follow`,
    /// CR 400.7: a move makes a new object, so the setup reference goes stale,
    /// as `zone` and `tapped` already read it).
    pub(super) fn on_live(
        &mut self,
        h: &str,
        f: impl FnOnce(&mut Self, usize) -> Observed,
    ) -> Observed {
        match self.live_slot(h).or_else(|| self.follow(h)) {
            Some(si) => f(self, si),
            None => Observed::Differs("no live object".into()),
        }
    }

    /// A fact about the stack object the handle's card is now (CR 601.2a:
    /// a cast moves the card, so the setup reference is stale).
    pub(super) fn on_stack(
        &mut self,
        h: &str,
        f: impl FnOnce(&mut Self, ObjRef) -> Observed,
    ) -> Observed {
        let Some(si) = self.follow(h) else {
            return Observed::Differs("the card is in no zone".into());
        };
        let n = self.n();
        let s = self.g.regions().slots[si];
        if s.zone != zone::stack(n) {
            return Observed::Differs("not on the stack".into());
        }
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        };
        f(self, o)
    }

    /// `library SEAT @h...`: the library's top cards are the handles' cards,
    /// in order, found by card id (a shuffle permutes slots, D20).
    pub(super) fn library_top(&mut self, seat: u8, hs: &[String]) -> Observed {
        let want: Vec<Option<u16>> = hs.iter().map(|h| self.bound(h).map(|b| b.card)).collect();
        let zn = zone::library(seat as usize);
        let r = self.g.regions();
        let got: Vec<u16> = zone::segment(r.order, r.zones, r.index, zn)
            .iter()
            .take(hs.len())
            .filter_map(|&sl| r.slots.get(sl as usize).map(|s| s.card))
            .collect();
        let ok = got.len() == want.len() && got.iter().zip(&want).all(|(g, w)| Some(*g) == *w);
        check(ok, format!("top card ids {got:?}"))
    }

    /// Word `w` of a stack object's choice run (05: the mode word, then
    /// the shares), 0 when it has none.
    pub(super) fn choice_word(&mut self, o: ObjRef, w: usize) -> u32 {
        use gx_state::event::stack_word;
        let r = self.g.regions();
        r.slots
            .get(o.slot as usize)
            .and_then(|s| stack_word::run(s.choice_at))
            .filter(|&(_, n)| w < n)
            .and_then(|(first, _)| r.choices.get(first + w).copied())
            .unwrap_or(0)
    }

    pub(super) fn count(&mut self, seat: u8, z: Zone, v: u32) -> Observed {
        match self.counted(seat, z, None) {
            Ok(c) => check(c == v as usize, format!("count {c}")),
            Err(o) => o,
        }
    }

    /// The cards in the seat's zone (CR 108.4, 110.2 as above), only those
    /// of the printed name id `named` when given (CR 201.2): a permanent or
    /// spell is read after layer 1, any other card by its face.
    pub(in crate::run::engine) fn counted(
        &mut self,
        seat: u8,
        z: Zone,
        named: Option<u32>,
    ) -> Result<usize, Observed> {
        use gx_view::derive::Buffer;
        let zn = self.zone_number(z, seat as usize);
        let seg: Vec<u16> = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zn).to_vec()
        };
        let c = match z {
            Zone::Library
            | Zone::Hand
            | Zone::Graveyard
            | Zone::AttractionDeck
            | Zone::Junkyard => {
                let r = self.g.regions();
                seg.iter()
                    .filter(|&&sl| {
                        named.is_none_or(|n| {
                            r.slots.get(usize::from(sl)).is_some_and(|s| {
                                gx_view::ce::part::Program::face(&self.prog, s.card, s.face).name
                                    == n
                            })
                        })
                    })
                    .count()
            }
            // CR 108.4, 110.2: the battlefield and the stack count what the
            // seat controls after layer 2 (D12); exile and
            // the command zone, where nothing has a controller, what it owns
            // (CR 108.4a).
            Zone::Battlefield | Zone::Stack => {
                if let Err(e) =
                    gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk)
                {
                    return Err(Observed::Broken(format!("count: chars pull failed: {e:?}")));
                }
                let v = self.d.view();
                seg.iter()
                    .filter(|&&sl| {
                        gx_view::chars::get(&v, usize::from(sl)).is_some_and(|e| {
                            e.controller() == seat && named.is_none_or(|n| e.name == n)
                        })
                    })
                    .count()
            }
            _ => {
                let r = self.g.regions();
                seg.iter()
                    .filter(|&&sl| {
                        r.slots.get(sl as usize).is_some_and(|s| {
                            s.owner() == seat
                                && named.is_none_or(|n| {
                                    gx_view::ce::part::Program::face(&self.prog, s.card, s.face)
                                        .name
                                        == n
                                })
                        })
                    })
                    .count()
            }
        };
        Ok(c)
    }

    /// The zone of the card a handle named, wherever it went: the card is
    /// found by its identity, not by its setup slot (D20: a shuffle permutes
    /// cards across library slots; CR 400.7: a move makes a new object).
    pub(super) fn zone_of(&mut self, h: &str, z: Zone) -> Observed {
        let Some(si) = self.follow(h) else {
            return Observed::Differs("the card is in no zone".into());
        };
        let zn = self.g.regions().slots[si].zone;
        let got = self.zone_name(zn);
        check(got == Some(z), format!("zone {got:?}"))
    }

    pub(super) fn counter(&mut self, h: &str, kind: &str, v: u32) -> Observed {
        // A card cast onto the battlefield is read as the permanent it became (CR 400.7, 306.5b: a
        // planeswalker enters with its loyalty counters); one that left the game's board stays no live object.
        let n = self.g.regions().n;
        let on_bf = self
            .follow(h)
            .filter(|&i| self.g.regions().slots[i].zone == zone::battlefield(n));
        let Some(si) = self.live_slot(h).or(on_bf) else {
            return Observed::Differs("no live object".into());
        };
        // A kind that no rule, card or statement names is a misspelling: its
        // count would be 0 in every engine, so the line proves nothing.
        let Some(&id) = self.counters.get(kind) else {
            return Observed::Broken(format!(
                "no counter is named {kind:?} (a counter of +1/+1 is written \"+1/+1\")"
            ));
        };
        let o = ObjRef {
            slot: si as u16,
            incarnation: self.g.regions().slots[si].incarnation,
        };
        match self.count_counters(o, id) {
            Some(n) => check(n == v, format!("{n} {kind}")),
            None => Observed::Broken(format!("counter: counting {kind} failed")),
        }
    }

    /// COUNT_COUNTERS through exec, so the reader is the interpreter's; its
    /// log and tape are throwaways, so observing changes nothing the run reads.
    pub(in crate::run::engine) fn count_counters(&mut self, o: ObjRef, id: u8) -> Option<u32> {
        let ins = Instr::new(
            Opcode::CountCounters,
            OpArg::Reg(0),
            OpArg::Reg(1),
            OpArg::Imm(u16::from(id)),
        );
        let ops = [ins.encode().ok()?, Op::ZERO];
        let mut log = Counts::default();
        let mut tape = ScenarioTape::default();
        let mut ex = Exec::new(
            Context::default(),
            Work {
                staged: &mut self.staged,
                payload: &mut self.payload,
                derive: gx_view::derive::PullCx::new(&self.prog, &mut *self.walk),
            },
        );
        ex.regs.r[1] = o.to_u32();
        let r = ex.run::<Full, Counts, G, ScenarioTape>(
            &mut self.g,
            &mut self.d,
            &mut log,
            &mut tape,
            &Routine {
                ops: &ops,
                consts: &[],
            },
            4,
        );
        r.ok().map(|_| ex.regs.r[0])
    }
}

/// The loyalty (`loyalty`) or defense of slot `slot` (CR 306.5, 310.4): its
/// counters while it is on the battlefield (CR 306.5c, 310.4c; a phased-out
/// permanent is still on it, CR 702.26b), and the number printed on its card
/// in every other zone (CR 306.5a, 310.4a; `Program::printed_loyalty` and
/// `printed_defense`). Only the `loyalty @h N` and `defense @h N` words ask.
pub(super) fn printed_or_counted(
    f: &gx_view::derive::Facts<'_>,
    prog: &dyn gx_view::ce::part::Program,
    slot: usize,
    loyalty: bool,
) -> Option<i16> {
    use gx_view::sba_cand::counter;
    let s = f.slots.get(slot)?;
    Some(if s.zone == zone::battlefield(f.n) {
        let id = if loyalty {
            counter::LOYALTY
        } else {
            counter::DEFENSE
        };
        counter::counters_of(f, s, id) as i16
    } else if loyalty {
        prog.printed_loyalty(s.card, s.face)
    } else {
        prog.printed_defense(s.card, s.face)
    })
}
