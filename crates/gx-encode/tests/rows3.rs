//! `rows/3` feature encoding and compiled-IR `CardFacts` effect bits tests.
//!
//! Covers:
//! - 16 compiled-IR `FaceFacts::effects` bits and `AbilityFacts::effects`
//! - off-battlefield printed P/T fallback (and hidden-card fence)
//! - seat summaries, ranks, and leading-opponent detection
//! - option metadata, affordability, and tactical relation flags
//! - bit-exact parity between `Rows2` + `encode_obs_v3` and fused `encode_view_v3`
//! - zero heap allocation under `gx_alloc::check::arm()`

gx_alloc::install!();

#[path = "rows3/edges.rs"]
mod edges;

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::class;
use gx_encode::facts::{CardFacts, ability_effect, effect, kind};
use gx_encode::rows::{
    ATTACHMENTS3, FRONT_V3, GAME3_DIM, NO_OBJ, NO_SEAT, OBJ3_DIM, OBJECT, OBJECT2_W, OPT3_DIM,
    OPTION2_W, OutV3, ROWS_2, ROWS_3_NAME, Rows2, RowsVersion, SEAT, SEAT2_W, SEAT3_DIM,
    encode_obs_v3, encode_view_v3,
};
use gx_encode::view::{Board, Pending, SeatView};
use gx_encode::{Out, SeatEncoder};
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::{Arg, Ctx, Instr, Opcode, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, On, Spell, Target, Timing, Trigger, leg};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{Event, emit, mana};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program, Static, zone_bit};
use gx_view::chars::kw;
use gx_view::sba_cand::counter;

fn op(code: Opcode, a: Arg, b: Arg, c: Arg) -> Op {
    Instr::new(code, a, b, c).encode().expect("encodes")
}

/// Minimal synthetic program covering all 16 compiled-IR effect bits.
struct SynthProg {
    ops_draw: [Op; 1],
    ops_wipe: [Op; 2],
    ops_ramp_spell: [Op; 2],
    ops_token: [Op; 1],
    ops_drain_gain: [Op; 2],
    ops_buff: [Op; 1],
    ops_mill: [Op; 1],
    ops_reanimate: [Op; 1],
    ops_extra_turn: [Op; 1],
    ops_mana: [Op; 1],
    ops_destroy: [Op; 1],
    tgt_gy: [Target; 1],
    legs_pw_plus: [Leg; 1],
    legs_pw_minus: [Leg; 1],
    legs_sac_life: [Leg; 2],
    statics_one: [Static; 1],
}

impl SynthProg {
    fn new() -> Self {
        let g_word = mana::word(mana::key(0, 4, 0), 1) as u16;
        SynthProg {
            ops_draw: [op(
                Opcode::Draw,
                Arg::Ctx(Ctx::Controller),
                Arg::Imm(1),
                Arg::None,
            )],
            ops_wipe: [
                op(Opcode::ForEachObj, Arg::Reg(0), Arg::Imm(0), Arg::Imm(2)),
                op(Opcode::Destroy, Arg::Reg(0), Arg::None, Arg::None),
            ],
            ops_ramp_spell: [
                op(
                    Opcode::Search,
                    Arg::Reg(0),
                    Arg::Imm(0),
                    Arg::Ctx(Ctx::Controller),
                ),
                op(
                    Opcode::PutOntoBattlefield,
                    Arg::Reg(0),
                    Arg::Ctx(Ctx::Controller),
                    Arg::Imm(0),
                ),
            ],
            ops_token: [op(
                Opcode::CreateToken,
                Arg::Reg(0),
                Arg::Imm(1),
                Arg::Ctx(Ctx::Controller),
            )],
            ops_drain_gain: [
                op(
                    Opcode::LoseLife,
                    Arg::Ctx(Ctx::Controller),
                    Arg::Imm(2),
                    Arg::None,
                ),
                op(
                    Opcode::GainLife,
                    Arg::Ctx(Ctx::Controller),
                    Arg::Imm(2),
                    Arg::None,
                ),
            ],
            ops_buff: [op(
                Opcode::AddCounters,
                Arg::Ctx(Ctx::Source),
                Arg::Imm(u16::from(counter::PLUS_ONE)),
                Arg::Imm(1),
            )],
            ops_mill: [op(
                Opcode::Mill,
                Arg::Ctx(Ctx::Controller),
                Arg::Imm(2),
                Arg::None,
            )],
            ops_reanimate: [op(
                Opcode::PutOntoBattlefield,
                Arg::Reg(0),
                Arg::Ctx(Ctx::Controller),
                Arg::Imm(0),
            )],
            ops_extra_turn: [op(
                Opcode::AddTurn,
                Arg::Ctx(Ctx::Controller),
                Arg::None,
                Arg::None,
            )],
            ops_mana: [op(
                Opcode::AddMana,
                Arg::Ctx(Ctx::Controller),
                Arg::Imm(g_word),
                Arg::None,
            )],
            ops_destroy: [op(Opcode::Destroy, Arg::Reg(0), Arg::None, Arg::None)],
            tgt_gy: [Target::plain(zone_bit::GRAVEYARD, ty::CREATURE, false)],
            legs_pw_plus: [Leg {
                kind: leg::LOYALTY_ADD,
                n: 1,
                filter: ProgFilter::ANY,
            }],
            legs_pw_minus: [Leg {
                kind: leg::LOYALTY_REMOVE,
                n: 3,
                filter: ProgFilter::ANY,
            }],
            legs_sac_life: [
                Leg {
                    kind: leg::SACRIFICE_SELF,
                    n: 1,
                    filter: ProgFilter::ANY,
                },
                Leg {
                    kind: leg::LIFE,
                    n: 2,
                    filter: ProgFilter::ANY,
                },
            ],
            statics_one: [Static {
                routine: 1,
                parts: 1,
                zones: zone_bit::BATTLEFIELD,
            }],
        }
    }
}

fn spell_of<'a>(ops: &'a [Op], targets: &'a [Target], timing: Timing) -> Spell<'a> {
    Spell {
        timing,
        targets,
        ops,
        routine: 1,
        ..Spell::EMPTY
    }
}

impl Program for SynthProg {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            1 => Face {
                types: ty::CREATURE,
                power: 6,
                toughness: 6,
                mana_value: 5,
                keywords: kw::HEXPROOF | kw::TRAMPLE,
                ..Face::default()
            },
            2 => Face {
                types: ty::CREATURE,
                power: 1,
                toughness: 1,
                mana_value: 1,
                ..Face::default()
            },
            3 => Face {
                types: ty::SORCERY,
                mana_value: 4,
                ..Face::default()
            },
            4 => Face {
                types: ty::SORCERY,
                mana_value: 3,
                ..Face::default()
            },
            5 => Face {
                types: ty::INSTANT,
                mana_value: 2,
                ..Face::default()
            },
            6 => Face {
                types: ty::PLANESWALKER,
                mana_value: 4,
                ..Face::default()
            },
            7 => Face {
                types: ty::LAND,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            3 => Some(spell_of(&self.ops_wipe, &[], Timing::Sorcery)),
            4 => Some(spell_of(&self.ops_ramp_spell, &[], Timing::Sorcery)),
            5 => Some(spell_of(&self.ops_reanimate, &self.tgt_gy, Timing::Instant)),
            _ => None,
        }
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (2, 0) | (7, 0) => Some(Ability {
                cost: [0; 8],
                tap: true,
                mana: true,
                effect: spell_of(&self.ops_mana, &[], Timing::Instant),
                costs: &[],
                identity: 0,
                zone: 0,
                any_player: false,
            }),
            (5, 0) => Some(Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                tap: true,
                mana: false,
                effect: spell_of(&self.ops_token, &[], Timing::Instant),
                costs: &self.legs_sac_life,
                identity: 0,
                zone: 0,
                any_player: false,
            }),
            (6, 0) => Some(Ability {
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: spell_of(&self.ops_draw, &[], Timing::Sorcery),
                costs: &self.legs_pw_plus,
                identity: 0,
                zone: 0,
                any_player: false,
            }),
            (6, 1) => Some(Ability {
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: spell_of(&self.ops_destroy, &[], Timing::Sorcery),
                costs: &self.legs_pw_minus,
                identity: 0,
                zone: 0,
                any_player: false,
            }),
            _ => None,
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        let mk = |on, ops| Trigger {
            on,
            seat: 0,
            this: 0,
            filter: ProgFilter::ANY,
            effect: spell_of(ops, &[], Timing::Instant),
        };
        match (card, i) {
            (1, 0) => Some(mk(On::Enter, &self.ops_draw)),
            (5, 0) => Some(mk(On::Die, &self.ops_drain_gain)),
            (5, 1) => Some(mk(On::Die, &self.ops_buff)),
            (5, 2) => Some(mk(On::Die, &self.ops_mill)),
            (5, 3) => Some(mk(On::Die, &self.ops_extra_turn)),
            _ => None,
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == 1 { &self.statics_one } else { &[] }
    }
}

#[test]
fn card_facts_sets_all_16_compiled_ir_effect_bits_and_ability_effects() {
    let prog = SynthProg::new();
    let facts = CardFacts::build(&prog, 7);

    let c1 = facts.get(1, 0).expect("card 1");
    assert!(c1.has(kind::CREATURE));
    assert!(c1.has_effect(effect::DRAW));
    assert!(c1.has_effect(effect::HAS_TRIGGER));
    assert!(c1.has_effect(effect::HAS_ETB));
    assert!(c1.has_effect(effect::HAS_STATIC));
    assert!(c1.has_effect(effect::PROTECTION_HEX));
    assert_eq!((c1.power, c1.toughness), (6, 6));

    let c2 = facts.get(2, 0).expect("card 2");
    assert!(c2.has_effect(effect::RAMP));
    assert!(!c2.has_effect(effect::HAS_ACTIVATED));
    assert!(c2.abilities[0].has_effect(ability_effect::RAMP | ability_effect::TAP_COST));

    let c3 = facts.get(3, 0).expect("card 3");
    assert!(c3.has(kind::REMOVAL));
    assert!(c3.has_effect(effect::WIPE | effect::REMOVAL));

    let c4 = facts.get(4, 0).expect("card 4");
    assert!(c4.has_effect(effect::TUTOR | effect::RAMP));

    let c5 = facts.get(5, 0).expect("card 5");
    assert!(c5.has_effect(
        effect::TOKEN
            | effect::LIFE_GAIN
            | effect::LIFE_DRAIN
            | effect::BUFF_PUMP
            | effect::DISCARD_MILL
            | effect::RECURSION
            | effect::EXTRA_TURN_COMBAT
            | effect::HAS_TRIGGER
            | effect::HAS_ACTIVATED
    ));
    assert!(!c5.has_effect(effect::HAS_ETB));
    assert!(c5.abilities[0].has_effect(
        ability_effect::TOKEN
            | ability_effect::TAP_COST
            | ability_effect::SAC_COST
            | ability_effect::LIFE_COST
    ));

    let c6 = facts.get(6, 0).expect("card 6");
    assert!(c6.has_effect(effect::HAS_ACTIVATED | effect::DRAW));
    assert_eq!(c6.abilities[0].loyalty, 1);
    assert!(c6.abilities[0].has_effect(ability_effect::DRAW));
    assert_eq!(c6.abilities[1].loyalty, -3);
    assert!(c6.abilities[1].has_effect(ability_effect::REMOVAL));

    let c7 = facts.get(7, 0).expect("card 7");
    assert!(c7.has(kind::LAND));
    assert!(!c7.has_effect(effect::RAMP));
}

#[test]
fn rows3_version_metadata_and_obs_encoding_features() {
    assert_eq!(RowsVersion::Rows2.name(), "rows/2");
    assert_eq!(RowsVersion::Rows2.front_version(), 1);
    assert_eq!(RowsVersion::Rows3.name(), ROWS_3_NAME);
    assert_eq!(RowsVersion::Rows3.front_version(), FRONT_V3);
    assert_eq!(
        (
            RowsVersion::Rows3.game_dim(),
            RowsVersion::Rows3.seat_dim(),
            RowsVersion::Rows3.obj_dim(),
            RowsVersion::Rows3.opt_dim(),
        ),
        (GAME3_DIM, SEAT3_DIM, OBJ3_DIM, OPT3_DIM)
    );
    assert_eq!(
        ROWS_2.hash(),
        0x583e_e65c_f6c6_9437,
        "rows/2 hash unchanged"
    );

    let prog = SynthProg::new();
    let facts = CardFacts::build(&prog, 7);

    let mut cells = vec![0i32; ROWS_2.cells()];
    let rows = [1u16, 3, 4, 0];
    cells[0] = 5;
    cells[1] = 3;
    cells[4] = 3;
    cells[6] = 4;

    let seats_off = ROWS_2.offset(1);
    let sw = usize::from(SEAT2_W);
    cells[seats_off] = 0;
    cells[seats_off + 2] = 35;
    cells[seats_off + sw] = 1;
    cells[seats_off + sw + 2] = 40;
    cells[seats_off + 2 * sw] = 2;
    cells[seats_off + 2 * sw + 2] = 20;

    let objs_off = ROWS_2.offset(2);
    let ow = usize::from(OBJECT2_W);
    // Obj 0: Card 1 (6/6) in HAND, known
    cells[objs_off] = 6;
    cells[objs_off + 2] = 1;
    cells[objs_off + 3] = 1;
    cells[objs_off + 5] = 0;
    cells[objs_off + 8] = i32::from(ty::CREATURE);
    cells[objs_off + 20] = -1;

    // Obj 1: Card 1 HIDDEN in hand (known=0) -> fence
    let o1 = objs_off + ow;
    cells[o1] = 6;
    cells[o1 + 2] = 1;
    cells[o1 + 3] = 0;
    cells[o1 + 5] = 1;
    cells[o1 + 20] = -1;

    // Obj 2: Card 2 (1/1 mana dork) untapped on BF for seat 0, with counters
    let o2 = objs_off + 2 * ow;
    cells[o2] = 1;
    cells[o2 + 2] = 2;
    cells[o2 + 3] = 1;
    cells[o2 + 5] = 0;
    cells[o2 + 8] = i32::from(ty::CREATURE);
    cells[o2 + 9] = 1;
    cells[o2 + 10] = 1;
    cells[o2 + 13] = i32::from(counter::PLUS_ONE);
    cells[o2 + 14] = 2;
    cells[o2 + 15] = i32::from(counter::LOYALTY);
    cells[o2 + 16] = 3;
    cells[o2 + 20] = -1;

    // Obj 3: Card 6 (planeswalker) on BF for seat 0, attached to obj 2
    let o3 = objs_off + 3 * ow;
    cells[o3] = 1;
    cells[o3 + 2] = 6;
    cells[o3 + 3] = 1;
    cells[o3 + 5] = 0;
    cells[o3 + 8] = i32::from(ty::PLANESWALKER);
    cells[o3 + 20] = 2;

    let opt_w = usize::from(OPTION2_W);
    let mut options = vec![0i32; 3 * opt_w];
    options[0] = i32::from(class::PASS);
    options[11] = -1;

    options[opt_w] = i32::from(class::ACTIVATE);
    options[opt_w + 1] = OBJECT;
    options[opt_w + 2] = 3;
    options[opt_w + 3] = SEAT;
    options[opt_w + 4] = 1;
    options[opt_w + 5] = 1;
    options[opt_w + 11] = -1;

    options[2 * opt_w] = i32::from(class::CAST);
    options[2 * opt_w + 1] = OBJECT;
    options[2 * opt_w + 2] = 0;
    options[2 * opt_w + 11] = -1;

    let mut game = [0u8; GAME3_DIM];
    let mut seats_out = [0u8; 3 * SEAT3_DIM];
    let mut objs_out = [0u8; 4 * OBJ3_DIM];
    let mut groups_out = [0u8; 4];
    let mut opts_out = [0u8; 3 * OPT3_DIM];
    let mut opt_refs = [[NO_OBJ; 3]; 3];
    let mut opt_seats = [[NO_SEAT; 2]; 3];

    let enc = {
        let _guard = gx_alloc::check::arm();
        let mut out = OutV3 {
            game: &mut game,
            seats: &mut seats_out,
            objects: &mut objs_out,
            groups: &mut groups_out,
            options: &mut opts_out,
            opt_refs: &mut opt_refs,
            opt_seats: &mut opt_seats,
        };
        encode_obs_v3(&cells, &rows, &options, 3, Some(&facts), &mut out).expect("encodes")
    };
    assert_eq!((enc.seats, enc.objects, enc.options), (3, 4, 3));

    assert_eq!(objs_out[21], 48, "hand creature power from CardFacts");
    assert_eq!(objs_out[22], 48, "hand creature toughness from CardFacts");
    assert_eq!(objs_out[51], 127, "obj 0 DRAW");
    assert_eq!(objs_out[61], 127, "obj 0 HAS_TRIGGER");
    assert_eq!(objs_out[62], 127, "obj 0 HAS_ETB");
    assert_eq!(objs_out[63], 127, "obj 0 HAS_STATIC");

    assert_eq!(objs_out[OBJ3_DIM + 21], 0);
    assert_eq!(objs_out[OBJ3_DIM + 22], 0);
    assert_eq!(objs_out[OBJ3_DIM + 51], 0);

    let o2_out = &objs_out[2 * OBJ3_DIM..3 * OBJ3_DIM];
    assert_eq!(o2_out[ATTACHMENTS3], 32);
    assert_eq!(o2_out[52], 127, "mana dork RAMP");
    assert_eq!(o2_out[65], 25, "1 mana colour produced");
    assert_eq!(o2_out[66], 32, "+1/+1 counters: 2 * 16");
    assert_eq!(o2_out[68], 48, "loyalty counters: 3 * 16");

    assert_eq!(seats_out[22], 12, "untapped mana sources");
    assert_eq!(seats_out[25], 12, "creature count");
    assert_eq!(seats_out[23], 4, "board power sum");
    assert_eq!(seats_out[SEAT3_DIM + 26], 127);
    assert_eq!(seats_out[2 * SEAT3_DIM + 26], 0);

    assert_eq!(opts_out[16], 127, "is_pass");
    assert_eq!(opts_out[17], 0, "not keep");
    assert_eq!(opts_out[18], 0, "not mulligan");

    let op1 = &opts_out[OPT3_DIM..2 * OPT3_DIM];
    assert_eq!(op1[19], 62, "ability_idx 1 -> (1+1)*31");
    assert_eq!(op1[27], 127, "loyalty_neg");
    assert_eq!(op1[28], 127, "ability removal");
    assert_eq!(op1[30], 0, "target not own");
    assert_eq!(op1[31], 127, "target is leader opponent");
    assert_eq!(opt_refs[1], [3, NO_OBJ, NO_OBJ]);
    assert_eq!(opt_seats[1], [1, 0]);

    let op2 = &opts_out[2 * OPT3_DIM..3 * OPT3_DIM];
    assert_eq!(op2[23], 60, "mv 5 * 12");
    assert_eq!(op2[24], 0, "net mana clamped at 0");
    assert_eq!(op2[29], 127, "card 1 has DRAW");
}

#[test]
fn encode_view_v3_matches_rows2_plus_encode_obs_v3_bit_for_bit_zero_alloc() {
    let prog = SynthProg::new();
    let facts = CardFacts::build(&prog, 7);

    let mut store = Box::new(n4::Store::EMPTY);
    let mut derived = Box::new(n4::Derived::ZERO);
    for (slot, dest, card) in [
        (0u32, pack_dest(zone::hand(0), Pos::Bottom), 1u32),
        (1, pack_dest(zone::battlefield(4), Pos::Bottom), 2),
    ] {
        let ev = Event::zone_move(0, slot, dest, Cause::Create).with_b(card);
        assert!(
            emit::<NoJournal, (), n4::Store>(&mut store, &mut derived, &mut (), &ev, &[]).is_ok()
        );
    }

    let board = Board::new(&mut *store, None);
    let view = SeatView::new(board, 0).with_facts(&facts);
    let codes = [gx_core::legal::code(class::PASS, 0)];
    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 1,
        tag: 0,
    };
    let pending = Pending::of(&dec, &codes).with_facts(&facts);

    let mut r2_cells = vec![0i32; ROWS_2.cells()];
    let mut r2_rows = vec![0u16; ROWS_2.blocks.len()];
    let mut r2_opts = vec![0i32; usize::from(OPTION2_W)];
    let mut r2_out = Out {
        cells: &mut r2_cells,
        rows: &mut r2_rows,
    };
    Rows2.encode(&view, &mut r2_out).expect("rows2 state");
    let n_opts = Rows2
        .encode_options(&view, &pending, &mut r2_opts)
        .expect("rows2 opts");

    let mut game_a = [0u8; GAME3_DIM];
    let mut seats_a = [0u8; 4 * SEAT3_DIM];
    let mut objs_a = [0u8; 2 * OBJ3_DIM];
    let mut groups_a = [0u8; 2];
    let mut opts_a = [0u8; OPT3_DIM];
    let mut refs_a = [[NO_OBJ; 3]; 1];
    let mut oseats_a = [[NO_SEAT; 2]; 1];
    {
        let mut out = OutV3 {
            game: &mut game_a,
            seats: &mut seats_a,
            objects: &mut objs_a,
            groups: &mut groups_a,
            options: &mut opts_a,
            opt_refs: &mut refs_a,
            opt_seats: &mut oseats_a,
        };
        encode_obs_v3(
            &r2_cells,
            &r2_rows,
            &r2_opts,
            n_opts as u16,
            Some(&facts),
            &mut out,
        )
        .expect("obs v3");
    }

    let mut game_b = [0u8; GAME3_DIM];
    let mut seats_b = [0u8; 4 * SEAT3_DIM];
    let mut objs_b = [0u8; 2 * OBJ3_DIM];
    let mut groups_b = [0u8; 2];
    let mut opts_b = [0u8; OPT3_DIM];
    let mut refs_b = [[NO_OBJ; 3]; 1];
    let mut oseats_b = [[NO_SEAT; 2]; 1];
    {
        let _guard = gx_alloc::check::arm();
        let mut out = OutV3 {
            game: &mut game_b,
            seats: &mut seats_b,
            objects: &mut objs_b,
            groups: &mut groups_b,
            options: &mut opts_b,
            opt_refs: &mut refs_b,
            opt_seats: &mut oseats_b,
        };
        encode_view_v3(&view, Some(&pending), None, &mut out).expect("view v3");
    }

    assert_eq!(game_a, game_b);
    assert_eq!(seats_a, seats_b);
    assert_eq!(objs_a, objs_b);
    assert_eq!(groups_a, groups_b);
    assert_eq!(opts_a, opts_b);
    assert_eq!(refs_a, refs_b);
    assert_eq!(oseats_a, oseats_b);
}

#[test]
fn encode_view_v3_attachments_single_pass_and_overflow_match_obs_bit_for_bit() {
    let prog = SynthProg::new();
    let facts = CardFacts::build(&prog, 7);

    // Test both typical (<= 64) and overflow (> 64) attachment counts without `edges`.
    for n_auras in [3usize, 70usize] {
        let mut store = Box::new(n4::Store::EMPTY);
        let mut derived = Box::new(n4::Derived::ZERO);
        // Slots 0..4 are host permanents on battlefield.
        let n_hosts = 4usize;
        for h in 0..n_hosts {
            let ev = Event::zone_move(
                0,
                h as u32,
                pack_dest(zone::battlefield(4), Pos::Bottom),
                Cause::Create,
            )
            .with_b(2);
            emit::<NoJournal, (), n4::Store>(&mut store, &mut derived, &mut (), &ev, &[]).unwrap();
        }
        let host_refs: Vec<u32> = (0..n_hosts)
            .map(|h| store.obj(h as u16).expect("host").to_u32())
            .collect();
        for a in 0..n_auras {
            let slot = (n_hosts + a) as u32;
            let ev = Event::zone_move(
                0,
                slot,
                pack_dest(zone::battlefield(4), Pos::Bottom),
                Cause::Create,
            )
            .with_b(1);
            emit::<NoJournal, (), n4::Store>(&mut store, &mut derived, &mut (), &ev, &[]).unwrap();
            // Spread auras across hosts (host 0 gets >= 1, host 3 gets many to test cap at 127).
            store.slots[slot as usize].attached = host_refs[a % n_hosts];
        }

        let objs = n_hosts + n_auras;
        let view = SeatView::new(Board::new(&mut *store, None), 0).with_facts(&facts);

        let mut r2_cells = vec![0i32; ROWS_2.cells()];
        let mut r2_rows = vec![0u16; ROWS_2.blocks.len()];
        let mut r2_out = Out {
            cells: &mut r2_cells,
            rows: &mut r2_rows,
        };
        Rows2.encode(&view, &mut r2_out).expect("rows2");

        let mut game_a = [0u8; GAME3_DIM];
        let mut seats_a = [0u8; 4 * SEAT3_DIM];
        let mut objs_a = vec![0u8; objs * OBJ3_DIM];
        let mut groups_a = vec![0u8; objs];
        let mut out_a = OutV3 {
            game: &mut game_a,
            seats: &mut seats_a,
            objects: &mut objs_a,
            groups: &mut groups_a,
            options: &mut [],
            opt_refs: &mut [],
            opt_seats: &mut [],
        };
        encode_obs_v3(&r2_cells, &r2_rows, &[], 0, Some(&facts), &mut out_a).expect("obs v3");

        let mut game_b = [0u8; GAME3_DIM];
        let mut seats_b = [0u8; 4 * SEAT3_DIM];
        let mut objs_b = vec![0u8; objs * OBJ3_DIM];
        let mut groups_b = vec![0u8; objs];
        {
            let _guard = gx_alloc::check::arm();
            let mut out_b = OutV3 {
                game: &mut game_b,
                seats: &mut seats_b,
                objects: &mut objs_b,
                groups: &mut groups_b,
                options: &mut [],
                opt_refs: &mut [],
                opt_seats: &mut [],
            };
            encode_view_v3(&view, None, None, &mut out_b).expect("view v3");
        }

        assert_eq!(game_a, game_b, "n_auras={n_auras}");
        assert_eq!(seats_a, seats_b, "n_auras={n_auras}");
        assert_eq!(objs_a, objs_b, "n_auras={n_auras}");
        assert_eq!(groups_a, groups_b, "n_auras={n_auras}");
        // Verify host 0 actually received attachment bumps.
        assert!(objs_b[ATTACHMENTS3] >= 32, "n_auras={n_auras}");
    }
}
