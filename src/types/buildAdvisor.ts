export type Values = Record<string, number>;
export interface Gear {
  name: string;
  kind: string;
  raw: Values;
  q20: Values;
  requirements: Values;
  uncertain: boolean;
  active: boolean;
  reconstructed?: boolean;
}
export type Slots = Record<string, Gear>;
export interface Build {
  className: string;
  ascendancy: string;
  level: number | null;
  skill: string;
  skillLevel?: number | null;
  inferredOffence: string;
  singleSkill: boolean;
  conflict: boolean;
  tree: string;
  config: string;
  itemSet: string;
  weaponSet: number;
  skillSet: string;
  stats: Values;
  gear: Slots;
}
export interface Preferences {
  listings: boolean;
  primary: string;
  offence: string;
  actual: boolean;
}
export interface Profile {
  id: string;
  rev: number;
  label: string;
  binding: string | null;
  active: boolean;
  updatedAt: number;
}
export interface Library {
  generation: number;
  league: string;
  who: string | null;
  enabled: boolean;
  active: string | null;
  profiles: Profile[];
}
export interface Detail {
  base: Build;
  current: Slots;
  overrides: string[];
  preferences: Preferences;
}
export interface Context {
  token: string;
  preferences: Preferences;
}
export type Candidate =
  | { source: "clipboard"; text: string }
  | { source: "listing"; json: string; twice: boolean };
export interface Row {
  metric: string;
  total: boolean;
  before: number;
  after: number;
  delta: number;
  percent: number | null;
  scaling?: [number, number];
}
export interface Comparison {
  slot: string;
  equipped: string;
  skill?: string;
  assumptions?: string[];
  legal: boolean;
  warnings: string[];
  rows: Row[];
  metric: string | null;
  gain: number | null;
  tier: string | null;
  actual: boolean;
  basis?: string | null;
}
export type Mutation =
  | {
      action: "import";
      token: string;
      label: string;
      binding: string | null;
      enable: boolean;
      preferences: Preferences;
    }
  | { action: "enable"; enable: boolean }
  | { action: "select" | "clear" | "delete" }
  | { action: "options"; preferences: Preferences }
  | { action: "override"; slot: string; text: string | null };
