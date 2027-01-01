//! `Program::rare`: the word is read off the program's own methods unless the
//! program keeps its own, and a forwarder passes the word through.

gx_alloc::install!();

use gx_prog::dungeon::Dungeon;
use gx_prog::player_rule::{PlayerRule, kind, whom};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{self, assemble};
use gx_prog::rare;
use gx_prog::spell::{Ability, Pips, Spell};
use gx_view::ce::part::{CardMasks, Face, NoProgram, Part, Program, Static};

/// A program with a named dungeon, a Saga, madness and a triggered mana ability, by its methods alone.
struct Some4(Vec<Dungeon>);

impl Program for Some4 {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn dungeons(&self) -> &[Dungeon] {
        &self.0
    }
    fn has_sagas(&self) -> bool {
        true
    }
    fn has_madness(&self) -> bool {
        true
    }
    fn has_mana_trigger(&self) -> bool {
        true
    }
}

/// A program that keeps a word of its own, whatever its methods say.
struct Kept;

impl Program for Kept {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn rare(&self) -> u32 {
        rare::SIEGE
    }
}

#[test]
fn a_program_without_rare_parts_says_only_what_it_cannot_tell() {
    assert_eq!(NoProgram.rare(), rare::STATE | rare::EXCESS);
}

#[test]
fn the_word_has_a_bit_for_each_part_the_methods_report() {
    let named = Dungeon::new(9, &[0b10, 0]).expect("a dungeon").only_by_name();
    let p = Some4(vec![named]);
    let named = rare::DUNGEON | rare::NAMED;
    let want = rare::STATE | rare::EXCESS | named | rare::SAGA | rare::MADNESS | rare::MANA_TRIGGER;
    assert_eq!(p.rare(), want);
    let free = Some4(vec![Dungeon::new(9, &[0b10, 0]).expect("a dungeon")]);
    assert_eq!(free.rare() & rare::NAMED, 0);
    assert_ne!(free.rare() & rare::DUNGEON, 0);
}

#[test]
fn a_kept_word_wins_and_a_forwarder_passes_it() {
    assert_eq!(Kept.rare(), rare::SIEGE);
    let r: &dyn Program = &&Kept;
    assert_eq!(r.rare(), rare::SIEGE);
    assert_eq!(Kept.rare_scan(), rare::STATE | rare::EXCESS);
}

/// A program whose card 70, face 1, has one player rule; `masked` is whether it says which cards
/// have rules.
struct Rules {
    rule: [PlayerRule; 1],
    masked: bool,
}

static CARD_70: [u64; 2] = [0, 1 << 6];

impl Program for Rules {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_player_rules(&self) -> bool {
        true
    }
    fn player_rules(&self, card: u16, face: u8) -> &[PlayerRule] {
        if (card, face) == (70, 1) {
            &self.rule
        } else {
            &[]
        }
    }
    fn card_masks(&self) -> Option<CardMasks<'_>> {
        self.masked.then(|| CardMasks {
            player_rules: &CARD_70,
            ..CardMasks::default()
        })
    }
}

#[test]
fn the_word_has_the_cast_ban_bit_for_a_ban_and_no_other_player_rule() {
    let of = |kind, masked| {
        let rule = [PlayerRule {
            kind: kind | whom::OPPONENTS,
            ..PlayerRule::NONE
        }];
        let word = Rules { rule, masked }.rare();
        // Its cards' own rules bring the bit, none that an effect gives: the two bits agree.
        let printed = word & rare::PRINTED_BAN != 0;
        assert_eq!(printed, word & rare::CAST_BAN != 0);
        printed
    };
    assert!(of(kind::CANT_CAST, true));
    assert!(!of(kind::FLASH_FOR, true));
    // A program that does not say which cards have rules cannot say it has none of these.
    assert!(of(kind::FLASH_FOR, false));
}

#[test]
fn the_word_has_the_skip_step_bit_for_a_skip_and_no_other_player_rule() {
    let of = |kind, masked| {
        let n = gx_prog::player_rule::skip::encode(2);
        let rule = [PlayerRule {
            kind,
            n,
            ..PlayerRule::NONE
        }];
        Rules { rule, masked }.rare() & rare::SKIP_STEP != 0
    };
    assert!(of(kind::SKIP_STEP, true));
    assert!(!of(kind::FLASH_FOR, true));
    assert!(!of(kind::CANT_CAST, true));
    assert!(of(kind::FLASH_FOR, false));
}

#[test]
fn the_word_has_the_wide_rule_bit_for_a_rule_that_binds_more_than_its_controller() {
    let of = |kind, masked| {
        let rule = [PlayerRule {
            kind,
            ..PlayerRule::NONE
        }];
        Rules { rule, masked }.rare() & rare::WIDE_RULE != 0
    };
    assert!(of(kind::HAND_SIZE | whom::EACH, true));
    assert!(of(kind::EXTRA_LANDS | whom::OPPONENTS, true));
    assert!(!of(kind::HAND_SIZE, true));
    // The readers of bans, skipped steps and shown cards look at every permanent themselves.
    for own in [kind::CANT_CAST, kind::SKIP_STEP, kind::SHOWN] {
        assert!(!of(own | whom::EACH, true));
    }
    assert!(of(kind::HAND_SIZE, false));
}

#[test]
fn the_word_has_the_cost_instead_bit_for_such_a_cost_and_no_other_player_rule() {
    let of = |kind, masked| {
        let rule = [PlayerRule {
            kind,
            ..PlayerRule::NONE
        }];
        Rules { rule, masked }.rare() & rare::COST_INSTEAD != 0
    };
    assert!(of(kind::COST_INSTEAD, true));
    assert!(!of(kind::PLAY_LIMITED, true));
    assert!(of(kind::PLAY_LIMITED, false));
}

/// A program in which `ops` is the text of an ability that a card gives another object, served by its
/// routine only, or of a spell; `masked` is whether it has [`Program::card_masks`].
struct Picks {
    ops: [Op; 2],
    given: bool,
    masked: bool,
}

impl Picks {
    fn text(&self) -> Spell<'_> {
        Spell {
            ops: &self.ops,
            ..Spell::EMPTY
        }
    }
}

impl Program for Picks {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        (routine == 70 && !self.given).then(|| self.text())
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == 0x4070 && self.given).then(|| Ability {
            cost: Pips::default(),
            tap: false,
            mana: false,
            effect: self.text(),
            costs: &[],
            identity: 0,
            zone: 0,
            any_player: false,
        })
    }
    fn card_masks(&self) -> Option<CardMasks<'_>> {
        self.masked.then(|| CardMasks {
            player_rules: &[0; 2],
            ..CardMasks::default()
        })
    }
}

/// CR 609.7a, 113.10: the word is asked of every text, one of an ability that is given included; a shield
/// of a source the text itself names asks nobody.
#[test]
fn the_word_has_the_source_pick_bit_for_a_shield_of_a_chosen_source() {
    let of = |form: u16, given, masked| {
        let mut ops = [Op::ZERO; 2];
        assemble(&format!("SHIELD #0, r1, #{form}\nRET"), &mut ops).expect("the text");
        Picks { ops, given, masked }.rare() & rare::SOURCE_PICK != 0
    };
    let red = 1 << op::SHIELD_PROPS_SHIFT;
    for form in [
        op::SHIELD_ONCE_SOURCE,
        op::SHIELD_ONCE_SOURCE_ANY | red,
        op::SHIELD_ONCE_SOURCE_YOU,
        op::SHIELD_ONCE_SOURCE_ANY_YOU,
    ] {
        for given in [false, true] {
            assert!(of(form, given, true), "{form:#x}, given: {given}");
        }
        assert!(!of(form, false, false), "{form:#x}: nothing says which cards there are");
    }
    assert!(!of(0, false, true));
}

/// CR 601.3: a rule that lets a player play cards from exile brings its bit, any other rule does not.
#[test]
fn the_word_has_the_exile_bit_for_a_permission_over_exile() {
    let of = |kind, masked| {
        let rule = [PlayerRule {
            kind,
            ..PlayerRule::NONE
        }];
        Rules { rule, masked }.rare() & rare::PLAY_EXILE != 0
    };
    assert!(of(kind::PLAY_FROM_EXILE, true));
    assert!(!of(kind::PLAY_FROM_TOP, true));
    assert!(of(kind::PLAY_FROM_TOP, false));
}
