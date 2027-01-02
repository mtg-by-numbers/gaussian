//! Game-end and mana-pool folds: `GameOver`, `Restart` (13-seat-header
//! `winners` and `flags.game_over`) and `EmptyPool` (01-seat `mana_pool`).

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    /// `GameOver` (CR 104.2): `b` is the winners' seat mask, empty on a draw
    /// (CR 104.4a). Sets `winners` and `flags.game_over`; a game that is
    /// already over cannot end again. What lies face down is revealed (CR 708.9).
    pub(super) fn fold_game_over(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::GameOver;
        let all = (1u32 << self.n) - 1;
        let flags = self.header.seat_fields[header_at::FLAGS];
        if ev.b & !all != 0 || flags & verify::GAME_OVER != 0 {
            return Err(EmitError::BadOperand(k));
        }
        self.save_header(header_at::WINNERS, 1, ev.batch)?;
        self.save_header(header_at::FLAGS, 1, ev.batch)?;
        self.reveal_down(ev.batch)?;
        self.header.seat_fields[header_at::WINNERS] = ev.b as u8;
        self.header.seat_fields[header_at::FLAGS] = flags | verify::GAME_OVER;
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `Restart` (CR 728): the header's end-of-game fields return to a game
    /// in progress, `winners` empty and `flags.game_over` clear. The rest of
    /// a restart is the events that rebuild the game.
    pub(super) fn fold_restart(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        self.save_header(header_at::WINNERS, 1, ev.batch)?;
        self.save_header(header_at::FLAGS, 1, ev.batch)?;
        self.header.seat_fields[header_at::WINNERS] = 0;
        self.header.seat_fields[header_at::FLAGS] &= !verify::GAME_OVER;
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `EmptyPool` (CR 500.4, 106.4): the seat's mana pool, every unit and
    /// rider, becomes empty.
    #[inline]
    pub(super) fn fold_empty_pool(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let s = self.seat(ev, K::EmptyPool)?;
        let len = seat_at::COMMANDER - seat_at::MANA_POOL;
        self.save_seat(s, seat_at::MANA_POOL, len, ev.batch)?;
        if let Some(seat) = self.seats.get_mut(s) {
            seat.mana_pool = [0; 64];
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }
}
