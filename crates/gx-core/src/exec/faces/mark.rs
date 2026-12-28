//! Face marks of created token copies (CR 707.8a, 701.27h, 202.3b).

use gx_prog::copy::{SAME_FACES, SAME_FACES_BACK, SINGLE_FACED};
use gx_prog::filter;
use gx_state::event::emit::ce_scope;
use gx_state::event::{EmitStore, Regions};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Program, copy_val, layer, layout};
use gx_view::chars;
use gx_view::derive::View;

use super::super::{Exec, live};

fn single_mark(prog: &dyn Program, v: u32, cur_mark: u16) -> u16 {
    let needs = layout::double_faced(prog.layout(copy_val::card(v)))
        || matches!(cur_mark, SAME_FACES | SAME_FACES_BACK);
    if needs && cur_mark != SINGLE_FACED {
        SINGLE_FACED
    } else {
        0
    }
}

fn same_mark(back_up: bool, cur_mark: u16) -> u16 {
    let want = if back_up { SAME_FACES_BACK } else { SAME_FACES };
    if cur_mark == want { 0 } else { want }
}

fn lki_token_mark(
    prog: &dyn Program,
    patches: &[Patch],
    e: &ChEntry,
    (cur_mark, was_back): (u16, bool),
) -> u16 {
    let v = e.copy;
    if matches!(cur_mark, SAME_FACES | SAME_FACES_BACK) {
        same_mark(was_back, cur_mark)
    } else if cur_mark == SINGLE_FACED {
        0
    } else if was_back
        && (!layout::double_faced(prog.layout(copy_val::card(v))) || copy_val::face(v) == 0)
    {
        SAME_FACES_BACK
    } else if copy_val::face(v) != 0
        && layout::double_faced(prog.layout(copy_val::card(v)))
        && chars::own_mana_value(prog, patches, v) != e.mana_value
    {
        same_mark(was_back, cur_mark)
    } else {
        0
    }
}

impl Exec<'_> {
    /// Face mark for a token copy of live object `si` with copiable values `v` (CR 707.8a).
    pub(super) fn face_mark_live<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        view: &View<'_>,
        si: usize,
        v: u32,
    ) -> u16 {
        let prog = self.work.derive.prog;
        let r = g.regions();
        let Some(s) = r.slots.get(si) else {
            return 0;
        };
        let cur_mark = chars::face_mark_of(r.patches, copy_val::patch(v));
        let same_tok = chars::same_faces_token(r.patches, s);
        let src_double = s.status & status::FACE_DOWN == 0
            && s.pile == 0
            && (same_tok
                || (layout::double_faced(prog.layout(s.card))
                    && !chars::single_faced_token(r.patches, s)));
        if !src_double {
            return single_mark(prog, v, cur_mark);
        }
        let on_bf = s.zone == zone::battlefield(r.n);
        let has_copy = !same_tok
            && on_bf
            && chars::copies(view.ce_orders)
            && self.has_copy_effect(&r, si, s, v);
        if !same_tok && !has_copy {
            return 0;
        }
        let back_up = if same_tok {
            s.status & status::TRANSFORMED != 0
        } else {
            on_bf && s.face != 0
        };
        same_mark(back_up, cur_mark)
    }

    /// Face mark for a token copy of departed object `src` from its held LKI `e` (CR 608.2h, 707.8a).
    pub(super) fn face_mark_lki<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        src: u32,
        e: &ChEntry,
    ) -> u16 {
        let prog = self.work.derive.prog;
        let rep = self.representing_card(g, src);
        let patches = g.regions().patches;
        let v = e.copy;
        let cur_mark = chars::face_mark_of(patches, copy_val::patch(v));
        let st = chars::status(e);
        if st >> filter::status::FACE_DOWN & 1 != 0 {
            return 0;
        }
        let was_back = st >> filter::status::TRANSFORMED & 1 != 0;
        match rep {
            Some(c) if !layout::double_faced(prog.layout(c)) => single_mark(prog, v, cur_mark),
            Some(c) => {
                let copied = copy_val::card(v) != c
                    || copy_val::patch(v) != 0
                    || copy_val::face(v) != u8::from(was_back)
                    || (copy_val::face(v) != 0
                        && chars::own_mana_value(prog, patches, v) != e.mana_value);
                if copied {
                    same_mark(was_back, cur_mark)
                } else {
                    0
                }
            }
            None => lki_token_mark(prog, patches, e, (cur_mark, was_back)),
        }
    }

    /// Whether a layer-1a copy effect currently applies to live battlefield slot `si` (CR 707.2,
    /// 707.8a). Called only when `ce` holds at least one layer-1a copy entry.
    fn has_copy_effect<B: ?Sized>(&self, r: &Regions<'_, B>, si: usize, s: &Slot, v: u32) -> bool {
        let own_patch = if s.status & status::CARRIED != 0 {
            copy_val::patch(s.base)
        } else {
            0
        };
        if (copy_val::card(v), copy_val::face(v), copy_val::patch(v)) != (s.card, s.face, own_patch)
        {
            return true;
        }
        let me = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let stride = r.locked.len() / ce_scope::SETS as usize;
        for (w, &free) in r.ce_free.iter().enumerate() {
            let mut live = !free;
            while live != 0 {
                let k = w * 32 + live.trailing_zeros() as usize;
                live &= live - 1;
                let Some(rec) = r.ce.get(k) else { continue };
                if rec.layer != layer::L1A {
                    continue;
                }
                let scoped = rec.scope == me
                    || ce_scope::set(rec.scope).is_some_and(|set| {
                        let bits = r
                            .locked
                            .get(set * stride..(set + 1) * stride)
                            .unwrap_or(&[]);
                        bits.get(si / 32)
                            .is_some_and(|word| word & (1 << (si % 32)) != 0)
                    });
                if scoped {
                    return true;
                }
            }
        }
        false
    }

    /// The card that represents, or represented, object `src` (`None` for a ceased token).
    fn representing_card<G: EmitStore + ?Sized>(&self, g: &mut G, src: u32) -> Option<u16> {
        let o = ObjRef::from_u32(src);
        let si = usize::from(o.slot);
        if live(g, src).is_none() {
            let e = crate::act::held_lki(g, self.group, src)?;
            if chars::status(&e) >> filter::status::TOKEN & 1 != 0 {
                return None;
            }
        }
        let s = *g.regions().slots.get(si)?;
        let made = status::TOKEN | status::COPY;
        (s.zone != zone::NONE && (s.incarnation == o.incarnation || s.status & made == 0))
            .then_some(s.card)
    }
}
