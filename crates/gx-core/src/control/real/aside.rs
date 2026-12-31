//! `gx-core::control::real::aside`: the working memory of a listing that a real step must neither
//! read nor change, set aside while a trial runs.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md) "Real steps inside a listing".

use super::*;
use crate::control::activate::{HandFor, Left, held::Held};

/// The built views, in dependency order: a trial leaves those stale that it read.
pub(super) const VIEWS: [ViewId; 5] = [
    ViewId::Ce,
    ViewId::Chars,
    ViewId::TrigIndex,
    ViewId::ReplIndex,
    ViewId::SbaCand,
];

/// What `Env` and `Ctx` hold for the listing that asks.
pub(super) struct Aside<'e> {
    /// The posed list: a nested listing would write over it.
    legal: &'e mut [u32],
    tag: [u8; 16],
    memo: (u8, u32, u8),
    judge: (bool, bool),
    hand_for: HandFor,
    hand_kept: Option<Held>,
    option_for: Option<(u16, u16)>,
    read: (bool, bool, gx_state::event::chars_field::FieldMask, bool),
    left_out: Left,
    helpers: u32,
    approx: u32,
    coupled: [u16; 2],
    forage: (bool, bool),
    asks: u64,
    kept: Option<crate::control::cast::autopay::kept::Kept>,
    could: Option<activate::could_board::Board>,
    asked: Option<activate::could_board::Asked>,
    cost_x: i16,
    cost_giver: u32,
    x_value: u8,
    ban_for: Option<crate::control::cast::ban::Asked>,
}

impl<'e> Aside<'e> {
    /// Takes it, and leaves what holds outside a listing.
    pub(super) fn take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, 'e, J, L, G, C>,
    ) -> Self {
        use core::mem::{replace, take};
        let env = &mut *cx.env;
        Self {
            legal: take(&mut env.legal),
            tag: *env.legal_tag,
            memo: take(&mut env.listing_memo),
            judge: env.judge.aside(),
            hand_for: replace(&mut env.hand_for, HandFor::Frame),
            hand_kept: env.hand_kept.take(),
            option_for: env.option_for.take(),
            read: (
                take(&mut env.cond_read),
                take(&mut env.cond_always),
                take(&mut env.cond_fields),
                take(&mut env.step_read),
            ),
            left_out: replace(&mut env.left_out, Left::NONE),
            helpers: replace(&mut env.helpers, u32::MAX),
            approx: env.mana_approx,
            coupled: take(&mut env.coupled_seen),
            forage: (take(&mut env.forage_off), take(&mut env.forage_took)),
            asks: cx.asks,
            kept: cx.kept.take(),
            could: cx.could.take(),
            asked: cx.asked.take(),
            cost_x: replace(&mut cx.cost_x, gx_prog::filter::X_UNANNOUNCED),
            // The trial is a step of the payment that takes it, so it goes on reading it.
            cost_giver: cx.cost_giver,
            x_value: take(&mut cx.x_value),
            ban_for: cx.ban_for.take(),
        }
    }

    /// Puts it back, over whatever the trial left there.
    pub(super) fn put_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, 'e, J, L, G, C>,
    ) {
        use core::mem::take;
        let env = &mut *cx.env;
        env.legal = take(&mut self.legal);
        *env.legal_tag = self.tag;
        env.listing_memo = self.memo;
        env.judge.back(self.judge);
        env.hand_for = self.hand_for;
        env.hand_kept = self.hand_kept.take();
        env.option_for = self.option_for;
        (
            env.cond_read,
            env.cond_always,
            env.cond_fields,
            env.step_read,
        ) = self.read;
        env.left_out = self.left_out;
        env.helpers = self.helpers;
        env.mana_approx = self.approx;
        env.coupled_seen = self.coupled;
        (env.forage_off, env.forage_took) = self.forage;
        cx.asks = self.asks;
        // Each holds the generations it stands on, and those only went up: it is not believed again
        // if anything it reads moved.
        cx.kept = self.kept.take();
        cx.could = self.could.take();
        cx.asked = self.asked.take();
        cx.cost_x = self.cost_x;
        cx.cost_giver = self.cost_giver;
        cx.x_value = self.x_value;
        cx.ban_for = self.ban_for.take();
    }
}

/// Pulls every view again: a listing goes on reading what it pulled before the trial. Which of them
/// were fresh does not say it: beside a condition that has to be asked again (`derive`'s `DYN`) none
/// is, though the listing pulled it.
pub(super) fn pull_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    VIEWS.into_iter().try_for_each(|v| cx.pull(v).map(|_| ()))
}
