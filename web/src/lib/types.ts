// SPDX-License-Identifier: Apache-2.0
// The shapes gx-web sends (crates/gx-web/src/{board,ask,lobby}.rs).

export interface CardView {
  id: number;
  name: string;
  face_down?: boolean;
  types: string;
  mana_cost?: string;
  is_token?: boolean;
  is_copy?: boolean;
  tapped: boolean;
  power: number;
  toughness: number;
  damage: number;
  printed_pt?: string;
  attacking: boolean;
  counters?: Record<string, number>;
  keywords?: string[];
  attached_to?: number;
  controller: number;
  owner: number;
  summon_sick: boolean;
  commander?: boolean;
}

export interface PlayerView {
  seat: number;
  name: string;
  life: number;
  lost: boolean;
  library_size: number;
  hand_size: number;
  graveyard_size: number;
  hand: CardView[];
  battlefield: CardView[];
  graveyard: CardView[];
  exile: CardView[];
  pool: Record<string, number>;
  command: CardView[];
  commanders: CardView[];
  commander_casts: number[];
  cmd_damage?: Record<string, number>;
  lost_to?: string;
}

export interface StackItem {
  id: number;
  kind: string;
  name: string;
  controller: number;
  targets: { player: number; obj?: number; is_player: boolean }[];
}

export interface Option {
  index: number;
  kind: string;
  label: string;
  obj?: number;
  player: number;
  zone?: string;
  amount?: number;
  attacker?: number;
  ability?: number;
}

export interface ManaCost { generic: number; mana: number[] }

export interface Decision {
  seq: number;
  player: number;
  kind: string;
  prompt: string;
  options: Option[];
  min: number;
  max: number;
  topic?: string;
  obj?: number;
  mana_payment?: { card: number; cost: ManaCost; owed: ManaCost; pool: number[] };
}

export interface View {
  viewer: number;
  turn: number;
  step: string;
  phase: string;
  active: number;
  priority: number;
  over: boolean;
  draw: boolean;
  winner?: number;
  players: PlayerView[];
  stack: StackItem[];
  decision: Decision | null;
}

export interface LogEntry { event: { seq: number; kind: string; player: number; to?: string }; line: string }

export interface LobbyInfo {
  engine: string;
  seats: number;
  bots: number[];
  cards: boolean;
  carddb: boolean;
  persisted: boolean;
  art: boolean;
  tables: number;
  table_cap: number;
}

export interface DeckSummary {
  id: string;
  name: string;
  source: 'built-in' | 'saved';
  commander: string;
  identity: string;
  cards: number;
  playable: boolean;
  unsupported: number;
  problem?: string;
  /** Only on an import's answer: false when the list was not kept. */
  saved?: boolean;
}

export interface CardFacts {
  oracle_id: string;
  name: string;
  count?: number;
  commander?: boolean;
  supported: boolean;
  reasons: string[];
  text?: string;
  type_line?: string;
  mana_cost?: string;
  mana_value?: string;
  colors?: string;
  identity?: string;
  keywords?: string;
  layout?: string;
  commander_legality?: string;
  printing_count?: number;
  printings?: { set: string; number: string; rarity: string; released: string }[];
  art?: string;
}

export interface Started { id: string; seat: number; token: string; join: string }
