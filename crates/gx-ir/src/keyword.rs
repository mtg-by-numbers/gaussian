//! `gx-ir::keyword`: the typed IR: keywords.
//!
//! The keywords the front end lowers: each has a signature bit (02
//! "Keyword bits") and a rules check that reads it, so expanding it is
//! setting that bit (CR 702; 02 "Keyword expansion"). The keywords with a
//! parameter (protection's colours, landwalk's land types, enchant's hosts,
//! equip's and fortify's costs) carry it; `gx-compile::mech` expands them.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::ManaCost;
use crate::filter::Relation;

/// What an Aura may enchant (CR 702.5a, 303.4a): permanents with one of
/// the card types of `types` (02-signature `types` bits, `1 << CardType`;
/// 0 is any permanent), controlled by `controller` when set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hosts {
    /// Card type bits; 0 is any permanent.
    pub types: u16,
    /// "You control" or "an opponent controls", or anyone's.
    pub controller: Option<Relation>,
}

/// The Auras a protection an Aura grants does not remove (CR 702.16n). Another protection from the
/// same quality still does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeptAuras {
    /// "This effect doesn't remove this Aura."
    Granter,
    /// "This effect doesn't remove Auras."
    All,
}

/// A keyword (CR 702) with a signature bit and an engine reader.
///
/// Not `Copy`: a protection quality is an object [filter](crate::filter::Filter),
/// which owns its subtype names (CR 702.16a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Keyword {
    /// 702.9.
    Flying,
    /// 702.17.
    Reach,
    /// 702.7.
    FirstStrike,
    /// 702.4.
    DoubleStrike,
    /// 702.2.
    Deathtouch,
    /// 702.15.
    Lifelink,
    /// 702.19.
    Trample,
    /// 702.20.
    Vigilance,
    /// 702.10.
    Haste,
    /// 702.111.
    Menace,
    /// 702.3.
    Defender,
    /// 702.12.
    Indestructible,
    /// 702.90.
    Infect,
    /// 702.80.
    Wither,
    /// 702.36.
    Fear,
    /// 702.13.
    Intimidate,
    /// 702.28.
    Shadow,
    /// 702.31.
    Horsemanship,
    /// 702.118.
    Skulk,
    /// 702.147.
    Decayed,
    /// 702.8.
    Flash,
    /// 702.11.
    Hexproof,
    /// 702.18.
    Shroud,
    /// 702.16a: protection from the colours of a mask (W U B R G, bits 0
    /// to 4).
    Protection(u8),
    /// 702.14a: landwalk for the basic land types of a mask (Plains,
    /// Island, Swamp, Mountain, Forest, bits 0 to 4).
    Landwalk(u8),
    /// 702.5a: enchant.
    Enchant(Hosts),
    /// 702.6a: equip for a mana cost.
    Equip(ManaCost),
    /// 702.67a: fortify for a mana cost.
    Fortify(ManaCost),
    /// 702.114a: devoid.
    Devoid,
    /// 702.19c: trample over planeswalkers.
    TrampleOverPlaneswalkers,
    /// 702.37a: morph (turn-face-up cost).
    Morph(Box<crate::cost::Cost>),
    /// 702.168a: disguise (turn-face-up cost; face-down spell has ward {2}).
    Disguise(Box<crate::cost::Cost>),
    /// 702.21a: ward with a mana cost.
    Ward(ManaCost),
    /// 702.21a: ward - pay N life.
    WardLife(u8),
    /// 702.164a: toxic N; instances add (702.164b).
    Toxic(u8),
    /// 702.83a: exalted.
    Exalted,
    /// 702.25a: flanking.
    Flanking,
    /// 702.174a: gift, the 601.2b option to promise an opponent a gift.
    Gift,
    /// 702.16a: protection from the objects a quality matches (CR 702.16a:
    /// a quality is a colour, a card type, a subtype, a mana value, or any
    /// other property of an object). Boxed because a filter may name a
    /// keyword ([`crate::filter::Filter::Keyword`]).
    ProtectionFrom(Box<crate::filter::Filter>),
    /// 702.16n: a granted protection that "doesn't remove" some of the Auras attached to its grantee.
    ProtectionKeeps(Box<crate::filter::Filter>, KeptAuras),
    // SEAM-LAY-1 (LAY-S1, seam 12-04)
    /// 702.155a: read ahead.
    ReadAhead,
    // SEAM-LAY-1 (LAY-P1, seam 12-04)
    /// Fuse (CR 702.102a): from a hand, both halves of this split card may be
    /// cast as one fused split spell.
    Fuse,
    /// Aftermath (CR 702.127a): this half may be cast only from its owner's
    /// graveyard, and is exiled whenever it would leave the stack if cast from
    /// a graveyard.
    Aftermath,
    // SEAM-LAY-1 (LAY-T1, seam 12-04)
    /// 702.145a: daybound.
    Daybound,
    /// 702.145a: nightbound.
    Nightbound,
    // SEAM-LAY-1 (LAY-X1, seam 12-04)
    /// 702.140a: mutate, the alternative cost to cast this creature spell
    /// merging with a non-Human creature its owner owns.
    Mutate(ManaCost),
    // SEAM-LOW-1 (seam 12-04)
    /// 702.84a: unearth, the cost to return the card from its owner's
    /// graveyard.
    Unearth(ManaCost),
    // D-FILT-1 (seam 12-04)
    /// 702.5a, 303.4a: enchant, with a restriction [`Hosts`] cannot carry
    /// ("enchant tapped creature"): what the Aura spell may target and what
    /// the Aura may enchant (303.4f, 704.5m) are the objects the filter
    /// matches. Boxed for the same reason as [`Keyword::ProtectionFrom`].
    EnchantWhere(Box<crate::filter::Filter>),
    // M1P-0b (seam M1P)
    /// 702.11d: hexproof from the objects a quality matches.
    HexproofFrom(Box<crate::filter::Filter>),
    /// 702.73a: changeling.
    Changeling,
    /// 702.105a: dethrone.
    Dethrone,
    /// 702.116a: myriad.
    Myriad,
    // Rules chunk r12 (D-LABEL): the partner abilities, which act at deck
    // construction only (CR 702.124a); `gx-compile::layout` reads them.
    /// 702.124h: partner.
    Partner,
    /// 702.124i: "partner—[text]", the text's id in [`partner_text`].
    PartnerText(u8),
    /// 702.124k: choose a Background.
    ChooseBackground,
    /// 702.124m: Doctor's companion.
    DoctorsCompanion,
    // Rules sub-orch run 27 (D-LABEL)
    /// 702.35a: madness, the cost its owner may cast it for after a discard
    /// exiles it instead of putting it into a graveyard (702.35b: an
    /// alternative cost).
    Madness(ManaCost),
    // Rules sub-orch run 31 (D-LABEL)
    /// 702.88a: rebound, on an instant or sorcery: cast from its owner's hand,
    /// it is exiled as it resolves, and at the beginning of its controller's
    /// next upkeep they may cast it from exile without paying its mana cost.
    Rebound,
    // Rules sub-orch run 28 (D-LABEL)
    /// 702.62a: suspend N, the time counters it is exiled with, and the cost
    /// its special action pays (CR 116.2f).
    Suspend(u8, ManaCost),
    // Rules chunk r29 (D-LABEL)
    /// 702.103a: bestow, the alternative cost to cast this creature card as
    /// an Aura spell with enchant creature (the card's layout is
    /// [`crate::card::Layout::Bestow`]).
    Bestow(ManaCost),
    // Rules sub-orch run 34 (D-LABEL)
    /// 702.143a: foretell, the cost its owner may cast it for from exile on a
    /// later turn after its special action (pay {2}, exile it from hand face
    /// down; CR 116.2h) foretold it.
    Foretell(ManaCost),
    // Rules sub-orch run 41 (D-LABEL)
    /// 702.170a: plot, the cost its special action pays to exile it from its
    /// owner's hand face up (CR 116.2k); a plotted card may then be cast
    /// without paying its mana cost on a later turn (702.170d).
    Plot(ManaCost),
    /// 702.26: phasing.
    Phasing,
    /// 702.61: split second.
    SplitSecond,
    /// 702.37b: megamorph (turn-face-up cost; puts a +1/+1 counter on
    /// the permanent as it is turned face up by its megamorph cost).
    Megamorph(Box<crate::cost::Cost>),
    /// 702.86a: annihilator N (whenever this creature attacks, defending player
    /// sacrifices N permanents; each instance triggers separately, 702.86b).
    Annihilator(u8),
    // #3947 Start your engines! (D-LABEL append)
    /// 702.179a: start your engines! (if you have no speed, it becomes 1 as a
    /// state-based action while you control a permanent with this ability).
    StartYourEngines,
    // #4773 Encore (append)
    /// 702.141a: encore, the cost to exile the card from its graveyard.
    Encore(ManaCost),
    // #4792 equip variants (D-LABEL append)
    /// 702.6a, 702.6c: equip with a cost that is not plain mana, with a limit
    /// on its target or on how often it is activated. `target` is the whole filter the one target must
    /// pass (a creature its controller controls, and the limit beside it); it
    /// is tested as the ability is activated and as it resolves (608.2b), and
    /// the Equipment stays attached when the creature stops passing it.
    EquipWhere {
        /// What the activation costs.
        cost: crate::cost::Cost,
        /// What the target must be.
        target: Box<crate::filter::Filter>,
        /// "Activate only once each turn" (CR 602.5b).
        once_each_turn: bool,
    },
    // #5218 (D-LABEL append): printed-keyword markers. The face's own
    // ability the keyword expands to is lowered beside them; a marker carries
    // no behaviour, only the printed word, so that the signature bit follows
    // the keyword and not the shape of an equal ability printed without it.
    /// 702.33a, 702.33c: the face prints kicker or multikicker.
    Kicker,
    /// 702.108a: the face prints prowess.
    Prowess,
    /// 702.85a: the face prints cascade.
    Cascade,
    /// 702.24a: the face prints cumulative upkeep.
    CumulativeUpkeep,
    // #4858 reconfigure (D-LABEL append)
    /// 702.151a, 702.151b: reconfigure for a mana cost: an attach to another
    /// creature you control and an unattach, each at sorcery speed, and the
    /// Equipment is not a creature while attached.
    Reconfigure(ManaCost),
    // Deck-reasons batch D (D-LABEL append): the partner ability that names its
    // partner; the deck check resolves the name against the deck's table.
    /// 702.124j: "partner with [name]", the other card's name as printed.
    PartnerWith(String),
    // #3495 (D-LABEL append)
    /// 701.49d: a dungeon only a venture that names it may begin; a free venture
    /// never offers it. The release's flag of the dungeon, never a card's name.
    VentureOnlyByName,
    // #5305 (D-LABEL append)
    /// 702.22a: banding.
    Banding,
    // #5761 dredge (D-LABEL append)
    /// 702.52a: dredge N, a replacement of the owner's draw that works from
    /// a graveyard (CR 702.52b: only with at least N cards in the library).
    Dredge(u8),
    // #3498 splice (D-LABEL append)
    /// 702.47a: splice onto a quality: as its owner casts a spell passing
    /// `onto` (a subtype, or instant or sorcery), they may reveal this card
    /// from hand and pay `cost` as an additional cost to add its text to that
    /// spell (612.10). Only a mana `cost` compiles.
    Splice {
        /// The quality of the spell this card may be spliced onto.
        onto: Box<crate::filter::Filter>,
        /// The splice cost.
        cost: Box<crate::cost::Cost>,
    },
    // #3247 curses (D-LABEL append)
    /// 702.5a, 702.5d: enchant player, or enchant opponent: the Aura's spell
    /// targets a player (303.4a) and it is attached to a player (303.4, 701.3a).
    /// `Some(Relation::Opponent)` restricts it to an opponent of the Aura's
    /// controller; `None` is any player.
    EnchantPlayer(Option<crate::filter::Relation>),
    // #6278 encore with a cost that is not plain mana (D-LABEL append)
    /// 702.141a: encore whose cost is not plain mana, such as the mana cost
    /// of the card that has it; plain mana stays [`Keyword::Encore`].
    EncoreCost(Box<crate::cost::Cost>),
    // fam-numbers (D-LABEL append)
    /// 702.21a: ward whose cost is more than plain mana or a life payment alone:
    /// "ward—discard a card", "ward—{2}, pay 2 life".
    WardCost(Box<crate::cost::Cost>),
    /// 702.94a: miracle, the cost the player who draws it as their first card of a turn and
    /// reveals it may cast it for.
    Miracle(ManaCost),
    // given abilities (D-LABEL append)
    /// The printed or given word of a keyword that no signature bit holds, as [`Self::Kicker`] marks
    /// kicker: a marker beside the abilities it stands for.
    Word(crate::filter::KeywordFamily),
    /// 702.16a: protection from each colour that is not in the colour identity of its controller's
    /// commanders (CR 903.4), which a permanent gives; from none if that player has no commander.
    ProtectionOutsideIdentity,
}

/// The ids of the "partner—[text]" abilities ([`Keyword::PartnerText`],
/// CR 702.124i): two cards pair only when their ids are equal.
pub mod partner_text {
    /// "Partner—Character select".
    pub const CHARACTER_SELECT: u8 = 1;
    /// "Partner—Father & son".
    pub const FATHER_AND_SON: u8 = 2;
    /// "Partner—Friends forever".
    pub const FRIENDS_FOREVER: u8 = 3;
    /// "Partner—Survivors".
    pub const SURVIVORS: u8 = 4;
}

impl Keyword {
    /// The keyword of an oracle-grammar `Keyword::<name>` kind.
    pub fn of(name: &str) -> Option<Self> {
        use Keyword as K;
        Some(match name {
            "Flying" => K::Flying,
            "Reach" => K::Reach,
            "FirstStrike" => K::FirstStrike,
            "DoubleStrike" => K::DoubleStrike,
            "Deathtouch" => K::Deathtouch,
            "Lifelink" => K::Lifelink,
            "Trample" => K::Trample,
            "Vigilance" => K::Vigilance,
            "Haste" => K::Haste,
            "Menace" => K::Menace,
            "Defender" => K::Defender,
            "Indestructible" => K::Indestructible,
            "Infect" => K::Infect,
            "Wither" => K::Wither,
            "Fear" => K::Fear,
            "Intimidate" => K::Intimidate,
            "Shadow" => K::Shadow,
            "Horsemanship" => K::Horsemanship,
            "Skulk" => K::Skulk,
            "Decayed" => K::Decayed,
            "Flash" => K::Flash,
            "Hexproof" => K::Hexproof,
            "Shroud" => K::Shroud,
            "Devoid" => K::Devoid,
            "TrampleOverPlaneswalkers" => K::TrampleOverPlaneswalkers,
            "Exalted" => K::Exalted,
            "Flanking" => K::Flanking,
            "Phasing" => K::Phasing,
            _ => return None,
        })
    }
}
