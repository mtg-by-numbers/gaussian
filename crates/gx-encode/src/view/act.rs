//! Action decoding for a decision's options ([`SeatView::act`]).
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("What a
//! choice names"). A `CHOOSE` operand has no meaning of its own: the posing
//! frame's convention says whether it is a target, an object, a seat or a
//! number ([`Operand`]), read once per decision.

use gx_core::control::{FrameKind, FrameRef, Topic, activate, choose, frame_at};
use gx_core::legal::operand::{self, Action};
use gx_core::legal::{class, class_of};
use gx_state::store::ObjRef;
use gx_view::sba_cand::obj;

use super::{Act, CKIND, Named, Operand, Pending, SBA_CHOICE, SeatView};

/// A pending choice that pays a cost (CR 601.2h): each pick is a price.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paying {
    /// The power still to tap when creatures are tapped for total power
    /// (CR 702.122a), 0 once there is enough; `None` for another cost, or when
    /// the facts do not name the ability.
    pub power: Option<i32>,
}

impl SeatView<'_> {
    /// What `p` pays when it picks objects for a cost part of an activation
    /// (CR 602.2b). `None` for any other decision, the permanents tapped for a
    /// spell's mana (CR 702.51a) among them: `DONE` there leaves the rest to
    /// mana, so it does not say that the cost is met.
    pub fn paying(&self, p: &Pending<'_>) -> Option<Paying> {
        let f = frame_at(self.b.frames, self.b.used, p.frame)?;
        let at = activate::progress(self.b.frames, self.b.used, f)?;
        let power = || {
            let Named::Object(i) = self.named_slot(ObjRef::from_u32(at.source).slot) else {
                return None;
            };
            let mut crew = None;
            self.abilities_now(i, p.facts?, |_, a| {
                if a.routine == at.routine {
                    crew = crew.or(a.crew);
                }
            });
            let (leg, n) = crew?;
            (leg == at.leg).then(|| (i32::from(n) - i32::from(at.power)).max(0))
        };
        Some(Paying { power: power() })
    }

    /// What `p`'s `CHOOSE` operands are (see [`Operand`]).
    pub(super) fn operand(&self, p: &Pending<'_>) -> Operand {
        match p.topic {
            Topic::Target => return Operand::Target,
            Topic::Announce | Topic::YesNo | Topic::Replacement => return Operand::Number,
            _ => {}
        }
        let Some(f) = frame_at(self.b.frames, self.b.used, p.frame) else {
            return Operand::Unknown;
        };
        let sba_choice = (f.kind == FrameKind::Sba)
            .then(|| self.b.frames.get(usize::from(f.at) + SBA_CHOICE).copied())
            .flatten();
        if let Some(base) = operand::object_base(p.topic, f.kind, f.pc, sba_choice.unwrap_or(0)) {
            return Operand::Object { base };
        }
        // No wildcard over the kinds: a new one is decided here before it compiles.
        match f.kind {
            FrameKind::Cast if p.topic == Topic::Mana => Operand::TapPay,
            FrameKind::Sba if p.topic == Topic::StateBased => match sba_choice.map(usize::from) {
                Some(obj::COMMANDER_RETURN) => Operand::Number,
                Some(obj::PROTECTOR_NONE | obj::PROTECTOR_ILLEGAL) => Operand::Seat,
                _ => Operand::Unknown,
            },
            FrameKind::Game | FrameKind::Resolve if p.topic == Topic::Plain => Operand::Seat,
            FrameKind::Choose => match p.topic {
                Topic::Library => Operand::Library,
                Topic::Plain => self.plain_operand(f),
                _ => Operand::Unknown,
            },
            FrameKind::Game
            | FrameKind::Turn
            | FrameKind::Step
            | FrameKind::Priority
            | FrameKind::Cast
            | FrameKind::Activate
            | FrameKind::Resolve
            | FrameKind::TriggerOrder
            | FrameKind::Sba
            | FrameKind::Replace
            | FrameKind::DeclareAttackers
            | FrameKind::DeclareBlockers
            | FrameKind::CombatDamage
            | FrameKind::Subgame
            | FrameKind::Melee => Operand::Unknown,
        }
    }

    /// [`Self::operand`] of a plain choice of the `Choose` frame `f`, by its kind.
    fn plain_operand(&self, f: FrameRef) -> Operand {
        match self
            .b
            .frames
            .get(usize::from(f.at) + CKIND)
            .map(|&c| c & 0x0f)
        {
            // An amount of combat damage (`control/combat/assign.rs`, CR 510.1c).
            Some(choose::kind::DAMAGE) => Operand::Number,
            // A card name (`control/choose/name.rs`, CR 201.4, 709.4a).
            Some(choose::kind::NAME) => Operand::Name,
            // One of `n` numbered options (`control/choose/option.rs`,
            // CR 608.2d, 700.2) or a modal mode (`control/choose/modal.rs`,
            // CR 700.2a): the index, a plain number.
            Some(choose::kind::OPTION | choose::kind::MODAL) => Operand::Number,
            // A creature type, colour, or word chosen as a permanent enters
            // (`control/choose/chosen.rs`, CR 614.1c, 205.3m, 105.1, 607.2f):
            // a subtype id, colour index, or word index, a plain number.
            Some(choose::kind::TYPE | choose::kind::COLOUR | choose::kind::WORD) => Operand::Number,
            // The player an object's controller picks to make a departed
            // chooser's choice (`control/choose/player.rs`, CR 800.4g): the
            // seat code itself.
            Some(choose::kind::PLAYER) => Operand::Seat,
            _ => Operand::Unknown,
        }
    }

    /// Action `code` decoded with `CHOOSE` operands read as `op`.
    pub(super) fn act(&self, code: u32, op: Operand, names: &[u32], name_count: u32) -> Act {
        let mut a = Act {
            class: class_of(code),
            subject: Named::None,
            target: Named::None,
            ability: 0,
            face: 0,
            mode: 0,
            value: -1,
            attacker: Named::None,
        };
        match operand::decode(code) {
            // The mode is the permission used, of several that differ (CR 601.3).
            Action::PlayLand { slot, face, permit } => {
                a.subject = self.known_card(slot);
                a.face = face;
                a.mode = permit;
            }
            // The mode is the special action's kind, the operand's low byte
            // (`land::action::TURN_FACE_UP`, `SUSPEND`, `FORETELL`, `PLOT`, `END_EFFECT`).
            Action::TurnFaceUp { slot }
            | Action::Suspend { slot }
            | Action::Foretell { slot }
            | Action::EndEffect { slot }
            | Action::Plot { slot } => {
                a.subject = self.known_card(slot);
                a.mode = gx_core::control::land::split(gx_core::legal::arg_of(code)).1;
            }
            Action::Cast { slot, face, mode } => {
                a.subject = self.known_card(slot);
                a.face = face;
                a.mode = mode;
            }
            Action::Mana { slot, ability } | Action::Activate { slot, ability } => {
                a.subject = self.known_card(slot);
                a.ability = ability;
            }
            Action::Attack { slot, target } => {
                a.subject = self.known_card(slot);
                a.target = self.named(target);
            }
            Action::Block { slot, attacker_row } => {
                a.subject = self.known_card(slot);
                a.value = attacker_row as i32;
                a.attacker = self
                    .b
                    .attacker_slot(attacker_row)
                    .map_or(Named::Unlisted, |s| self.known_card(s));
            }
            Action::Choose { n } => match op {
                Operand::Target => a.target = self.named(operand::target(n)),
                Operand::Object { base } => {
                    // A seat below `base` is a mixed choice's (`CHOOSE_OBJS`).
                    a.subject = match n.checked_sub(base).and_then(|s| u16::try_from(s).ok()) {
                        Some(s) => self.known_card(s),
                        None => self.seat_named(n),
                    };
                }
                Operand::Library => {
                    a.subject = u16::try_from(n).map_or(Named::Unlisted, |s| self.known_card(s));
                }
                Operand::Seat => {
                    a.subject = self.seat_named(n);
                }
                Operand::Number => a.value = n as i32,
                Operand::Name => {
                    if let Some(&id) = names.get(n as usize) {
                        a.value = id as i32;
                    } else if let Some(off) = n.checked_sub(names.len() as u32)
                        && off < name_count
                    {
                        a.value = off as i32 + 1;
                    }
                }
                Operand::TapPay if gx_core::control::cast::convoke::is_open_arg(n) => {
                    a.value = i32::from(n == gx_core::control::cast::delve::OPEN);
                }
                Operand::TapPay => {
                    let (slot, pip) = gx_core::control::cast::convoke::decode(n);
                    a.subject = self.known_card(slot);
                    a.value = i32::from(pip);
                }
                Operand::Unknown => a.subject = Named::Unlisted,
            },
            Action::Order { row } => {
                a.value = row as i32;
                a.subject = self.order_source(row as usize);
            }
            Action::Abandon => a.value = 1,
            _ => {}
        }
        if a.class == class::DONE && a.value < 0 {
            a.value = 0;
        }
        a
    }
}
