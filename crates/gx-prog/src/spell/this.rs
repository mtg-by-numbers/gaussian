//! `gx-prog::spell::this`: which object a trigger's event must name, relative to its
//! source (CR 109.2, 603.6a), and the row's other flag bits (`ONCE_EACH_TURN`,
//! `BATCH`, `GROUP`, ...).

/// Any object the filter accepts.
pub const ANY: u8 = 0;
/// The source itself ("when this creature enters").
pub const SOURCE: u8 = 1;
/// Any object but the source ("another").
pub const OTHER: u8 = 2;
/// Mask of the object relation (`ANY`, `SOURCE`, `OTHER`).
pub const RELATION_MASK: u8 = 0x03;
/// An enter row (`On::Enter`) that hears only an object put onto the battlefield from the zone its filter
/// names, "enters from a graveyard" (CR 603.6a). The engine reads the zone from the move; the rest of the
/// filter is tested as the object is on the battlefield.
pub const FROM_ZONE: u8 = 0x04;
/// A cast row (`On::Cast`) of an ability a permanent gives to the spells it
/// hears (CR 113.7, 702.85a): the pending ability's source is the spell cast,
/// not the permanent that lists the row. It shares a bit with
/// [`FROM_ZONE`] (only on `On::Enter`) and [`EXCESS`] (only on
/// `On::Damage`): every test of this bit also checks `On::Cast`.
pub const SPELL_SOURCE: u8 = 0x04;
/// A damage row (`On::Damage`) that hears only the damage a recipient is
/// dealt beyond its lethal damage, read over the whole event batch (CR 120.10);
/// its event amount is that excess. It shares a bit with [`FROM_ZONE`],
/// which only an enter row carries.
pub const EXCESS: u8 = 0x04;
/// A graveyard row (`On::ToGraveyard`) for Haunt on an instant or sorcery
/// (CR 702.55a): hears the card only when put into a graveyard from the stack
/// as it resolves (`Cause::Resolve`, `ev.b == 0`), never when countered or
/// fizzled. Shares `0x04` with [`FROM_ZONE`] (`On::Enter`), [`SPELL_SOURCE`]
/// (`On::Cast`), [`EXCESS`] (`On::Damage`) and [`FOR_MANA_TAPPER`]
/// (`On::Tapped`): every test also checks `On::ToGraveyard`.
pub const HAUNT_RESOLVE: u8 = 0x04;
/// "This ability triggers only once each turn" (CR 603.2h) on a row that
/// is not a counters-put row (that row carries its own mark): once it
/// has triggered in a turn, its later events that turn are spent, and
/// several events of one batch trigger it once.
pub const ONCE_EACH_TURN: u8 = 0x08;
/// A damage row (`On::Damage`) triggers once per recipient of a batch,
/// for every source that passes its test (CR 603.2, 510.2, 120.3), not
/// once per source and recipient; its event amount is the sum.
pub const PER_RECIPIENT: u8 = 0x20;
/// An attack row (`On::Attacks`) with [`BATCH`] triggers once for each player
/// the declaration attacks, not once a declaration (CR 508.3b, 603.2c): it
/// reuses this bit as `FOR_MANA` does on a tap row, so every test of it also
/// checks the row's `On`. Without [`BATCH`] it changes nothing but whom the row names: the
/// player attacked, not the attacker's controller (CR 508.3a, 603.2).
pub const PER_PLAYER: u8 = PER_RECIPIENT;
/// A damage row (`On::Damage`) triggers once per source of a batch, for
/// every recipient that passes its test (CR 603.2, 603.2c, 510.2, 120.3),
/// not once per source and recipient; its event amount is the sum. It shares
/// a bit with [`CYCLE`] (only on `On::Discard`) and a counters-put row's mark
/// (only on `On::Enter`): every test of this bit also checks `On::Damage`.
pub const PER_SOURCE: u8 = 0x10;
/// A "tapped for mana" row (CR 106.12a) carried on `On::Tapped`: the
/// trigger hears a mana ability with `{T}` in its cost being activated
/// (605.1b) and resolves at once, with no stack (605.4a), so
/// `gx-core::control::activate::mana_trigger` runs it and the ordinary
/// tap-trigger path never matches it. `gx-view::trig_index` keys it in
/// the `Tap` bucket with the mana type it needs produced (a trigger's
/// qualifier), which only `{C}` lowers today.
///
/// It reuses [`PER_RECIPIENT`], the damage row's bit, on a `Tap` row —
/// which no damage row is — as `gx-compile::layout::counters` reuses it
/// for a `-1/-1` counters row: every test of this bit also tests
/// `On::Tapped`.
pub const FOR_MANA: u8 = PER_RECIPIENT;
/// A [`FOR_MANA`] row that hears a tap for any mana type, "whenever a land is
/// tapped for mana" (CR 106.12a), and adds its routine's constant mana for the
/// player who tapped, "its controller" (CR 605.4a). It shares a bit with
/// [`FROM_ZONE`], [`SPELL_SOURCE`] and [`EXCESS`] (other rows only): every
/// test of it also tests `On::Tapped`.
pub const FOR_MANA_TAPPER: u8 = 0x04;
/// The `trig_index` qualifier of a [`FOR_MANA_TAPPER`] row: it hears every mana
/// type, so it names none (past the types of `gx_state::event::mana`).
pub const MANA_ANY: u8 = 15;

/// The qualifier of a "tapped for mana" row with `this`: [`MANA_ANY`] for a
/// [`FOR_MANA_TAPPER`] row, else `own`, the one type it hears.
pub const fn qualifier(this: u8, own: u8) -> u8 {
    if this & FOR_MANA_TAPPER != 0 {
        MANA_ANY
    } else {
        own
    }
}
/// A discard row (`On::Discard`) that hears only a card discarded to pay
/// a cycling cost, "when you cycle this card" (CR 702.29c). Without it
/// the row is "cycles or discards", which a cycled card triggers once
/// (CR 702.29d). It shares a bit with [`PER_SOURCE`] (only on `On::Damage`)
/// and a counters-put row's mark (only on `On::Enter`), neither of which is
/// a discard row.
pub const CYCLE: u8 = 0x10;
/// A cast row (`On::Cast`) whose event amount is the X announced for the spell cast
/// (CR 107.3e, 601.2b), not the number of spells cast this turn (CR 702.40a). It shares a
/// bit with [`PER_SOURCE`] (only on `On::Damage`), [`CYCLE`] (only on `On::Discard`) and a
/// counters-put row's mark (only on `On::Enter`): every test of it also tests `On::Cast`.
pub const SPELL_X: u8 = 0x10;
/// A cast row (`On::Cast`) with [`SPELL_SOURCE`] whose ability is cascade: the spell it hears has
/// cascade (CR 702.85a, 113.10); or a spell's own row of a cascade that it has under a condition
/// (CR 113.6). It shares a bit with [`PER_RECIPIENT`] and [`FOR_MANA`] (other rows only): every test of it also tests `On::Cast`.
pub const GIVES_CASCADE: u8 = 0x20;
/// A cast row (`On::Cast`, without [`SPELL_SOURCE`] and with [`ANY`] relation) whose event amount
/// is the number of instant and sorcery spells cast before the triggering spell this turn
/// (CR 601.2i, 608.2h): by every player when [`SPELL_X`] is clear, or by the trigger's controller
/// alone when [`SPELL_X`] is also set. Shares bit 0x20 with [`GIVES_CASCADE`], which requires
/// [`SPELL_SOURCE`] or [`SOURCE`].
pub const INSTANT_SORCERY_BEFORE: u8 = 0x20;
/// "One or more" batch trigger (CR 603.2c): fires once per event batch.
pub const BATCH: u8 = 0x40;
/// Batch trigger whose routine reads `ObjSet::EventGroup` (CR 603.2c):
/// collect matching members in the batch and carry the group to `Resolve`.
pub const GROUP: u8 = 0x80;
