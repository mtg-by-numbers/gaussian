//! `gx-core::exec::shield`: staging helpers for `SHIELD` rows, including
//! single-event (`ONCE`) chosen-source prevention shields (CR 615.1, 615.6–615.8).

use gx_prog::op::{self as pop, Ctx, Instr, Opcode};
use gx_state::event::emit::{SHIELD_WORDS, shield_dur, shield_flag, shield_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::Shield;
use gx_view::ce::part::Program;
use gx_view::derive::{Facts, Source};
use gx_view::repl_index::{filter, permanent, routine};

/// The operand of a row that protects no one is the seat no event names.
const _: () = assert!(pop::SHIELD_NO_RECIPIENT == gx_state::event::SEAT_NONE as u16);

use super::{Exec, ExecError, Routine, SEAT_LIMIT, live};

/// The `rider` of a once-source `form`: a redirect ([`redirect_rider`]), or a
/// prevention that then gives life or exiles cards (CR 615.5); 0 for neither.
fn once_rider(form: u16) -> u16 {
    let gain = |then| routine::code(routine::SHIELD_GAIN, then);
    match form {
        pop::SHIELD_ONCE_SOURCE_GAIN | pop::SHIELD_ONCE_SOURCE_ANY_GAIN => gain(0),
        pop::SHIELD_ONCE_SOURCE_EXILE | pop::SHIELD_ONCE_SOURCE_ANY_EXILE => {
            gain(permanent::EXILE_TOP)
        }
        pop::SHIELD_ONCE_SOURCE_BACK | pop::SHIELD_ONCE_SOURCE_ANY_BACK => {
            permanent::damage_to(permanent::DAMAGE_TO_DEALER)
        }
        _ => redirect_rider(form).unwrap_or(0),
    }
}

/// The `rider` of a redirect `SHIELD` form: the routine that deals the damage
/// to the creating permanent or to the controller (CR 614.9), or `None` for a
/// form that prevents.
pub(super) fn redirect_rider(form: u16) -> Option<u16> {
    match form {
        pop::SHIELD_REDIRECT_THIS => Some(permanent::damage_to(permanent::DAMAGE_TO_SOURCE)),
        pop::SHIELD_REDIRECT_YOU
        | pop::SHIELD_ONCE_SOURCE_YOU
        | pop::SHIELD_ONCE_SOURCE_ANY_YOU => {
            Some(permanent::damage_to(permanent::DAMAGE_TO_CONTROLLER))
        }
        _ => None,
    }
}

/// The body row of `form` as its index, its flags and the code of what ends it (CR 611.2a); any other
/// form is itself, a plain row that ends with the turn. `None` for a code no effect may state.
pub(super) fn body_form(form: u16) -> Option<(u16, u8, u8)> {
    if form & 0xFF > 0x7F {
        return Some((form, 0, shield_dur::END_OF_TURN));
    }
    let once = if form & pop::SHIELD_BODY_ONCE != 0 {
        shield_flag::ONCE
    } else {
        0
    };
    let for_text = if form & pop::SHIELD_BODY_FOR_TEXT != 0 {
        shield_flag::KEPT_FOR_TEXT
    } else {
        0
    };
    let flags = shield_flag::BODY | once | for_text;
    Some((form & 0xFF, flags, pop::body_ends(form)?))
}

/// Whether `form` stages a chosen-source or destination-register shield row.
pub(super) fn once_source(form: u16) -> bool {
    pop::once_source(form) || pop::redirect_dest(form)
}

impl Exec<'_> {
    /// Stages a chosen-source (`ONCE` or all-turn) shield row, or a redirect
    /// shield to the destination held in `form >> SHIELD_PROPS_SHIFT` (CR 614.9,
    /// 615.1, 615.6–615.8).
    pub(super) fn once_source_shield_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (op, [a, b, c]) = (Opcode::Shield, ins.args);
        if pop::redirect_dest(Self::imm(c)) {
            return self.redirect_dest_shield_step(g, routine, ins, pc);
        }
        let (form, props) = (
            Self::imm(c) & 0xFF,
            (Self::imm(c) >> pop::SHIELD_PROPS_SHIFT) as u8,
        );
        let any_recip = pop::once_source_any(form);
        let recipient = if any_recip {
            0
        } else {
            let Some(r) = self.val(routine, a, pc, op)? else {
                return Ok(());
            };
            if r >= SEAT_LIMIT && live(g, r).is_none() {
                return Ok(());
            }
            r
        };
        let Some(chosen) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        // CR 609.7a: an ability on the stack stands for its source that is gone.
        let departed = crate::control::choose::departed::named(g, chosen);
        if departed.is_none() && live(g, chosen).is_none() {
            return Ok(());
        }
        let ctl = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .map_or(0, |&s| s as u8);
        let sh = Shield {
            recipient,
            source: departed.unwrap_or(chosen),
            remaining: crate::replace::SHIELD_ALL,
            source_filter: if any_recip {
                filter::SHIELD_SOURCE_ANY
            } else {
                filter::SHIELD_SOURCE
            } | u16::from(self.row_props(g, props)) << pop::SHIELD_PROPS_SHIFT,
            rider: once_rider(form),
            bits_controller: ctl,
            flags: if pop::all_turn_source(form) {
                0
            } else {
                shield_flag::ONCE
            },
        };
        self.stage_shield(&*g, &sh, pc)
    }

    /// Stages a plain redirect shield to the object or seat in `form >> SHIELD_PROPS_SHIFT` (CR 614.9, 615.7).
    #[cold]
    #[inline(never)]
    fn redirect_dest_shield_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (op, [a, b, c]) = (Opcode::Shield, ins.args);
        let bad = ExecError::Operand { pc, op };
        let reg = (Self::imm(c) >> pop::SHIELD_PROPS_SHIFT) as usize;
        if reg >= usize::from(pop::REGS) {
            return Err(bad);
        }
        if self.regs.dead & (1 << reg) != 0 {
            return Ok(());
        }
        let dest = *self.regs.r.get(reg).ok_or(bad)?;
        let dead_dest = (dest >= SEAT_LIMIT && live(g, dest).is_none())
            || (dest < SEAT_LIMIT && crate::exec::each::left(g, dest as u8));
        let (Some(recipient), Some(rem)) =
            (self.val(routine, a, pc, op)?, self.val(routine, b, pc, op)?)
        else {
            return Ok(());
        };
        let remaining = u16::try_from(super::amount(rem)).map_err(|_| bad)?;
        if dead_dest || remaining == 0 || (recipient >= SEAT_LIMIT && live(g, recipient).is_none())
        {
            return Ok(());
        }
        let sh = Shield {
            recipient,
            source: dest,
            remaining,
            source_filter: 0,
            rider: permanent::damage_to(permanent::DAMAGE_TO_DEST),
            bits_controller: self
                .ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8),
            flags: 0,
        };
        self.stage_shield(&*g, &sh, pc)
    }

    /// What the row of `form` keeps as its source, with the flag that says so: the object that makes it, or the
    /// damage source that was chosen (CR 609.7a); `None` where that one is no more.
    pub(super) fn row_source<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        form: u16,
    ) -> Option<(u32, u8)> {
        let Some(reg) = pop::body_chosen_reg(form) else {
            let it = self.ctx.slots.get(Ctx::Source as usize).copied();
            return Some((it.unwrap_or(0), 0));
        };
        let there = self.regs.dead & (1 << reg) == 0;
        let it = there.then(|| self.regs.r.get(usize::from(reg)).copied())??;
        let departed = crate::control::choose::departed::named(g, it);
        (departed.is_some() || live(g, it).is_some())
            .then(|| (departed.unwrap_or(it), shield_flag::SOURCE_CHOSEN))
    }

    /// The source properties a chosen-source row keeps (CR 615.9): `props`
    /// of the `SHIELD` form, with the creator's chosen colour as its colour
    /// bit (CR 607.2).
    fn row_props<G: EmitStore + ?Sized>(&self, g: &mut G, props: u8) -> u8 {
        let kept = props & !pop::SHIELD_PROP_CHOSEN;
        if props & pop::SHIELD_PROP_CHOSEN == 0 {
            return kept;
        }
        let source = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        let chosen = crate::chosen::marks_resolving(
            g,
            self.stack_obj,
            source,
            gx_prog::chosen::one(gx_prog::chosen::kind::COLOUR),
        )
        .col();
        chosen.map_or(kept, |c| kept | 1 << c)
    }

    /// Stages a `ONCE`, `END_OF_TURN` step-skip shield row for seat `a`
    /// (`SHIELD_SKIP_STEP_THIS_TURN`; `b` = `1 + step_id` for untap/upkeep/draw;
    /// CR 500.11, 614.10, 514.2).
    #[cold]
    #[inline(never)]
    pub(super) fn skip_step_shield<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (op, [a, b, _]) = (Opcode::Shield, ins.args);
        let Some(seat) = self.val(routine, a, pc, op)? else {
            return Ok(());
        };
        let seat = Self::seat(g, seat, pc, op)?;
        let Some(code) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        if !(1..=3).contains(&code) {
            return Err(ExecError::Operand { pc, op });
        }
        let step = (code - 1) as u8;
        let sh = Shield {
            recipient: u32::from(seat),
            source: self
                .ctx
                .slots
                .get(Ctx::Source as usize)
                .copied()
                .unwrap_or(0),
            remaining: 1,
            source_filter: 0,
            rider: gx_view::repl_index::skip_step::shield_rider(step),
            bits_controller: self
                .ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8),
            flags: shield_flag::ONCE,
        };
        self.stage_shield(&*g, &sh, pc)
    }

    /// Stages `ShieldAdd` into the lowest free row not yet claimed in this batch.
    pub(super) fn stage_shield<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &G,
        sh: &Shield,
        pc: u16,
    ) -> Result<(), ExecError> {
        let f = g.facts();
        // CR 101.2: a second ban for the rest of the game that says the same to the same player adds
        // nothing, from whichever object, and no row of the table ever frees again. Only a ban has such
        // a row (`SHIELD_BODY_ENDS`), and it reads neither its source nor that one's controller.
        let said = |x: &Shield| (x.recipient, x.rider, x.source_filter, x.flags, x.expires());
        if sh.expires() == shield_dur::STATIC && sh.flags & shield_flag::BODY != 0 {
            let stands = crate::marks::used_rows(f.shields_free, f.shields.len())
                .filter_map(|k| f.shields.get(k))
                .any(|x| said(x) == said(sh));
            if stands {
                return Ok(());
            }
        }
        let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
        let row = (0..f.shields.len()).find(|&k| {
            let free = f
                .shields_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            let used = staged.iter().any(|e| {
                matches!(e.event_kind(), Some(K::ShieldAdd | K::ShieldEnd)) && e.c() as usize == k
            });
            free && !used
        });
        let row = match row {
            Some(row) => row,
            None => match self.reclaim_resolved_spell(&f, pc)? {
                Some(row) => row,
                None => return Ok(()),
            },
        };
        let at = self.payload;
        let dst = self
            .work
            .payload
            .get_mut(at..at + SHIELD_WORDS)
            .ok_or(ExecError::Staging(pc))?;
        if !shield_to_words(sh, dst) {
            return Err(ExecError::Staging(pc));
        }
        let ev = Event::new(K::ShieldAdd, 0)
            .with_a(at as u32)
            .with_c(row as u32);
        self.stage(ev, pc)?;
        self.payload += SHIELD_WORDS;
        Ok(())
    }

    /// When every shield row is in use, frees one that says where a spell goes as it resolves
    /// (`body_resolves`) whose spell is no longer there (CR 400.7, 608.2n), staging `ShieldEnd`
    /// before the caller's `ShieldAdd` of the same row. Returns `Err(ExecError::Staging(pc))` when
    /// every row is still live, and `Ok(None)` only for the wrong engine that drops the new row.
    #[cold]
    #[inline(never)]
    fn reclaim_resolved_spell(
        &mut self,
        f: &Facts<'_>,
        pc: u16,
    ) -> Result<Option<usize>, ExecError> {
        let prog = self.work.derive.prog;
        let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
        let row = (0..f.shields.len())
            .find(|&k| {
                let used = f
                    .shields_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) == 0);
                let named = staged.iter().any(|e| {
                    matches!(
                        e.event_kind(),
                        Some(K::ShieldAdd | K::ShieldEnd | K::ShieldUse)
                    ) && e.c() as usize == k
                });
                used && !named && over(prog, f, k)
            })
            .ok_or(ExecError::Staging(pc))?;
        // Engine point (CR 614.1a, wrong): the row of a gone spell stays, so no room is made.
        if gx_state::mutant::on("resolved-spell-row-stays") {
            return Ok(None);
        }
        self.stage(Event::new(K::ShieldEnd, 0).with_c(row as u32), pc)?;
        Ok(Some(row))
    }
}

/// Whether shield row `k` says where one spell goes as it resolves (`body_resolves`) and that
/// spell no longer exists, so the row has nothing left to do (CR 400.7, 608.2n).
#[cold]
#[inline(never)]
fn over(prog: &dyn Program, f: &Facts<'_>, k: usize) -> bool {
    f.shields.get(k).is_some_and(|sh| {
        sh.recipient >= SEAT_LIMIT
            && gx_state::store::resolve(f.slots, ObjRef::from_u32(sh.recipient)).is_none()
            && gx_view::repl_index::body_resolves(prog, sh)
    })
}
