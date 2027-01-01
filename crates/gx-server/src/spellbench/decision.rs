//! 21-row SpellBench v2 decision codec over [`Decision`] and [`SeatView`].
//! Design: [27-decision-api.md](../../../../docs/hld/27-decision-api.md), [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md) (`§1`, `§4`).

use core::mem::offset_of;
use gx_core::control::{
    Decision, DecisionKind as DK, FrameKind as FK, FrameRef, Topic, cast, choose, frame_at,
};
use gx_core::legal::{class, class_of, operand};
use gx_encode::view::{Named, Pending};
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::d09_sba::SbaFrame;
use gx_view::{ce::part::Program, sba_cand::obj as sba};

use super::combat::{CombatChoice, skip_type};
use super::state::{Vh, ref_str, seat_id, word};
use crate::json::Out;

pub(crate) type Meta = (&'static str, Option<(u8, u8)>);
const CK: &str = "select_object select_object choose_boolean choose_boolean arrange_card choose_option distribute optional_cost select_object choose_name choose_name choose_color select_object choose_option choose_option choose_option";
const DKINDS: &str = "priority choose order_pick declare_attack declare_block mulligan";

pub(crate) fn meta<G: EmitStore>(g: &mut G, p: &dyn Program, d: Decision, cs: &[u32]) -> Meta {
    let asked = (d.topic == Topic::Announce)
        .then(|| cast::asked(g, p, d.frame))
        .flatten();
    let r = g.regions();
    let open = cs.iter().filter(|&&c| class_of(c) != class::DONE).count();
    let b = choose::bounds(r.frames, r.control.used, d.frame, open);
    (shape(r.frames, r.control.used, d, asked), b)
}
fn shape(fs: &[u8], used: u16, d: Decision, asked: Option<cast::Asked>) -> &'static str {
    let fr = frame_at(fs, used, d.frame);
    let fb = |fk, off| {
        let f = fr.filter(|f| f.kind == fk)?;
        fs.get(usize::from(f.at) + off).copied()
    };
    let ckb = fb(FK::Choose, offset_of!(FrameChoose, ckind)).map(|b| b & 0x0f);
    match d.topic {
        Topic::Target => "choose_target",
        Topic::Announce => match asked {
            Some(cast::Asked::Mode) => "choose_spell_mode",
            Some(cast::Asked::Share) => "distribute",
            Some(cast::Asked::Kick(..)) => "optional_cost",
            _ => "choose_number",
        },
        Topic::Mana => "activate_mana_ability",
        Topic::Replacement => "choose_replacement",
        Topic::Hand | Topic::Permanent => "select_object",
        Topic::Library => ["select_object", "arrange_card"][is_scry(fs, used, fr) as usize],
        Topic::YesNo if ckb == Some(choose::kind::PAY) => "optional_cost",
        Topic::YesNo => "choose_boolean",
        Topic::StateBased => match fb(FK::Sba, offset_of!(SbaFrame, choice)).map(usize::from) {
            Some(sba::LEGEND) => "select_object",
            Some(sba::PROTECTOR_NONE | sba::PROTECTOR_ILLEGAL) => "choose_option",
            _ => "choose_boolean",
        },
        Topic::Plain if fr.is_some_and(|f| f.kind == FK::Game) => "choose_starting_player",
        Topic::Plain => ckb.map_or("choose_option", |k| word(CK, k)),
    }
}
fn is_scry(fs: &[u8], used: u16, fr: Option<FrameRef>) -> bool {
    let at = |f: FrameRef, off| fs.get(usize::from(f.at) + off..);
    let f = fr.filter(|f| f.kind == FK::Choose);
    let dst = f.and_then(|f| at(f, offset_of!(FrameChoose, dest))?.first_chunk::<2>());
    let p = dst.and_then(|&b| frame_at(fs, used, u16::from_le_bytes(b)));
    let p = p.filter(|p| p.kind == FK::Resolve);
    let w = p.and_then(|p| at(p, offset_of!(FrameResolve, aux))?.first_chunk::<4>());
    w.is_some_and(|&w| u32::from_le_bytes(w) != 0)
}
fn act_type(d: Decision, sh: &'static str, c: u32) -> &'static str {
    let land = matches!(operand::decode(c), operand::Action::PlayLand { .. });
    let combat = matches!(d.kind, DK::DeclareAttackers | DK::DeclareBlockers);
    match class_of(c) {
        class::PASS => "pass",
        class::KEEP | class::MULLIGAN => "mulligan",
        class::SPECIAL => ["special_action", "play_land"][land as usize],
        class::CAST => "cast_spell",
        class::ACTIVATE => "activate_ability",
        class::MANA => "activate_mana_ability",
        class::ATTACK => "declare_attack",
        class::BLOCK => "declare_block",
        class::ORDER => "order_pick",
        class::DONE if combat => "finish_combat",
        class::DONE if sh == "choose_target" => "finish_target_selection",
        class::DONE => "finish_selection",
        class::CHOOSE => sh,
        _ => "choose_option",
    }
}
pub(crate) fn write(o: &mut Out, v: Vh<'_, '_>, p: &dyn Program, d: Decision, cs: &[u32], m: Meta) {
    let pend = Pending::of(&d, cs).with_names(p.choosable_names());
    let Ok(opts) = v.0.options(&pend.with_name_count(p.name_count())) else {
        o.raw("decision", "null");
        return;
    };
    let kind = [word(DKINDS, d.kind as u8), m.0][(d.kind == DK::Choose) as usize];
    o.obj_at("decision").str("kind", kind);
    o.str("decider", seat_id(d.answerer));
    if let Some((min, max)) = m.1 {
        o.uint("min", min as u64).uint("max", max as u64);
    }
    o.arr_at("actions");
    let mut b = [0u8; 17];
    for (id, &c) in cs.iter().enumerate() {
        let a = opts.decode_code(c);
        o.obj().uint("id", id as u64);
        o.str("type", act_type(d, m.0, c));
        if matches!(class_of(c), class::KEEP | class::MULLIGAN) {
            o.bool("keep", class_of(c) == class::KEEP);
        }
        let k = ["target_id", "object_id"][matches!(a.subject, Named::Object(_)) as usize];
        if let Some(s) = ref_str(v, a.subject, &mut b) {
            o.str(k, s);
        } else if let Named::Card { card, nth } = a.subject {
            o.uint("card_id", card as u64).uint("nth", nth as u64);
        }
        let no_tgt = matches!(a.target, Named::None | Named::Unlisted);
        if let Some(t) = ref_str(v, [a.target, a.attacker][no_tgt as usize], &mut b) {
            o.str("target_id", t);
        }
        if matches!(a.class, class::ACTIVATE | class::MANA) {
            o.uint("ability", a.ability as u64);
        }
        // The same land with another of the permissions that cover it (CR 601.3).
        if a.class == class::SPECIAL && a.mode != 0 && act_type(d, m.0, c) == "play_land" {
            o.uint("permit", a.mode as u64);
        }
        if a.value >= 0 && !matches!(a.class, class::DONE | class::BLOCK) {
            o.int("value", a.value as i64);
        }
        o.end_obj();
    }
    o.end_arr().end_obj();
}
pub(crate) fn write_combat(
    o: &mut Out,
    v: Vh<'_, '_>,
    d: Decision,
    raw: &[u32],
    choices: &[CombatChoice],
) {
    let Ok(opts) = v.0.options(&Pending::of(&d, raw)) else {
        o.raw("decision", "null");
        return;
    };
    let focus = choices.iter().find_map(|ch| match *ch {
        CombatChoice::Code { code, .. } => Some(opts.decode_code(code).subject),
        CombatChoice::Skip(_) => None,
    });
    o.obj_at("decision").str("kind", word(DKINDS, d.kind as u8));
    o.str("decider", seat_id(d.answerer)).arr_at("actions");
    let mut b = [0u8; 17];
    for (id, &ch) in choices.iter().enumerate() {
        o.obj().uint("id", id as u64);
        match ch {
            CombatChoice::Skip(_) => {
                o.str("type", skip_type(d.kind));
                if let Some(s) = focus.and_then(|n| ref_str(v, n, &mut b)) {
                    o.str("object_id", s);
                }
            }
            CombatChoice::Code { code, .. } => {
                let a = opts.decode_code(code);
                o.str("type", act_type(d, "", code));
                if let Some(s) = ref_str(v, a.subject, &mut b) {
                    o.str("object_id", s);
                }
                let tgt = if matches!(a.target, Named::None | Named::Unlisted) {
                    a.attacker
                } else {
                    a.target
                };
                if let Some(t) = ref_str(v, tgt, &mut b) {
                    o.str("target_id", t);
                }
            }
        }
        o.end_obj();
    }
    o.end_arr().end_obj();
}
