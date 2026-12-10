//! `gx-scenario::run::engine::flags`: the flags of a `card` setup line
//! (docs/hld/16-scenarios.md, "Grammar": `FLAG`).
//!
//! `tapped`, `counter` and `attached` go through `emit` (`Tap`,
//! `AddCounters`, `Attach`, CR 701.3a); the facts no event sets yet are
//! written directly and marked dirty (`write_slot`).

use super::mutant::Mutation;
use super::{Game, Layout, refused};
use crate::dsl::Flag;
use crate::run::Refusal;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::status;

impl<G: Layout> Game<G> {
    pub(super) fn flags(&mut self, obj: ObjRef, flags: &[Flag]) -> Result<(), Refusal> {
        let si = obj.slot as usize;
        for f in flags {
            match f {
                Flag::Tapped => {
                    self.emit(Event::tap(0, obj.to_u32()))?;
                }
                Flag::Counter(kind, n) => {
                    let id = self.counter_id(kind)?;
                    if *n > 0xFFFF {
                        return Err(refused(format!("counter {kind} {n}: at most 65535")));
                    }
                    let ev = Event::new(EventKind::AddCounters, 0)
                        .with_a(obj.to_u32())
                        .with_c(u32::from(id) | *n << 8);
                    self.emit(ev)?;
                }
                // Setup writes: no event sets these yet.
                Flag::Sick if !self.sickness_kept() => {}
                Flag::Sick => self.write_slot(si, |s| s.status |= status::SICK),
                Flag::FaceDown if self.mutation == Mutation::FaceDownShown => {}
                Flag::FaceDown => self.write_slot(si, |s| s.status |= status::FACE_DOWN),
                Flag::Controller(c) => self.write_slot(si, |s| s.set_controller(c.0)),
                Flag::Damage(n) => {
                    let n = u16::try_from(*n).map_err(|_| refused("damage past u16"))?;
                    self.write_slot(si, |s| s.damage = n);
                }
                Flag::Deathtouched => self.write_slot(si, |s| s.status |= status::DEATHTOUCHED),
                Flag::Token => self.write_slot(si, |s| s.status |= status::TOKEN),
                Flag::Attached(h) => self.attach_setup(obj, h)?,
                Flag::Commander => {}
                Flag::PhasedOut => {
                    self.emit(Event::new(EventKind::PhaseOut, 0).with_a(obj.to_u32()))?;
                }
                Flag::BackFace => {
                    use gx_state::event::emit::face_change;
                    use gx_view::ce::part::{Program, layout};
                    let card = self.g.regions().slots[si].card;
                    match self.prog.layout(card) {
                        layout::TRANSFORMING => {
                            let ev = Event::new(EventKind::SetFace, 0)
                                .with_a(obj.to_u32())
                                .with_cause(face_change::TRANSFORM)
                                .with_c(1);
                            self.emit(ev)?;
                        }
                        layout::MODAL => self.write_slot(si, |s| s.face = 1),
                        _ => return Err(refused("back-face on a card without a back face")),
                    }
                }
            }
        }
        Ok(())
    }

    /// `attached @h`: an `Attach` of `obj` to the handle's permanent, as an
    /// effect would attach it (CR 701.3a); the fold stamps it (613.7e).
    fn attach_setup(&mut self, obj: ObjRef, h: &str) -> Result<(), Refusal> {
        let host = self.handle(h)?;
        let ev = Event::new(EventKind::Attach, 0)
            .with_a(obj.to_u32())
            .with_b(host.to_u32());
        self.emit(ev).map(|_| ())
    }
}
