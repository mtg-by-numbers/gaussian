//! The original of `COPY_STACK_OBJECT` (CR 707.10, 608.2h): a stack object,
//! or a spell or activated ability that left the stack, as an ability's event group last held it.

use gx_state::event::emit::copies::{copy_c, copy_cause};
use gx_state::event::emit::patch::{PatchBody, copy_val};
use gx_state::event::emit::{lki_row_ability, lki_row_spell};
use gx_state::event::stack_word::{MAX_TARGETS, UNCHOSEN};
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;

use super::{Exec, ExecError, live};
use crate::control::cast;
use crate::control::resolve::splice;

/// What a copy is made from.
pub(crate) struct CopyOriginal {
    /// The original (a departed spell: the object it was).
    pub(super) obj: ObjRef,
    /// Whether it had targets, so its copy's controller may choose new ones.
    pub(super) targets: bool,
    /// The LKI row that holds the image of a spell or ability that left the stack.
    row: Option<u32>,
}

impl CopyOriginal {
    /// `ev`, a `CopyStack`, naming the row when the original left the stack, and the `patch` that holds the
    /// copy's exceptions (0: none).
    pub(super) fn held(&self, ev: Event, patch: u8) -> Event {
        let c = copy_c::with_patch(self.row.unwrap_or(0), patch);
        match self.row {
            Some(_) => ev.with_c(c).with_cause(copy_cause::HELD),
            None => ev.with_c(c),
        }
    }

    /// Engine point (CR 608.2h, 707.10): wrong, the `patch` is read as a part of the row of a spell that left the
    /// stack, so that spell is not found.
    pub(super) fn misread(&self, patch: u8) -> bool {
        gx_state::mutant::on("copy-row-read-with-patch") && self.row.is_some() && patch != 0
    }

    /// Whether it left the stack.
    pub(crate) fn left(&self) -> bool {
        self.row.is_some()
    }

    /// The card and face it is, whose text names its targets (CR 707.2), and an ability's source.
    pub(crate) fn face<G: EmitStore + ?Sized>(&self, g: &mut G) -> Option<(u16, u8, u32)> {
        let r = g.regions();
        let Some(row) = self.row else {
            let s = r.slots.get(usize::from(self.obj.slot))?;
            return Some((s.card, s.face, s.stack_source));
        };
        let l = r.lki.get(row as usize)?;
        let e = chars::from_bytes(&l.chars_copy);
        let source = lki_row_ability(l, r.lki_spill).map_or(0, |a| a.source);
        Some((e.copy as u16, (e.copy >> 16) as u8, source))
    }

    /// The routine of the ability or spell, as it has it or last had it (CR 608.2h).
    fn routine<G: EmitStore + ?Sized>(&self, g: &mut G) -> Option<u16> {
        let r = g.regions();
        match self.row {
            None => (r.slots.get(usize::from(self.obj.slot))).map(|s| s.stack_ability),
            Some(row) => lki_row_spell(r.lki.get(row as usize)?, r.lki_spill).map(|i| i.routine),
        }
    }

    /// What was paid for it of its optional costs, and noted as it was cast (`kick::MASK`); 0 for an ability.
    pub(super) fn options<G: EmitStore + ?Sized>(&self, g: &mut G) -> u16 {
        let r = g.regions();
        let flags = match self.row {
            None => (r.slots.get(usize::from(self.obj.slot))).map(chars::paid_options),
            Some(row) => (r.lki.get(row as usize))
                .and_then(|l| lki_row_spell(l, r.lki_spill))
                .map(|s| s.cast_flags),
        };
        flags.unwrap_or(0) & gx_prog::casting::kick::MASK
    }

    /// How many seats after `seat` the player sits who controls it, or last did (CR 608.2h).
    pub(super) fn seats_after<G: EmitStore + ?Sized>(&self, g: &mut G, seat: u8) -> u8 {
        let r = g.regions();
        let of = match self.row {
            None => (r.slots.get(usize::from(self.obj.slot))).map(|s| s.controller()),
            Some(row) => r.lki.get(row as usize).map(|l| l.controller()),
        };
        of.map_or(0, |of| {
            ((usize::from(of) + r.n - usize::from(seat)) % r.n.max(1)) as u8
        })
    }

    /// Its targets, as it has them or last had them (CR 608.2h), and how many.
    pub(crate) fn run<G: EmitStore + ?Sized>(&self, g: &mut G) -> ([u32; MAX_TARGETS], usize) {
        let Some(row) = self.row else {
            return cast::targets_run(g, self.obj);
        };
        let mut out = [UNCHOSEN; MAX_TARGETS];
        let r = g.regions();
        let img = r
            .lki
            .get(row as usize)
            .and_then(|l| lki_row_spell(l, r.lki_spill));
        let n = img.map_or(0, |i| {
            for (to, &t) in out.iter_mut().zip(i.targets()) {
                *to = t;
            }
            i.targets().len()
        });
        (out, n)
    }

    /// Whether it may have cards spliced onto it (CR 702.47a). A spell that
    /// left the stack has no facts word any more: its marks alone say it.
    pub(super) fn spliced<G: EmitStore + ?Sized>(&self, g: &mut G) -> bool {
        self.row.is_some() || splice::count(g, self.obj) != 0
    }
}

impl Exec<'_> {
    /// Stages the patch of exception `template` (0: none) over the one the copiable values of `orig` hold, as
    /// a token copy's (CR 707.9, 707.2): the patch of the copy.
    pub(super) fn exception_patch<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        orig: &CopyOriginal,
        template: u16,
        pc: u16,
    ) -> Result<u8, ExecError> {
        // Engine point (CR 707.9): wrong, the copy of a spell has no exceptions.
        if template == 0 || gx_state::mutant::on("copied-spell-exception-dropped") {
            return Ok(0);
        }
        let parent = if orig.row.is_some() {
            crate::act::held_lki(g, self.group, orig.obj.to_u32())
                .map_or(0, |e| copy_val::patch(e.copy))
        } else {
            let r = g.regions();
            let s = r.slots.get(usize::from(orig.obj.slot));
            s.filter(|s| s.status & zone::status::CARRIED != 0)
                .map_or(0, |s| copy_val::patch(s.base))
        };
        let body = PatchBody {
            parent,
            template,
            size: None,
        };
        self.stage_patch(g, &body, pc)
    }

    /// The original named by `raw` ([`original`]), `None` for a spell or ability that can't be copied (CR 101.2, 707.10): the
    /// one place that asks, for every op that copies a stack object.
    pub(super) fn copy_original<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        raw: Option<u32>,
    ) -> Option<CopyOriginal> {
        let orig = original(g, self.group, raw?)?;
        let (card, face, source) = orig.face(g)?;
        let prog = self.work.derive.prog;
        let barred = match source {
            0 => prog.cant_be_copied(card, face),
            _ => prog.ability_sort(orig.routine(g)?) == gx_prog::spell::ability_sort::UNCOPIABLE,
        };
        // Engine point (CR 101.2): wrong, it is copied all the same.
        (!barred || gx_state::mutant::on("cant-be-copied-ignored")).then_some(orig)
    }
}

/// The original named by `raw`: a spell or ability on the stack, else a
/// departed spell whose image the resolving ability's event `group` holds
/// (CR 608.2h). None: nothing to copy.
pub(crate) fn original<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    raw: u32,
) -> Option<CopyOriginal> {
    if let Some(i) = live(g, raw) {
        let r = g.regions();
        if let Some(s) = r.slots.get(i).filter(|s| s.zone == zone::stack(r.n)) {
            let obj = ObjRef {
                slot: i as u16,
                incarnation: s.incarnation,
            };
            return Some(CopyOriginal {
                obj,
                targets: s.targets_at != 0,
                row: None,
            });
        }
    }
    if gx_state::mutant::on("departed-spell-copies-nothing") {
        return None;
    }
    let (row, targets) = crate::act::held_spell_row(g, group, raw)?;
    Some(CopyOriginal {
        obj: ObjRef::from_u32(raw),
        targets,
        row: Some(row as u32),
    })
}
