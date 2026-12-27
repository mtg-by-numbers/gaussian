//! The original of `COPY_STACK_OBJECT` (CR 707.10, 608.2h): a stack object,
//! or a spell that left the stack, as an ability's event group last held it.

use gx_state::event::emit::copies::{copy_c, copy_cause};
use gx_state::event::emit::patch::{PatchBody, copy_val};
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::zone;

use super::{Exec, ExecError, live};
use crate::control::resolve::splice;

/// What a copy is made from.
pub(super) struct CopyOriginal {
    /// The original (a departed spell: the object it was).
    pub(super) obj: ObjRef,
    /// Whether it had targets, so its copy's controller may choose new ones.
    pub(super) targets: bool,
    /// The LKI row that holds the image of a spell that left the stack.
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

    /// The original named by `raw`: a spell or ability on the stack, else a
    /// departed spell whose image the resolving ability's event group holds
    /// (CR 608.2h). None: nothing to copy.
    pub(super) fn copy_original<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        raw: Option<u32>,
    ) -> Option<CopyOriginal> {
        let raw = raw?;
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
        let (row, targets) = crate::act::held_spell_row(g, self.group?, raw)?;
        Some(CopyOriginal {
            obj: ObjRef::from_u32(raw),
            targets,
            row: Some(row as u32),
        })
    }
}
