//! `gx-core::exec` router (cr2-seams): the one place that sends an op no
//! `step` arm names to the family file that owns it. Seams-owned; a wave-2
//! lane replaces the body of its own family's `*_step` and never edits this
//! file or `exec.rs`.
//!
//! Each family file is a stub that ends the routine with
//! [`ExecError::Unsupported`], as the mana family does for every other op.
//! The files are declared here with `#[path]` so `exec.rs` gains a single
//! `mod` line; they sit beside the other families in `exec/`.

use gx_prog::op::{Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

#[path = "airbend.rs"]
mod airbend;
#[path = "attack_next_turn.rs"]
mod attack_next_turn;
#[path = "copy_value.rs"]
mod copy_value;
#[path = "delay.rs"]
mod delay;
#[path = "destroy_no_regen.rs"]
mod destroy_no_regen;
#[path = "enter_blocking.rs"]
mod enter_blocking;
pub(crate) use enter_blocking::entered_blocker;
#[path = "exchange.rs"]
mod exchange;
#[path = "foretell.rs"]
mod foretell;
#[path = "game_end.rs"]
mod game_end;
#[path = "grant_rule.rs"]
mod grant_rule;
#[path = "hideaway.rs"]
mod hideaway;
#[path = "run_word.rs"]
mod run_word;
pub(in crate::exec) use hideaway::{hidden_pick_slot, hidden_unplayable, is_land};
#[path = "keywords_of.rs"]
mod keywords_of;
#[path = "linked.rs"]
mod linked;
pub(crate) use linked::{exiled_by, is_over, origin, origin_is_over, origin_mark};
#[path = "m1p_choose.rs"]
mod m1p_choose;
#[path = "m1p_combat.rs"]
mod m1p_combat;
#[path = "m1p_created.rs"]
mod m1p_created;
#[path = "m1p_delayed.rs"]
mod m1p_delayed;
#[path = "m1p_fight.rs"]
mod m1p_fight;
#[path = "m1p_impulse.rs"]
mod m1p_impulse;
#[path = "m1p_look.rs"]
mod m1p_look;
#[path = "may_cast.rs"]
mod may_cast;
#[path = "meld.rs"]
mod meld;
#[path = "once_taken.rs"]
mod once_taken;
#[path = "pair.rs"]
mod pair;
#[path = "prepare.rs"]
pub(super) mod prepare;
#[path = "query.rs"]
mod query;
#[path = "reselect.rs"]
mod reselect;
#[path = "resolved.rs"]
mod resolved;
#[path = "secret.rs"]
mod secret;
pub(crate) use secret::{asked_before, chosen_by};
#[path = "status.rs"]
mod status;
pub(crate) use status::crown_can_be_barred;
#[path = "token_ops.rs"]
mod token_ops;
#[path = "turns.rs"]
mod turns;
pub(crate) use turns::entered_attacker;
#[path = "unearth.rs"]
mod unearth;
#[path = "venture.rs"]
mod venture;

/// The op being run: its routine, instruction and pc (what `step` holds).
pub(super) struct At<'a, 'r> {
    pub(super) routine: &'a Routine<'r>,
    pub(super) ins: &'a Instr,
    pub(super) pc: u16,
}

/// The op `ins` at `pc` of `routine`, as `step` holds it.
pub(super) fn at<'a, 'r>(routine: &'a Routine<'r>, ins: &'a Instr, pc: u16) -> At<'a, 'r> {
    At { routine, ins, pc }
}

impl Exec<'_> {
    /// Runs an op no `step` arm names: its family's (`game_end`, `turns`,
    /// `status`, `delay`, `query`, `token_ops`, `exchange`, or `choice` for
    /// the Choose frame's ops), else the mana family's, which ends the
    /// routine `Unsupported`.
    pub(super) fn family_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: At<'_, '_>,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let At { routine, ins, pc } = at;
        let at = &At { routine, ins, pc };
        match ins.op {
            Opcode::WinGame | Opcode::DrawGame | Opcode::Restart => {
                self.game_end_step::<J, L, G, C>(g, d, log, chance, at)?;
            }
            Opcode::AddTurn
            | Opcode::AddStep
            | Opcode::SkipNext
            | Opcode::EndTurn
            | Opcode::EndCombat
            | Opcode::EnterAttacking
            | Opcode::RemoveFromCombat => {
                return self.turns_step::<J, L, G, C>(g, d, log, chance, at);
            }
            Opcode::EnterBlocking => self.enter_blocking_step(g, d, at)?,
            // CR 509.1h: an unblocked attacker becomes blocked.
            Opcode::BecomeBlocked => self.become_blocked_step(g, at)?,
            // CR 508.7: choose again what an attacking creature attacks.
            Opcode::Reselect => self.reselect_step(g, d, at)?,
            Opcode::PhaseOut
            | Opcode::PhaseIn
            | Opcode::PhaseAll
            | Opcode::Designate
            | Opcode::Undesignate => {
                self.status_step::<J, L, G, C>(g, d, log, chance, at)?;
            }
            // CR 701.14a: each of some tokens fights a different object (`fight`).
            Opcode::CollectNext | Opcode::FightEach => {
                self.fight_step::<J, L, G>(g, d, log, ins, pc)?;
            }
            // CR 702.75a, 607.2a, 305.2, 118.9: hideaway and the hidden card.
            Opcode::Hideaway | Opcode::Hidden => self.hideaway_step::<G>(g, d, at)?,
            // CR 305.1, 601.3: a this-turn play permission on one graveyard card.
            Opcode::MayPlay => self.may_play_step(g, at)?,
            // CR 601.3, 611.2a: a permission of the program's on one card.
            Opcode::Permit => self.permit_step(g, at)?,
            // CR 607.2a: the cards an ability's source linked.
            Opcode::LinkedSet => self.linked_set_step::<J, L, G>(g, d, log, at)?,
            // CR 707.2: an object's copiable values (CORE-4).
            Opcode::CopyValue => self.copy_value_step(g, d, at)?,
            Opcode::TakeTop | Opcode::CopyCard | Opcode::CopyOfCard => {
                self.set_step::<J, L, G>(g, d, log, routine, ins, pc)?
            }
            // The set family's; a random order draws from `chance` (CR 401.4).
            Opcode::MoveSet => self.move_set_step::<J, L, G, C>(g, d, log, chance, at)?,
            Opcode::Delay | Opcode::Reflex => {
                self.delay_step::<J, L, G, C>(g, d, log, chance, at)?;
            }
            Opcode::Unearth => self.unearth_step::<J, L, G>(g, d, log, at)?,
            // CR 701.19a: a regeneration shield; CR 113.10, 611.2c: the keywords that the objects of a set
            // have now, for the effect that gives them (`effect`).
            Opcode::Regenerate | Opcode::KeywordsOf => self.effect_step(g, d, routine, ins, pc)?,
            // CR 701.19c: a destroy no regeneration shield replaces.
            Opcode::DestroyNoRegen => {
                self.destroy_no_regen_step::<J, L, G, C>(g, d, log, chance, at)?
            }
            // CR 601.2, 305.1: exile the top cards, playable for a time (M1P impulse lane).
            Opcode::ImpulseExile => self.m1p_impulse_step::<J, L, G>(g, d, log, at)?,
            // CR 701.20, 401.4: look at the top cards and take some (M1P look lane).
            Opcode::LookArrange => self.m1p_look_step(at, Opcode::LookArrange)?,
            // CR 500.8, 506.1: an additional combat phase (M1P combat lane).
            Opcode::AddCombat => self.m1p_combat_step(g, at)?,
            // CR 701.14a: two objects fight (M1P fight lane).
            Opcode::Fight => self.m1p_fight_step(at, Opcode::Fight)?,
            // CR 614.1a: exile instead of dying this turn (M1P created lane).
            Opcode::DieExile => self.m1p_created_step(at, Opcode::DieExile)?,
            // CR 603.7, 610.3: return at the next end step (M1P delayed lane).
            Opcode::ReturnEndStep => self.m1p_delayed_step(at, Opcode::ReturnEndStep)?,
            // CR 701.4, 118.8: choose a card from a hand (M1P choose lane).
            Opcode::ChooseFromHand => self.m1p_choose_step(at, Opcode::ChooseFromHand)?,
            // CR 702.143a, 116.2h: foretell's face-down exile.
            Opcode::Foretell => self.foretell_step(g, at)?,
            // CR 702.170a, 116.2k: plot's face-up exile.
            Opcode::Plot => self.plot_step(g, at)?,
            // CR 701.49: venture into the dungeon.
            Opcode::Venture => self.venture_step(g, at)?,
            // CR 701.51b: the card an "open an Attraction" puts onto the battlefield.
            Opcode::OpenAttraction => self.open_attraction_step(g, at)?,
            // CR 123.3: which sticker, where its word goes, and the sticker on the object.
            o if super::sticker::OPS.contains(&o) => self.sticker_step(g, d, at)?,
            // CR 611.2a, 305.2: a player rule until end of turn.
            Opcode::GrantRule => self.grant_rule_step(g, at)?,
            // CR 603.2h: the once-each-turn action's test and its record.
            Opcode::OnceTaken | Opcode::OnceMark => self.once_step(g, at)?,
            // CR 101.4: a secret answer leaves the register for the resolving object; all are shown at once.
            Opcode::HideAnswer | Opcode::RevealAnswers => self.secret_step(g, at)?,
            Opcode::Resolved => self.resolved_step(g, at)?,
            // CR 508.1d, 611.2a: the seat's creatures attack the object during its next turn.
            Opcode::AttackNextTurn => self.attack_next_turn_step(g, at)?,
            // CR 601.2c, 107.3, 608.2b: the X-bounded target word's picks.
            Opcode::RunWord => self.run_word_step::<J, L, G>(g, d, log, at)?,
            Opcode::RunShare => self.run_share_step(g, at)?,
            // CR 701.65a: exile the permanent for its owner to cast for {2}.
            Opcode::Airbend => self.airbend_step(g, at)?,
            Opcode::HasSubtype
            | Opcode::NameShares
            | Opcode::NameDiffers
            | Opcode::NamesDistinct
            | Opcode::CountDistinct
            | Opcode::BasePt
            | Opcode::WasSorceryTiming
            | Opcode::TargetCount
            | Opcode::TargetsAny
            | Opcode::TargetsOnly
            | Opcode::SoleTarget
            | Opcode::Link
            | Opcode::Note
            | Opcode::Reveal
            | Opcode::LookAt => self.query_step::<J, L, G, C>(g, d, log, chance, at)?,
            // CR 400.7, 400.7e: the object the trigger's subject became.
            Opcode::Follow => self.follow_step(g, ins, pc)?,
            // CR 701.42a-c, 713.6: exile pair and enter as one melded pile.
            Opcode::Meld => self.meld_step::<J, L, G, C>(g, d, log, chance, at)?,
            Opcode::CreateEmblem | Opcode::Manifest => {
                self.token_ops_step::<J, L, G, C>(g, d, log, chance, at)?;
            }
            Opcode::ExchangeControl => {
                self.exchange_step::<J, L, G, C>(g, d, log, chance, at)?;
            }
            Opcode::ChooseObj | Opcode::ChooseHand => {
                self.choose_obj_step::<J, L, G>(g, d, log, routine, ins, pc)?
            }
            Opcode::ChooseObjs => self.choose_objs_step::<J, L, G>(g, d, log, routine, ins, pc)?,
            Opcode::ChooseSeat => self.choose_seat_step(g, routine, ins, pc)?,
            Opcode::Target | Opcode::ChooseNumber | Opcode::ChooseValue => {
                self.choice_step(g, d, routine, ins, pc)?
            }
            // CR 608.2c, 701.20: a card picked at random from a hand (`choice::random`).
            Opcode::ChooseRandom => self.choose_random_step::<J, L, G, C>(g, d, log, chance, at)?,
            _ => self.mana_step(g, d, routine, ins, pc)?,
        }
        Ok(None)
    }
}

/// Ops that keep their own resume state in `iter`/`aux` (or end the turn): a suspension
/// restarts them through `step`, never through `restart`.
#[inline]
pub(super) fn resumes_itself(op: Opcode) -> bool {
    matches!(
        op,
        Opcode::Draw
            | Opcode::Manifest
            | Opcode::Meld
            | Opcode::EndTurn
            | Opcode::EndCombat
            | Opcode::Reselect
            | Opcode::Venture
    )
}
