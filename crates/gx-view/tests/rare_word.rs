//! `Program::rare`: the word is read off the program's own methods unless the
//! program keeps its own, and a forwarder passes the word through.

gx_alloc::install!();

use gx_prog::dungeon::Dungeon;
use gx_prog::player_rule::{PlayerRule, ban, kind};
use gx_prog::rare;
use gx_view::ce::part::{CardMasks, Face, NoProgram, Part, Program, Static};

/// A program with a named dungeon, a Saga and madness, by its methods alone.
struct Some3(Vec<Dungeon>);

impl Program for Some3 {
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
fn a_program_without_rare_parts_says_only_that_it_cannot_tell_state_triggers() {
    assert_eq!(NoProgram.rare(), rare::STATE);
}

#[test]
fn the_word_has_a_bit_for_each_part_the_methods_report() {
    let named = Dungeon::new(9, &[0b10, 0]).expect("a dungeon").only_by_name();
    let p = Some3(vec![named]);
    let want = rare::STATE | rare::DUNGEON | rare::NAMED | rare::SAGA | rare::MADNESS;
    assert_eq!(p.rare(), want);
    let free = Some3(vec![Dungeon::new(9, &[0b10, 0]).expect("a dungeon")]);
    assert_eq!(free.rare() & rare::NAMED, 0);
    assert_ne!(free.rare() & rare::DUNGEON, 0);
}

#[test]
fn a_kept_word_wins_and_a_forwarder_passes_it() {
    assert_eq!(Kept.rare(), rare::SIEGE);
    let r: &dyn Program = &&Kept;
    assert_eq!(r.rare(), rare::SIEGE);
    assert_eq!(Kept.rare_scan(), rare::STATE);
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
        let n = ban::OPPONENTS;
        let rule = [PlayerRule {
            kind,
            n,
            ..PlayerRule::NONE
        }];
        Rules { rule, masked }.rare() & rare::CAST_BAN != 0
    };
    assert!(of(kind::CANT_CAST, true));
    assert!(!of(kind::FLASH_FOR, true));
    // A program that does not say which cards have rules cannot say it has none of these.
    assert!(of(kind::FLASH_FOR, false));
}
