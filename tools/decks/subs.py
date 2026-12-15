#!/usr/bin/env python3
"""Deterministic substitution tool for Commander lists.

Writes substituted `<stem>-sub` lists once as files so every engine reads the
same 100 cards.

Rule (per list):
1. Pool membership: a card is in the pool when it is in `--compiled`, has
   `legalities.commander == "legal"`, is in every `--allow` file and every
   `--carddb` engine with `status = 'supported'`, is not in any `--exclude`
   refusals file, is not a chance card (unless `--allow-chance`), and is not
   a gap card (unless `--allow-gaps`). A list line needs a substitute when
   its card is outside the pool and is not basic.
2. Commander (CR 903.3, 903.4): when the commander needs a substitute, pick
   from pool cards whose first face is a legendary creature with the exact
   same colour identity and not already in the list, ordered by: lacks the
   list's theme creature subtype (most frequent over creature lines times
   counts, ties alphabetical), minus shared subtypes with the old commander,
   role differs, absolute mana value difference, mana value, Oracle id.
3. Lands (CR 903.5b): each land line needing a substitute becomes that many
   more copies of the basic land for the commander's colour identity (found
   by facts only: Basic and no other supertype, type Land, one subtype and
   matching colour for a coloured identity, or empty identity for colourless;
   for multi-colour identities, the colour with the most coloured mana
   symbols across the list's mana costs, ties in W, U, B, R, G order; ties
   by lowest Oracle id).
4. Other lines (CR 903.5b, 903.5c): processed in ascending Oracle id of the
   card replaced, each copy separately, from pool cards of the same primary
   type, identity inside the commander's, not in the list and not already
   chosen, ordered by: role differs, identity differs, absolute mana value
   difference above 1, type set differs, minus shared subtypes, absolute mana
   value difference, mana value, Oracle id. With no candidate, fall back to
   the basic land of step 3 (`fallback-basic`).
5. Verification (`check_list`) before any write: exactly 100 cards, one
   commander that is a legendary creature, every card in the pool or basic,
   every identity inside the commander's (CR 903.5c), and no card twice
   except basic lands (CR 903.5b).

Inputs for cross-engine pools and refusal rounds:
- `--carddb FILE --engines E1,E2`: opens a carddb SQLite file read-only and
  adds an allow list per named engine from `support` (`status = 'supported'`),
  printing each engine's supported count, pins, latest measured date, and
  `build_meta` `gorge_pin`.
- `--exclude FILE` (repeatable): reads refusal TSV rows
  `deck<TAB>card<TAB>engine<TAB>why` (card as an Oracle id or a name resolved
  against the release's `name`, `card_faces[].name`, and their folded forms,
  ties by lowest Oracle id). Excluded ids leave the pool for every list and
  add `excluded:<engine>` to `why`.
- `--prev DIR`: compares each `<stem>-sub.ids.tsv` written against the one DIR
  held before this run (DIR may be `--out`, updated in place) and prints `<stem>-sub: changed=<n|new> (round)`.

Round loop (stateless; always recomputes from the original lists):
1. Run `subs.py` from the original lists (with `--carddb` / `--engines` and
   any prior `--exclude` files, plus `--prev` pointing to the previous output).
2. Run each engine's deck check on the written lists to emit refusals TSVs.
3. Pass every non-empty refusals file back via `--exclude` and run again.
4. Stop when the deck check reports no refusals.

CLI:
  python3 -I tools/decks/subs.py --lists DIR --stems 001,002,004,005
      --out DIR [--names-out DIR] [--release DIR] [--compiled FILE]
      [--carddb FILE --engines E1,E2] [--allow NAME=FILE]...
      [--exclude FILE]... [--prev DIR] [--allow-chance] [--allow-gaps]

Exit codes: 0 written; 1 a list failed (names stem and step); 2 usage or missing input.
"""

from __future__ import annotations

import argparse
import difflib
import gzip
import hashlib
import json
import os
import re
import sqlite3
import subprocess
import sys
import unicodedata
from collections import Counter
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, Sequence, TextIO

REPO = Path(__file__).resolve().parents[2]
COLORS = ("W", "U", "B", "R", "G")
COLOR_SET = frozenset(COLORS)
PRIMARY_TYPES = (
    "Land",
    "Creature",
    "Planeswalker",
    "Battle",
    "Artifact",
    "Enchantment",
    "Instant",
    "Sorcery",
)
PRIMARY_SET = frozenset(PRIMARY_TYPES)
SUPERTYPES = frozenset(("Basic", "Legendary", "Ongoing", "Snow", "World"))

RAMP_OPS = frozenset(("AddMana",))
REMOVAL_OPS = frozenset((
    "Destroy",
    "Counter",
    "DealDamage",
    "DealDamageFromEach",
    "FightEach",
))
REMOVAL_DESTS = frozenset(("Exile", "OwnersHand", "Library"))
DRAW_OPS = frozenset(("Draw", "DrawUpTo", "DrawThenDiscard"))
TOKENS_OPS = frozenset(("CreateTokens",))

# The parity run excludes chance cards (random outcomes after the deal) in phase 1.
CHANCE_KINDS = (
    "Shuffle",
    "Search",
    "FlipCoin",
    "FlipCoins",
    "FlipCoinSeries",
    "CoinFlip",
    "ChooseAtRandom",
    "ChooseOracleDefinitionAtRandom",
    "Dice",
    "DieResult",
    "DieResultAt",
    "RollPlanarDie",
    "RerollStoredDice",
    "RemainingToBottomAtRandom",
    "DiscardAnyNumberAtRandom",
    "ShuffleIfSearched",
    "ShuffleGraveyard",
    "Seek",
    "DraftFromSpellbook",
    "Random",
)
CHANCE_KIND_SET = frozenset(CHANCE_KINDS)

# The parity run excludes these chance keywords in phase 1.
CHANCE_KEYWORDS = ("Cascade", "Discover", "Ripple", "Hideaway")
CHANCE_KEYWORD_SET = frozenset(CHANCE_KEYWORDS)

# Drop a class when brief M1-3's pinned gap list drops it.
GAP_KEYWORDS = ("Morph", "Megamorph", "Disguise")
GAP_KEYWORD_SET = frozenset(GAP_KEYWORDS)
# Hybrid or Phyrexian pips (casting reads flex pips only when Program::has_flex_pips() is true);
# drop a class when brief M1-3's pinned gap list drops it.
FLEX_PIP_RE = re.compile(r"\{[^{}]*/[^{}]*\}")
MANA_SYM_RE = re.compile(r"\{([^{}]+)\}")
ORACLE_ID_RE = re.compile(
    r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"
)
_FOLD_QUOTE_TRANS = str.maketrans(
    {
        "\u2018": "'",
        "\u2019": "'",
        "\u02bc": "'",
        "\u201c": '"',
        "\u201d": '"',
    }
)

RUNG_ORDER = (
    "commander-theme",
    "commander",
    "land-basic",
    "role",
    "type",
    "fallback-basic",
)
SWAPS_HEADER = (
    "slot\tsection\tfrom\tto\twhy\trung\tflags\tprimary\trole_from\trole_to\tmv_from\tmv_to\n"
)


class UsageError(Exception):
    """CLI usage or missing input error (exit 2)."""


class ListError(Exception):
    """Per-list rule or check_list failure (exit 1)."""

    def __init__(self, stem: str, step: str, detail: str):
        super().__init__(f"{stem}: {step}: {detail}")
        self.stem = stem
        self.step = step
        self.detail = detail


@dataclass(frozen=True)
class Card:
    oracle_id: str
    name: str
    layout: str
    primary: str | None
    types: frozenset[str]
    supertypes: frozenset[str]
    subtypes: frozenset[str]
    legendary: bool
    basic: bool
    mv: float
    identity: frozenset[str]
    legal: bool
    mana_cost_text: str
    role: str
    chance: bool
    gap: bool
    face_names: tuple[str, ...] = ()
    # A card that exists only as the result of a meld (CR 701.42a, 712.1): never in a deck.
    meld_result: bool = False


@dataclass(frozen=True)
class CarddbEngine:
    engine: str
    ids: set[str]
    pins: tuple[str, ...]
    measured: str


@dataclass(frozen=True)
class CarddbResult:
    engines: list[CarddbEngine]
    gorge_pin: str


@dataclass(frozen=True)
class Swap:
    slot: int
    section: str
    old: Card
    new: Card
    why: tuple[str, ...]
    rung: str
    flags: str


@dataclass(frozen=True)
class DeckResult:
    stem: str
    entries: list[tuple[int, str, str]]
    swaps: list[Swap]
    commander_status: str
    pool_in_identity: int


def open_jsonl(path: Path) -> TextIO:
    """Open plain `.jsonl` or gzipped `.jsonl.gz` by suffix."""
    if path.suffix == ".gz":
        return gzip.open(path, "rt", encoding="utf-8")
    return path.open("r", encoding="utf-8")


def find_release_file(release_dir: Path, stem: str) -> Path:
    for name in (f"{stem}.jsonl.gz", f"{stem}.jsonl"):
        p = release_dir / name
        if p.is_file():
            return p
    raise UsageError(f"missing {stem}.jsonl.gz or {stem}.jsonl in {release_dir}")


def _first_face_type_line(raw: dict) -> str:
    faces = raw.get("card_faces")
    if isinstance(faces, list) and faces and isinstance(faces[0], dict):
        tl = faces[0].get("type_line")
        if isinstance(tl, str) and tl:
            return tl
    tl = raw.get("type_line")
    return tl if isinstance(tl, str) else ""


def _parse_type_line(type_line: str) -> tuple[str | None, frozenset[str], frozenset[str], frozenset[str]]:
    front = type_line.split("//", 1)[0]
    if "\u2014" in front:
        left, right = front.split("\u2014", 1)
    elif " - " in front:
        left, right = front.split(" - ", 1)
    else:
        left, right = front, ""
    left_words = left.split()
    left_set = frozenset(left_words)
    primary = next((t for t in PRIMARY_TYPES if t in left_set), None)
    types = frozenset(t for t in PRIMARY_TYPES if t in left_set)
    supertypes = frozenset(w for w in left_words if w in SUPERTYPES)
    subtypes = frozenset(right.split())
    return primary, types, supertypes, subtypes


def _mana_cost_text(raw: dict) -> str:
    top = raw.get("mana_cost")
    if isinstance(top, str) and top:
        return top
    faces = raw.get("card_faces")
    if isinstance(faces, list):
        return "".join(fc.get("mana_cost") or "" for fc in faces if isinstance(fc, dict))
    return ""


def _has_gap(raw: dict) -> bool:
    keywords = raw.get("keywords")
    if isinstance(keywords, list) and any(k in GAP_KEYWORD_SET for k in keywords):
        return True
    top = raw.get("mana_cost")
    if isinstance(top, str) and FLEX_PIP_RE.search(top):
        return True
    faces = raw.get("card_faces")
    if isinstance(faces, list):
        for fc in faces:
            if isinstance(fc, dict):
                mc = fc.get("mana_cost")
                if isinstance(mc, str) and FLEX_PIP_RE.search(mc):
                    return True
    return False


def _iter_operations(node: object) -> Iterable[dict]:
    if isinstance(node, dict):
        op = node.get("operation")
        if isinstance(op, dict) and isinstance(op.get("kind"), str):
            yield op
        for v in node.values():
            yield from _iter_operations(v)
    elif isinstance(node, list):
        for item in node:
            yield from _iter_operations(item)


def _mentions_land(node: object) -> bool:
    if isinstance(node, dict):
        if node.get("kind") == "CardType" and node.get("args") == "Land":
            return True
        return any(_mentions_land(v) for v in node.values())
    if isinstance(node, list):
        return any(_mentions_land(item) for item in node)
    return False


def _dest_keys(dst: object) -> tuple[str, ...]:
    if isinstance(dst, dict):
        return tuple(k for k in dst if isinstance(k, str))
    if isinstance(dst, str):
        return (dst,)
    return ()


def classify_role(primary: str | None, abilities_by_face: Iterable[object]) -> str:
    """Return the first matching role: land, ramp, removal, draw, tokens, other."""
    if primary == "Land":
        return "land"
    found: set[str] = set()
    for abilities in abilities_by_face:
        for op in _iter_operations(abilities):
            kind = op.get("kind")
            args = op.get("args")
            if kind in RAMP_OPS:
                found.add("ramp")
            elif kind == "Search" and _mentions_land(args):
                found.add("ramp")
            elif kind == "Move" and isinstance(args, dict):
                dkeys = _dest_keys(args.get("destination"))
                objs = args.get("objects")
                obj_kind = objs.get("kind") if isinstance(objs, dict) else None
                if "Battlefield" in dkeys and obj_kind != "Created" and _mentions_land(args):
                    found.add("ramp")
                if any(k in REMOVAL_DESTS for k in dkeys) and obj_kind == "Targets":
                    found.add("removal")
            if kind in REMOVAL_OPS:
                found.add("removal")
            if kind in DRAW_OPS:
                found.add("draw")
            if kind in TOKENS_OPS:
                found.add("tokens")
    for role in ("ramp", "removal", "draw", "tokens"):
        if role in found:
            return role
    return "other"


def has_ir_chance(node: object) -> bool:
    """True when an IR subtree contains a chance kind, random: true, or 'Random'."""
    if isinstance(node, dict):
        kind = node.get("kind")
        if (isinstance(kind, str) and kind in CHANCE_KIND_SET) or node.get("random") is True:
            return True
        return any(has_ir_chance(v) for v in node.values())
    if isinstance(node, list):
        return any(has_ir_chance(item) for item in node)
    if isinstance(node, str):
        return node == "Random"
    return False


def load_release(release_dir: Path, ir_ids: set[str] | None = None) -> dict[str, Card]:
    """Load card facts from oracle-source and IR roles/chance from faces."""
    source_path = find_release_file(release_dir, "oracle-source")
    faces_path = find_release_file(release_dir, "faces")

    raw_facts: dict[
        str,
        tuple[
            str,
            str,
            str | None,
            frozenset[str],
            frozenset[str],
            frozenset[str],
            float,
            frozenset[str],
            bool,
            str,
            bool,
            bool,
            tuple[str, ...],
        ],
    ] = {}
    with open_jsonl(source_path) as fh:
        for line in fh:
            line = line.strip()
            if not line:
                continue
            raw = json.loads(line)
            oid = raw.get("oracle_id")
            if not isinstance(oid, str) or not oid:
                continue
            tl = _first_face_type_line(raw)
            primary, types, supertypes, subtypes = _parse_type_line(tl)
            cmc_raw = raw.get("cmc")
            mv = float(cmc_raw) if isinstance(cmc_raw, (int, float)) else 0.0
            ci_raw = raw.get("color_identity")
            identity = frozenset(c for c in (ci_raw or ()) if c in COLOR_SET)
            legalities = raw.get("legalities")
            legal = isinstance(legalities, dict) and legalities.get("commander") == "legal"
            keywords = raw.get("keywords")
            kw_chance = isinstance(keywords, list) and any(k in CHANCE_KEYWORD_SET for k in keywords)
            raw_faces = raw.get("card_faces")
            face_names = (
                tuple(
                    fc["name"]
                    for fc in raw_faces
                    if isinstance(fc, dict) and isinstance(fc.get("name"), str) and fc["name"]
                )
                if isinstance(raw_faces, list)
                else ()
            )
            raw_facts[oid] = (
                raw.get("name") if isinstance(raw.get("name"), str) else "",
                raw.get("layout") if isinstance(raw.get("layout"), str) else "normal",
                primary,
                types,
                supertypes,
                subtypes,
                mv,
                identity,
                legal,
                _mana_cost_text(raw),
                kw_chance,
                _has_gap(raw),
                face_names,
            )

    ir_roles: dict[str, set[str]] = {}
    ir_chance: set[str] = set()
    meld_results: set[str] = set()
    with open_jsonl(faces_path) as fh:
        for line in fh:
            line = line.strip()
            if not line:
                continue
            face = json.loads(line)
            ident = face.get("identity")
            if not isinstance(ident, dict):
                continue
            oid = ident.get("provider_id")
            if not isinstance(oid, str) or oid not in raw_facts:
                continue
            # CR 701.42a, 712.1: a meld record that names no partner is the melded card.
            ctx = face.get("context")
            if ident.get("layout") == "meld" and not (isinstance(ctx, dict) and ctx.get("meld")):
                meld_results.add(oid)
            if ir_ids is not None and oid not in ir_ids:
                continue
            readings = face.get("readings")
            if not isinstance(readings, list) or not readings or not isinstance(readings[0], dict):
                continue
            card_ir = readings[0].get("card")
            if not isinstance(card_ir, dict):
                continue
            abilities = card_ir.get("abilities")
            if abilities is None:
                continue
            if has_ir_chance(abilities):
                ir_chance.add(oid)
            primary = raw_facts[oid][2]
            if primary != "Land":
                role_hits = ir_roles.setdefault(oid, set())
                role = classify_role(primary, (abilities,))
                if role != "other":
                    role_hits.add(role)

    cards: dict[str, Card] = {}
    for oid, (
        name,
        layout,
        primary,
        types,
        supertypes,
        subtypes,
        mv,
        identity,
        legal,
        mc,
        kw_chance,
        gap,
        face_names,
    ) in raw_facts.items():
        if primary == "Land":
            role = "land"
        else:
            hits = ir_roles.get(oid)
            if hits:
                role = next((r for r in ("ramp", "removal", "draw", "tokens") if r in hits), "other")
            else:
                role = "other"
        cards[oid] = Card(
            oracle_id=oid,
            name=name,
            layout=layout,
            primary=primary,
            types=types,
            supertypes=supertypes,
            subtypes=subtypes,
            legendary="Legendary" in supertypes,
            basic="Basic" in supertypes,
            mv=mv,
            identity=identity,
            legal=legal,
            mana_cost_text=mc,
            role=role,
            chance=kw_chance or (oid in ir_chance),
            gap=gap,
            face_names=face_names,
            meld_result=oid in meld_results,
        )
    return cards


def fold_name(name: str) -> str:
    """Fold a card name like crates/gx-bench/src/real_cmdr/names.rs::fold."""
    text = unicodedata.normalize("NFD", name.lower().translate(_FOLD_QUOTE_TRANS))
    plain = "".join(ch for ch in text if unicodedata.category(ch) != "Mn")
    return " ".join(plain.split())


def load_carddb(db_path: Path, engine_names: Sequence[str]) -> CarddbResult:
    """Open a carddb SQLite file read-only and read supported sets + pins."""
    if not db_path.is_file():
        raise UsageError(f"missing carddb file: {db_path}")
    con: sqlite3.Connection | None = None
    try:
        con = sqlite3.connect("file:" + str(db_path) + "?mode=ro", uri=True)
        has_support = con.execute(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'support'"
        ).fetchone()
        if has_support is None:
            raise UsageError(f"carddb {db_path}: missing support table")

        gorge_pin = "none"
        has_meta = con.execute(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'build_meta'"
        ).fetchone()
        if has_meta is not None:
            row = con.execute(
                "SELECT value FROM build_meta WHERE key = 'gorge_pin'"
            ).fetchone()
            if row is not None and row[0] is not None and str(row[0]):
                gorge_pin = str(row[0])

        engines: list[CarddbEngine] = []
        for engine in engine_names:
            rows = con.execute(
                "SELECT oracle_id, pin, measured FROM support "
                "WHERE engine = ? AND status = 'supported'",
                (engine,),
            ).fetchall()
            ids = {oid for oid, _, _ in rows if isinstance(oid, str) and oid}
            if not ids:
                raise UsageError(f"carddb {db_path}: engine {engine!r} has zero supported rows")
            pins = tuple(sorted({str(p) for _, p, _ in rows if p is not None and str(p)}))
            measured_vals = [str(m) for _, _, m in rows if m is not None and str(m)]
            measured = max(measured_vals) if measured_vals else "none"
            engines.append(CarddbEngine(engine=engine, ids=ids, pins=pins, measured=measured))
        return CarddbResult(engines=engines, gorge_pin=gorge_pin)
    except sqlite3.Error as exc:
        raise UsageError(f"carddb {db_path}: {exc}") from exc
    finally:
        if con is not None:
            con.close()


def _build_name_index(
    cards: dict[str, Card],
) -> tuple[dict[str, str], dict[str, str], dict[str, str], dict[str, str]]:
    exact_name: dict[str, str] = {}
    exact_face: dict[str, str] = {}
    folded_name: dict[str, str] = {}
    folded_face: dict[str, str] = {}
    for oid in sorted(cards):
        card = cards[oid]
        if card.name:
            exact_name.setdefault(card.name, oid)
            folded_name.setdefault(fold_name(card.name), oid)
        for fname in card.face_names:
            exact_face.setdefault(fname, oid)
            folded_face.setdefault(fold_name(fname), oid)
    return exact_name, exact_face, folded_name, folded_face


def load_excludes(
    paths: Sequence[Path],
    cards: dict[str, Card],
) -> tuple[list[tuple[str, set[str]]], list[tuple[str, int]]]:
    """Read refusal TSV files (`deck<TAB>card<TAB>engine<TAB>why`) and resolve to Oracle ids."""
    if not paths:
        return [], []
    exact_name, exact_face, folded_name, folded_face = _build_name_index(cards)
    by_engine: dict[str, set[str]] = {}
    engine_order: list[str] = []
    file_counts: list[tuple[str, int]] = []
    unresolved: list[str] = []
    unresolved_seen: set[str] = set()

    for path in paths:
        if not path.is_file():
            raise UsageError(f"missing exclude file: {path}")
        row_count = 0
        for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if not raw.strip():
                continue
            parts = raw.split("\t")
            if (
                lineno == 1
                and len(parts) >= 2
                and parts[0].strip().lower() in ("deck", "deck_id")
                and parts[1].strip().lower() in ("card", "name")
            ):
                continue
            if len(parts) < 3:
                raise UsageError(
                    f"exclude {path}:{lineno}: expected deck<TAB>card<TAB>engine<TAB>why"
                )
            card_ref = parts[1].strip()
            engine = parts[2].strip()
            if not card_ref or not engine:
                raise UsageError(f"exclude {path}:{lineno}: empty card or engine")
            row_count += 1

            if ORACLE_ID_RE.match(card_ref):
                oid: str | None = card_ref.lower()
            else:
                folded = fold_name(card_ref)
                oid = (
                    exact_name.get(card_ref)
                    or exact_face.get(card_ref)
                    or folded_name.get(folded)
                    or folded_face.get(folded)
                )
            if oid is None:
                if card_ref not in unresolved_seen:
                    unresolved_seen.add(card_ref)
                    unresolved.append(card_ref)
                continue
            if engine not in by_engine:
                by_engine[engine] = set()
                engine_order.append(engine)
            by_engine[engine].add(oid)
        file_counts.append((path.name, row_count))

    if unresolved:
        names_block = "\n".join(f"  {n}" for n in unresolved)
        raise UsageError(f"unresolved exclude names ({len(unresolved)}):\n{names_block}")

    return [(eng, by_engine[eng]) for eng in engine_order], file_counts


def read_id_set(path: Path) -> set[str]:
    if not path.is_file():
        raise UsageError(f"missing id file: {path}")
    out: set[str] = set()
    for raw in path.read_text(encoding="utf-8").splitlines():
        oid = raw.strip()
        if oid:
            out.add(oid)
    return out


def read_ids_tsv(path: Path, stem: str) -> list[tuple[int, str, str]]:
    if not path.is_file():
        raise UsageError(f"missing list file: {path}")
    entries: list[tuple[int, str, str]] = []
    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not raw.strip():
            continue
        parts = raw.split("\t")
        if len(parts) < 2:
            raise ListError(stem, "load", f"line {lineno}: expected count<TAB>oracle_id<TAB>section")
        try:
            count = int(parts[0].strip())
        except ValueError as exc:
            raise ListError(stem, "load", f"line {lineno}: invalid count {parts[0]!r}") from exc
        oid = parts[1].strip()
        if count <= 0 or not oid:
            raise ListError(stem, "load", f"line {lineno}: invalid entry")
        sec = "commander" if len(parts) >= 3 and parts[2].strip() == "commander" else "deck"
        entries.append((count, oid, sec))
    return entries


def reasons_outside_pool(
    card: Card,
    compiled: set[str],
    allows: Sequence[tuple[str, set[str]]],
    allow_chance: bool,
    allow_gaps: bool,
    excludes: Sequence[tuple[str, set[str]]] = (),
) -> tuple[str, ...]:
    reasons: list[str] = []
    if card.oracle_id not in compiled:
        reasons.append("compiled")
    if not card.legal:
        reasons.append("legal")
    if card.meld_result:
        reasons.append("meld_result")
    for name, id_set in allows:
        if card.oracle_id not in id_set:
            reasons.append(f"allow:{name}")
    if not allow_chance and card.chance:
        reasons.append("chance")
    if not allow_gaps and card.gap:
        reasons.append("gap")
    for eng, id_set in excludes:
        if card.oracle_id in id_set:
            reasons.append(f"excluded:{eng}")
    return tuple(reasons)


def build_pool(
    cards: dict[str, Card],
    compiled: set[str],
    allows: Sequence[tuple[str, set[str]]],
    allow_chance: bool,
    allow_gaps: bool,
    excludes: Sequence[tuple[str, set[str]]] = (),
) -> set[str]:
    return {
        oid
        for oid, card in cards.items()
        if not reasons_outside_pool(card, compiled, allows, allow_chance, allow_gaps, excludes)
    }


def display_name(card: Card) -> str:
    """Multi-face card name before ' // ' unless layout is 'split'."""
    if card.layout != "split" and " // " in card.name:
        return card.name.split(" // ", 1)[0]
    return card.name


def format_mv(mv: float) -> str:
    if float(mv).is_integer():
        return str(int(mv))
    return f"{mv:g}"


def swap_flags(old: Card, new: Card) -> str:
    flags: list[str] = []
    if abs(new.mv - old.mv) > 1:
        flags.append("mv>1")
    if new.identity != old.identity:
        flags.append("idshift")
    return ",".join(flags) if flags else "-"


def _theme_subtype(entries: list[tuple[int, str, str]], cards: dict[str, Card]) -> str | None:
    counts: Counter[str] = Counter()
    for count, oid, _ in entries:
        card = cards[oid]
        if "Creature" in card.types:
            for st in card.subtypes:
                counts[st] += count
    if not counts:
        return None
    return min(counts.items(), key=lambda kv: (-kv[1], kv[0]))[0]


def _pick_basic_land(
    stem: str,
    step: str,
    cmd_identity: frozenset[str],
    entries: list[tuple[int, str, str]],
    cards: dict[str, Card],
) -> Card:
    if not cmd_identity:
        cands = [
            c
            for c in cards.values()
            if c.legal and c.supertypes == frozenset(("Basic",)) and "Land" in c.types and not c.identity
        ]
        if not cands:
            raise ListError(stem, step, "no basic land found for empty identity")
        return min(cands, key=lambda c: (len(c.subtypes), c.oracle_id))

    if len(cmd_identity) == 1:
        color = next(iter(cmd_identity))
    else:
        sym_counts: Counter[str] = Counter()
        for count, oid, _ in entries:
            for sym in MANA_SYM_RE.findall(cards[oid].mana_cost_text):
                for part in sym.split("/"):
                    if part in COLOR_SET:
                        sym_counts[part] += count
        color = min(
            (c for c in COLORS if c in cmd_identity),
            key=lambda c: (-sym_counts[c], COLORS.index(c)),
        )

    target_id = frozenset((color,))
    cands = [
        c
        for c in cards.values()
        if c.legal
        and c.supertypes == frozenset(("Basic",))
        and "Land" in c.types
        and len(c.subtypes) == 1
        and c.identity == target_id
    ]
    if not cands:
        raise ListError(stem, step, f"no basic land found for colour {color}")
    return min(cands, key=lambda c: c.oracle_id)


def check_list(
    stem: str,
    entries: list[tuple[int, str, str]],
    cards: dict[str, Card],
    pool: set[str],
) -> None:
    """Enforce CR 903.3 / 903.5b / 903.5c and pool membership before any write."""
    total = 0
    cmd_entries: list[tuple[int, str]] = []
    totals_by_id: Counter[str] = Counter()

    for count, oid, section in entries:
        if count <= 0:
            raise ListError(stem, "check_list", f"non-positive count {count} for {oid}")
        if oid not in cards:
            raise ListError(stem, "check_list", f"unknown oracle id {oid}")
        total += count
        totals_by_id[oid] += count
        if section == "commander":
            cmd_entries.append((count, oid))

    if total != 100:
        raise ListError(stem, "check_list", f"expected 100 cards, got {total}")

    if len(cmd_entries) != 1 or cmd_entries[0][0] != 1:
        raise ListError(stem, "check_list", f"expected 1 commander, got {sum(c for c, _ in cmd_entries)}")

    cmd = cards[cmd_entries[0][1]]
    if not (cmd.legendary and "Creature" in cmd.types):
        raise ListError(stem, "check_list", f"commander {cmd.oracle_id} is not a legendary creature")

    for oid in sorted(totals_by_id):
        card = cards[oid]
        if oid not in pool and not card.basic:
            raise ListError(stem, "check_list", f"card {oid} is outside pool and not basic")
        if not (card.identity <= cmd.identity):
            raise ListError(stem, "check_list", f"card {oid} identity exceeds commander's")
        if totals_by_id[oid] > 1 and not (card.basic and "Land" in card.types):
            raise ListError(stem, "check_list", f"non-basic card {oid} appears {totals_by_id[oid]} times")


def substitute_list(
    stem: str,
    input_entries: list[tuple[int, str, str]],
    cards: dict[str, Card],
    compiled: set[str],
    allows: Sequence[tuple[str, set[str]]],
    pool: set[str],
    allow_chance: bool,
    allow_gaps: bool,
    excludes: Sequence[tuple[str, set[str]]] = (),
) -> DeckResult:
    for _, oid, _ in input_entries:
        if oid not in cards:
            raise ListError(stem, "load", f"oracle id {oid} missing from release")

    cmd_lines = [(c, oid) for c, oid, sec in input_entries if sec == "commander"]
    if len(cmd_lines) != 1 or cmd_lines[0][0] != 1:
        raise ListError(stem, "commander", f"expected 1 commander line of count 1, got {cmd_lines}")
    old_cmd = cards[cmd_lines[0][1]]
    deck_lines = [(idx, c, oid) for idx, (c, oid, sec) in enumerate(input_entries) if sec != "commander"]

    list_ids = {oid for _, oid, _ in input_entries}
    theme = _theme_subtype(input_entries, cards)
    pool_sorted = [cards[oid] for oid in sorted(pool)]

    # Step 1: Commander (CR 903.3, 903.4)
    cmd_why = reasons_outside_pool(old_cmd, compiled, allows, allow_chance, allow_gaps, excludes)
    if cmd_why and not old_cmd.basic:
        cmd_cands = [
            c
            for c in pool_sorted
            if c.legendary
            and "Creature" in c.types
            and c.identity == old_cmd.identity
            and c.oracle_id not in list_ids
        ]
        if not cmd_cands:
            raise ListError(stem, "commander", "no candidate")
        new_cmd = min(
            cmd_cands,
            key=lambda c: (
                0 if (theme is not None and theme in c.subtypes) else 1,
                -len(c.subtypes & old_cmd.subtypes),
                0 if c.role == old_cmd.role else 1,
                abs(c.mv - old_cmd.mv),
                c.mv,
                c.oracle_id,
            ),
        )
        cmd_status = "commander-theme" if (theme is not None and theme in new_cmd.subtypes) else "commander"
    else:
        new_cmd = old_cmd
        cmd_status = "kept"

    used_ids = set(list_ids) | {new_cmd.oracle_id}
    pool_in_id = [c for c in pool_sorted if c.identity <= new_cmd.identity]
    pool_by_primary: dict[str, list[Card]] = {}
    for c in pool_in_id:
        if c.primary is not None:
            pool_by_primary.setdefault(c.primary, []).append(c)

    basic_cache: Card | None = None

    def get_basic(step: str) -> Card:
        nonlocal basic_cache
        if basic_cache is None:
            basic_cache = _pick_basic_land(stem, step, new_cmd.identity, input_entries, cards)
        return basic_cache

    # Partition deck lines needing substitution into lands (step 2) and non-lands (step 3)
    replacements: dict[int, list[tuple[Card, str, tuple[str, ...]]]] = {}
    nonland_blocked: list[tuple[str, int, int, tuple[str, ...]]] = []

    for idx, count, oid in deck_lines:
        card = cards[oid]
        if card.basic:
            continue
        why = reasons_outside_pool(card, compiled, allows, allow_chance, allow_gaps, excludes)
        if not why:
            continue
        if card.primary == "Land":
            basic = get_basic("land-basic")
            replacements[idx] = [(basic, "land-basic", why) for _ in range(count)]
        else:
            nonland_blocked.append((oid, idx, count, why))

    # Step 3: Non-land lines in ascending Oracle id, each copy separately
    nonland_blocked.sort(key=lambda item: (item[0], item[1]))
    for oid, idx, count, why in nonland_blocked:
        old = cards[oid]
        picks: list[tuple[Card, str, tuple[str, ...]]] = []
        primary_pool = pool_by_primary.get(old.primary, ()) if old.primary is not None else ()
        for _ in range(count):
            cands = [c for c in primary_pool if c.oracle_id not in used_ids]
            if cands:
                chosen = min(
                    cands,
                    key=lambda c: (
                        0 if c.role == old.role else 1,
                        0 if c.identity == old.identity else 1,
                        1 if abs(c.mv - old.mv) > 1 else 0,
                        0 if c.types == old.types else 1,
                        -len(c.subtypes & old.subtypes),
                        abs(c.mv - old.mv),
                        c.mv,
                        c.oracle_id,
                    ),
                )
                rung = "role" if chosen.role == old.role else "type"
                used_ids.add(chosen.oracle_id)
            else:
                chosen = get_basic("fallback-basic")
                rung = "fallback-basic"
            picks.append((chosen, rung, why))
        replacements[idx] = picks

    # Assemble output entries (commander first, then input deck line order with substitutes in place)
    out_entries: list[tuple[int, str, str]] = [(1, new_cmd.oracle_id, "commander")]
    swaps: list[Swap] = []
    if cmd_status != "kept":
        swaps.append(
            Swap(
                slot=1,
                section="commander",
                old=old_cmd,
                new=new_cmd,
                why=cmd_why,
                rung=cmd_status,
                flags=swap_flags(old_cmd, new_cmd),
            )
        )

    for idx, count, oid in deck_lines:
        if idx not in replacements:
            out_entries.append((count, oid, "deck"))
        else:
            old = cards[oid]
            for chosen, rung, why in replacements[idx]:
                out_entries.append((1, chosen.oracle_id, "deck"))
                swaps.append(
                    Swap(
                        slot=len(out_entries),
                        section="deck",
                        old=old,
                        new=chosen,
                        why=why,
                        rung=rung,
                        flags=swap_flags(old, chosen),
                    )
                )

    check_list(stem, out_entries, cards, pool)
    return DeckResult(
        stem=stem,
        entries=out_entries,
        swaps=swaps,
        commander_status=cmd_status,
        pool_in_identity=len(pool_in_id),
    )


def _is_under(path: Path, parent: Path) -> bool:
    try:
        path.relative_to(parent)
        return True
    except ValueError:
        return False


def _validate_names_out(names_out: Path, repo_root: Path) -> Path:
    resolved = names_out.resolve()
    if _is_under(resolved, repo_root.resolve()):
        raise UsageError(f"--names-out must not be inside the repository: {resolved}")
    tmp_raw = Path("/tmp")
    if _is_under(resolved, tmp_raw) or _is_under(resolved, tmp_raw.resolve()):
        raise UsageError(f"--names-out must not be under /tmp: {resolved}")
    return resolved


def _git_short_rev(path: Path) -> str | None:
    resolved = path.resolve()
    try:
        proc = subprocess.run(
            ["git", "log", "-1", "--format=%h", "--", resolved.name],
            cwd=str(resolved.parent),
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return None
    rev = proc.stdout.strip()
    return rev if proc.returncode == 0 and rev else None


def _write_outputs(
    result: DeckResult,
    cards: dict[str, Card],
    out_dir: Path,
    names_out: Path | None,
) -> None:
    sub_stem = f"{result.stem}-sub"
    ids_lines = [f"{cnt}\t{oid}\t{sec}\n" for cnt, oid, sec in result.entries]
    (out_dir / f"{sub_stem}.ids.tsv").write_text("".join(ids_lines), encoding="utf-8")

    swap_lines = [SWAPS_HEADER]
    for sw in result.swaps:
        primary = sw.old.primary.lower() if sw.old.primary else "none"
        swap_lines.append(
            f"{sw.slot}\t{sw.section}\t{sw.old.oracle_id}\t{sw.new.oracle_id}\t"
            f"{'+'.join(sw.why)}\t{sw.rung}\t{sw.flags}\t{primary}\t"
            f"{sw.old.role}\t{sw.new.role}\t{format_mv(sw.old.mv)}\t{format_mv(sw.new.mv)}\n"
        )
    (out_dir / f"{sub_stem}.swaps.tsv").write_text("".join(swap_lines), encoding="utf-8")

    if names_out is not None:
        cmd_cnt, cmd_oid, _ = result.entries[0]
        cmd_name = display_name(cards[cmd_oid])
        txt_lines = ["Commander\n", f"{cmd_cnt} {cmd_name}\n", "\n", "Deck\n"]
        for cnt, oid, _ in result.entries[1:]:
            txt_lines.append(f"{cnt} {display_name(cards[oid])}\n")
        (names_out / f"{sub_stem}.txt").write_text("".join(txt_lines), encoding="utf-8")

        doc = {
            "name": sub_stem,
            "format": "commander",
            "commander": cmd_name,
            "cards": [
                {"count": cnt, "name": display_name(cards[oid])}
                for cnt, oid, _ in result.entries
            ],
        }
        (names_out / f"{sub_stem}.json").write_text(
            json.dumps(doc, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )


def _read_prev_lines(prev_path: Path) -> list[str] | None:
    if not prev_path.is_file():
        return None
    return prev_path.read_text(encoding="utf-8").splitlines()


def _count_changed_lines(prev_lines: list[str] | None, new_path: Path) -> int | None:
    if prev_lines is None:
        return None
    new_lines = new_path.read_text(encoding="utf-8").splitlines()
    sm = difflib.SequenceMatcher(None, prev_lines, new_lines, autojunk=False)
    return sum(max(i2 - i1, j2 - j1) for tag, i1, i2, j1, j2 in sm.get_opcodes() if tag != "equal")


def _format_summary(
    result: DeckResult,
    allow_names: Sequence[str],
    exclude_engines: Sequence[str] = (),
) -> str:
    rung_counts = Counter(sw.rung for sw in result.swaps)
    rungs_str = " ".join(f"{r}={rung_counts[r]}" for r in RUNG_ORDER if rung_counts[r]) or "none"

    reason_order = (
        ["compiled", "legal"]
        + [f"allow:{n}" for n in allow_names]
        + ["chance", "gap"]
        + [f"excluded:{e}" for e in exclude_engines]
    )
    why_counts: Counter[str] = Counter()
    for sw in result.swaps:
        for r in sw.why:
            why_counts[r] += 1
    why_str = " ".join(f"{r}={why_counts[r]}" for r in reason_order if why_counts[r]) or "none"

    return (
        f"{result.stem}-sub: swaps={len(result.swaps)} commander={result.commander_status} "
        f"rungs {rungs_str} why {why_str} pool_in_identity={result.pool_in_identity}"
    )


def _parse_args(argv: list[str]) -> argparse.Namespace:
    ap = argparse.ArgumentParser(description="Write deterministic substituted Commander lists.")
    ap.add_argument("--lists", required=True, help="Directory holding <stem>.ids.tsv files.")
    ap.add_argument("--stems", required=True, help="Comma-separated list stems.")
    ap.add_argument("--out", required=True, help="Output directory for <stem>-sub.ids.tsv and .swaps.tsv.")
    ap.add_argument("--names-out", default=None, help="Optional directory outside repo and /tmp for .txt and .json.")
    ap.add_argument("--release", default=None, help="Release directory (default $GX_ORACLE_DIR or .cards/oracle-grammar).")
    ap.add_argument("--compiled", default=None, help="Compiled Oracle id file (default crates/gx-compile/tests/census.ids).")
    ap.add_argument("--carddb", default=None, metavar="FILE", help="Read-only carddb SQLite file (requires --engines).")
    ap.add_argument("--engines", default=None, metavar="E1,E2", help="Comma-separated engine names in --carddb support table.")
    ap.add_argument("--allow", action="append", default=[], metavar="NAME=FILE", help="Repeatable allow-list intersection.")
    ap.add_argument("--exclude", action="append", default=[], metavar="FILE", help="Repeatable refusals TSV file (deck, card, engine, why).")
    ap.add_argument("--prev", default=None, metavar="DIR", help="Previous output directory to count changed lines per list.")
    ap.add_argument("--allow-chance", action="store_true", help="Do not exclude chance cards from the pool.")
    ap.add_argument("--allow-gaps", action="store_true", help="Do not exclude gap cards from the pool.")
    return ap.parse_args(argv)


def run(argv: list[str], repo_root: Path = REPO) -> int:
    try:
        args = _parse_args(argv)
    except SystemExit as exc:
        return exc.code if isinstance(exc.code, int) else 2

    try:
        stems = [s.strip() for s in args.stems.split(",") if s.strip()]
        if not stems:
            raise UsageError("--stems must name at least one stem")

        if (args.carddb is None) != (args.engines is None):
            raise UsageError("--carddb and --engines must be passed together")

        lists_dir = Path(args.lists)
        if not lists_dir.is_dir():
            raise UsageError(f"--lists directory does not exist: {lists_dir}")

        if args.release:
            release_dir = Path(args.release)
        else:
            env_dir = os.environ.get("GX_ORACLE_DIR", "").strip()
            release_dir = Path(env_dir) if env_dir else (repo_root / ".cards" / "oracle-grammar")
        if not release_dir.is_dir():
            raise UsageError(f"--release directory does not exist: {release_dir}")

        compiled_path = Path(args.compiled) if args.compiled else (repo_root / "crates" / "gx-compile" / "tests" / "census.ids")
        compiled = read_id_set(compiled_path)

        allows: list[tuple[str, set[str]]] = []
        allow_line_counts: list[tuple[str, int]] = []
        seen_allow_names: set[str] = set()

        carddb_res: CarddbResult | None = None
        if args.carddb is not None:
            engine_names = [e.strip() for e in args.engines.split(",") if e.strip()]
            if not engine_names:
                raise UsageError("--engines must name at least one engine")
            for eng in engine_names:
                if eng in seen_allow_names:
                    raise UsageError(f"duplicate engine in --engines: {eng!r}")
                seen_allow_names.add(eng)
            carddb_res = load_carddb(Path(args.carddb), engine_names)
            for eng_info in carddb_res.engines:
                allows.append((eng_info.engine, eng_info.ids))
                allow_line_counts.append((eng_info.engine, len(eng_info.ids)))

        for spec in args.allow:
            if "=" not in spec:
                raise UsageError(f"--allow must be NAME=FILE, got {spec!r}")
            name, raw_path = spec.split("=", 1)
            name = name.strip()
            if not name or not raw_path.strip():
                raise UsageError(f"--allow must be NAME=FILE, got {spec!r}")
            if name in seen_allow_names:
                raise UsageError(f"duplicate allow name: {name!r}")
            seen_allow_names.add(name)
            p = Path(raw_path)
            ids = read_id_set(p)
            allows.append((name, ids))
            allow_line_counts.append((name, len(ids)))

        names_out: Path | None = None
        if args.names_out is not None:
            names_out = _validate_names_out(Path(args.names_out), repo_root)

        parsed_lists: list[tuple[str, list[tuple[int, str, str]]]] = []
        list_ids: set[str] = set()
        for stem in stems:
            entries = read_ids_tsv(lists_dir / f"{stem}.ids.tsv", stem)
            parsed_lists.append((stem, entries))
            for _, oid, _ in entries:
                list_ids.add(oid)

        cards = load_release(release_dir, ir_ids=compiled | list_ids)
        excludes, exclude_file_counts = load_excludes([Path(p) for p in args.exclude], cards)
        pool = build_pool(
            cards,
            compiled,
            allows,
            allow_chance=args.allow_chance,
            allow_gaps=args.allow_gaps,
            excludes=excludes,
        )

        results: list[DeckResult] = []
        for stem, entries in parsed_lists:
            results.append(
                substitute_list(
                    stem=stem,
                    input_entries=entries,
                    cards=cards,
                    compiled=compiled,
                    allows=allows,
                    pool=pool,
                    allow_chance=args.allow_chance,
                    allow_gaps=args.allow_gaps,
                    excludes=excludes,
                )
            )

        out_dir = Path(args.out)
        out_dir.mkdir(parents=True, exist_ok=True)
        if names_out is not None:
            names_out.mkdir(parents=True, exist_ok=True)

        # Read --prev before writing: DIR may be --out itself (a directory updated in place).
        prev_lines: dict[str, list[str] | None] = {}
        if args.prev is not None:
            prev_dir = Path(args.prev)
            for res in results:
                prev_lines[res.stem] = _read_prev_lines(prev_dir / f"{res.stem}-sub.ids.tsv")

        for res in results:
            _write_outputs(res, cards, out_dir, names_out)

        if carddb_res is not None:
            for eng_info in carddb_res.engines:
                pin_str = ",".join(eng_info.pins) if eng_info.pins else "none"
                print(
                    f"carddb {eng_info.engine}: supported={len(eng_info.ids)} "
                    f"pin={pin_str} measured={eng_info.measured}"
                )
            print(f"carddb: gorge_pin={carddb_res.gorge_pin}")

        sha12 = hashlib.sha256(compiled_path.read_bytes()).hexdigest()[:12]
        rev = _git_short_rev(compiled_path)
        comp_tag = f"{sha12}@{rev}" if rev else sha12
        allow_tag = ",".join(f"{n}:{c}" for n, c in allow_line_counts) if allow_line_counts else "none"
        if carddb_res is not None:
            pin_parts = [
                f"{e.engine}:{'+'.join(e.pins) if e.pins else 'none'}" for e in carddb_res.engines
            ] + [f"gorge_pin:{carddb_res.gorge_pin}"]
            carddb_pins_tag = ",".join(pin_parts)
        else:
            carddb_pins_tag = "none"
        exclude_tag = (
            ",".join(f"{name}:{cnt}" for name, cnt in exclude_file_counts)
            if exclude_file_counts
            else "none"
        )
        chance_tag = "off" if args.allow_chance else "on"
        gap_tag = "off" if args.allow_gaps else "on"
        print(
            f"provenance: release={release_dir.resolve().name} compiled={comp_tag} "
            f"allow={allow_tag} carddb_pins={carddb_pins_tag} exclude={exclude_tag} "
            f"chance={chance_tag} gap={gap_tag}"
        )
        allow_names = [n for n, _ in allows]
        exclude_engines = [e for e, _ in excludes]
        for res in results:
            print(_format_summary(res, allow_names, exclude_engines))

        if args.prev is not None:
            for res in results:
                sub_stem = f"{res.stem}-sub"
                diff_n = _count_changed_lines(
                    prev_lines[res.stem],
                    out_dir / f"{sub_stem}.ids.tsv",
                )
                changed = "new" if diff_n is None else str(diff_n)
                print(f"{sub_stem}: changed={changed} (round)")
        return 0
    except UsageError as exc:
        print(f"subs: {exc}", file=sys.stderr)
        return 2
    except ListError as exc:
        print(f"subs: {exc}", file=sys.stderr)
        return 1


def main() -> None:
    sys.exit(run(sys.argv[1:]))


if __name__ == "__main__":
    main()
