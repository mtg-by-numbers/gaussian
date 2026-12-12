/// CR 704.5d: a token in a zone other than the battlefield.
pub const TOKEN_GONE: usize = 0;
/// CR 704.5e: a copy of a spell off the stack, or of a card off the
/// stack and the battlefield.
pub const COPY_GONE: usize = 1;
/// CR 704.5f: a creature with toughness 0 or less.
pub const TOUGHNESS: usize = 2;
/// CR 704.5g: a creature with lethal damage marked.
pub const LETHAL: usize = 3;
/// CR 704.5h: a creature dealt damage by a deathtouch source.
pub const DEATHTOUCH: usize = 4;
/// CR 704.5i: a planeswalker with 0 loyalty.
pub const LOYALTY: usize = 5;
/// CR 704.5w, 310.8: a non-Siege battle with no defense counters.
pub const DEFENSE: usize = 12;
/// CR 704.5v, 310.7: a Siege battle with no defense counters (the `Sba` frame
/// filters out any Siege that is the source of a pending or stack trigger).
pub const SIEGE_DEFENSE: usize = 16;
/// CR 704.5j: two or more legendary permanents of one name and controller.
pub const LEGEND: usize = 6;
/// CR 704.5h, 702.2b: a creature whose status holds the deathtouch mark,
/// indestructible or not and whether or not [`DEATHTOUCH`] is also set. The
/// check consumes the mark (`DeathtouchSeen`), so a later check destroys only
/// on damage dealt since. It has its own index, the 24th set.
pub const DEATHTOUCH_SEEN: usize = 23;
/// CR 704.5k, 205.4f: a world permanent other than the newest (all of them
/// on a tie for the newest). A group check like [`LEGEND`], rebuilt by the
/// `world` module.
pub const WORLD: usize = 7;
/// CR 704.5m: an Aura attached illegally or to nothing.
pub const AURA: usize = 8;
/// CR 704.5n: an Equipment or Fortification attached illegally.
pub const EQUIPMENT: usize = 9;
/// CR 704.5p: a battle, a creature or a non-attachment attached to something.
pub const UNATTACHABLE: usize = 10;
/// CR 704.5q: +1/+1 and -1/-1 counters on one permanent.
pub const COUNTERS: usize = 11;
/// CR 704.5x, 310.11: a battle with no protector (or whose protector left the game).
pub const PROTECTOR_NONE: usize = 18;
/// CR 704.5y, 310.11, 310.12a: a battle whose protector cannot be its protector.
pub const PROTECTOR_ILLEGAL: usize = 19;
/// CR 704.5z: a Role attached to a permanent that also has a newer Role
/// controlled by the same player attached to it.
pub const ROLE: usize = 20;
/// CR 704.6d, 903.9a: a commander put into a graveyard or exile since
/// the last check (its owner's pending-return bit is set).
pub const COMMANDER_RETURN: usize = 21;
/// CR 704.5s, 715.4: a Saga with a chapter ability whose lore count has reached
/// its final chapter number (the `Sba` frame filters out any Saga that is the
/// source of a pending or stacked chapter ability).
pub const SAGA_FINAL: usize = 13;
/// CR 702.179a: a phased-in, face-up battlefield permanent with Start your
/// engines! whose live controller currently has no speed (`speed == 0`).
pub const START_ENGINES: usize = 17;
/// CR 704.5t, 309.6: a dungeon in the command zone whose owner's venture marker
/// is on its bottom room (the `Sba` frame filters out any dungeon that is the
/// source of a pending or stacked room ability).
pub const DUNGEON_DONE: usize = 14;
