// Pure TypeScript types & layout/filter/formatting helpers for Phase 8B/8C Training Progression
// (Skill Tree Blueprint DAG + Problem Sheets + 0-100 Proficiency + Milestone Achievements).
// Free of `nsh` runtime imports so unit tests can exercise all logic headlessly.

import type { LocalizedText } from "../i18n";
import { DEFAULT_SUBMISSIONS_FILTER, type SubmissionsFilter } from "./types";

export type MasteryLevel = "untouched" | "learning" | "novice" | "familiar" | "proficient";
export type SkillManualStatus = "auto" | "learning" | "proficient";
export type ProficiencySource = "none" | "sheet" | "tags" | "snippet";
export type SheetSourceKind = "builtin" | "plugin" | "workspace";
export type AchievementKind = "tiered" | "highlight" | "hidden";
export type ProgressionSubTab = "skills" | "sheets" | "achievements";
export type AchievementFilter = "all" | "unlocked" | "in_progress" | "easter_egg";
export type SheetItemFilter = "all" | "unsolved" | "required";

export interface ProgressionPresetOption {
  id: string;
  name: LocalizedText;
}

export interface SkillTreeSummary {
  total_nodes: number;
  lit_nodes: number;
  proficient_nodes: number;
  familiar_nodes: number;
  novice_nodes: number;
  learning_nodes: number;
  inferred_nodes: number;
  untouched_nodes: number;
  verified_snippets_total: number;
}

export interface SkillDomainState {
  id: string;
  name: LocalizedText;
  order: number;
  total_nodes: number;
  lit_nodes: number;
  proficient_nodes: number;
  verified_snippets: number;
  has_recommended_next: boolean;
  unique_solves: number;
}

export interface MatchedProblemRef {
  platform: string;
  problem_key: string;
  title?: string | null;
  url?: string | null;
  rating?: number | null;
  effective_priority?: number | null;
  difficulty_label?: string | null;
  difficulty_label_en?: string | null;
  difficulty_color?: string | null;
  solved_at: number;
  solved_date: string;
  library_problem_id?: string | null;
  has_editorial: boolean;
}

export interface MatchedSnippetRef {
  slug: string;
  title: string;
  verified_at: number;
}

export interface NextLevelGap {
  target_level: MasteryLevel;
  proficiency_needed: number;
  required_items_remaining: number;
}

export interface SheetAttribution {
  author: string;
  license?: string | null;
  source_url?: string | null;
  homepage_url?: string | null;
  notice?: LocalizedText | null;
}

export interface ProblemSheetItemState {
  platform?: string | null;
  problem_key?: string | null;
  problem_id?: string | null;
  title: string;
  url?: string | null;
  rating?: number | null;
  difficulty_label?: string | null;
  difficulty_label_en?: string | null;
  difficulty_color?: string | null;
  required: boolean;
  note?: LocalizedText | null;
  solved: boolean;
  solved_by_oj: boolean;
  solved_at?: number | null;
  solved_date?: string | null;
  library_problem_id?: string | null;
  has_editorial: boolean;
}

export interface ProblemSheetSectionState {
  id: string;
  name: LocalizedText;
  description?: LocalizedText | null;
  skill_nodes: string[];
  items: ProblemSheetItemState[];
  total_items: number;
  solved_items: number;
  required_items: number;
  solved_required_items: number;
  optional_items: number;
  solved_optional_items: number;
  completed: boolean;
  proficiency: number;
}

export interface ProblemSheetState {
  id: string;
  name: LocalizedText;
  description?: LocalizedText | null;
  source: SheetSourceKind;
  plugin_id?: string | null;
  editable: boolean;
  attribution?: SheetAttribution | null;
  sections: ProblemSheetSectionState[];
  total_sections: number;
  completed_sections: number;
  total_items: number;
  solved_items: number;
  required_items: number;
  solved_required_items: number;
  completed: boolean;
}

export interface BoundSheetSectionRef {
  sheet_id: string;
  sheet_name: LocalizedText;
  section_id: string;
  section_name: LocalizedText;
  total_items: number;
  solved_items: number;
  required_items: number;
  solved_required_items: number;
}

export type RecommendationReason = "in_progress" | "ready";

export interface RecommendedProblem {
  domain_id: string;
  sheet_id: string;
  sheet_name: LocalizedText;
  section_id: string;
  section_name: LocalizedText;
  node_id: string;
  node_name: LocalizedText;
  platform?: string | null;
  problem_key?: string | null;
  problem_id?: string | null;
  title: string;
  url?: string | null;
  required: boolean;
  note?: LocalizedText | null;
  reason: RecommendationReason;
  proficiency: number;
}

export interface ToggleSheetItemAcRequest {
  platform?: string | null;
  problem_key?: string | null;
  problem_id?: string | null;
  title?: string | null;
  url?: string | null;
  rating?: number | null;
  solved: boolean;
}

export interface SkillNodeState {
  id: string;
  domain: string;
  name: LocalizedText;
  /** Left-to-right canvas layer (longest in-domain prerequisite chain), derived by Core. */
  layer: number;
  prereqs: string[];
  tags: string[];
  level: MasteryLevel;
  proven_level: MasteryLevel;
  manual_status: SkillManualStatus;
  self_assessed: boolean;
  /** Untouched, but a downstream skill is already familiar+ (display only). */
  inferred: boolean;
  recommended_next: boolean;
  proficiency: number;
  proficiency_source: ProficiencySource;
  solves: number;
  max_rating?: number | null;
  bound_sections: BoundSheetSectionRef[];
  verified_snippets: MatchedSnippetRef[];
  recent_problems: MatchedProblemRef[];
  next_level_gap?: NextLevelGap | null;
}

export interface AchievementTierUnlock {
  tier: number;
  threshold: number;
  unlocked_at: number;
  unlocked_date: string;
  trigger_label?: string | null;
}

export interface AchievementState {
  id: string;
  title: LocalizedText;
  description: LocalizedText;
  icon: string;
  kind: AchievementKind;
  hidden_hint: LocalizedText;
  unit: LocalizedText;
  tiers: number[];
  display_tier: number;
  current_tier: number;
  max_tier: number;
  unlocked: boolean;
  is_new: boolean;
  current_value: number;
  next_threshold?: number | null;
  unlocked_at?: number | null;
  unlocked_date?: string | null;
  trigger_label?: string | null;
  tier_unlocks: AchievementTierUnlock[];
}

export interface NewlyUnlockedAchievement {
  id: string;
  title: LocalizedText;
  tier: number;
  display_tier: number;
  kind: AchievementKind;
  trigger_label?: string | null;
}

export interface AchievementSummary {
  total_count: number;
  unlocked_count: number;
  earned_tiers: number;
  total_tiers: number;
  unread_count: number;
  latest_unlocked_id?: string | null;
}

export type SkillPracticePlatform = "luogu" | "codeforces" | "atcoder";

export interface TrainingProgression {
  active_preset_id: string;
  active_preset_name: LocalizedText;
  available_presets: ProgressionPresetOption[];
  fallback_notice?: LocalizedText | null;
  tree_summary: SkillTreeSummary;
  domains: SkillDomainState[];
  nodes: SkillNodeState[];
  recommended_next_ids: string[];
  recommended_problems: RecommendedProblem[];
  skill_recommendations?: Partial<Record<SkillPracticePlatform, RecommendedProblem[]>>;
  skill_practice?: ProblemSheetState | null;
  sheets: ProblemSheetState[];
  achievement_summary: AchievementSummary;
  achievements: AchievementState[];
  newly_unlocked: NewlyUnlockedAchievement[];
  /** Optional config files that were ignored (e.g. a broken `training/skill-states.toml`). */
  warnings?: ConfigFileIssue[];
}

/** A user-editable config file problem reported by Core (`invalid_config`). */
export interface ConfigFileIssue {
  file: string;
  line?: number | null;
  column?: number | null;
  message: string;
}

// ── Blueprint DAG Layout (8D §3.1: auto layering, barycenter ordering, routed long edges) ──

export const DAG_NODE_W = 160;
export const DAG_NODE_H = 44;
export const DAG_COL_GAP = 64;
export const DAG_ROW_GAP = 16;
/** Vertical slot taken by a long edge passing through a layer. */
export const DAG_LANE_H = 12;
export const DAG_PAD_X = 48;
export const DAG_PAD_Y = 48;
const DAG_SWEEPS = 12;

export interface DagNodeLayout {
  node: SkillNodeState;
  col: number;
  row: number;
  x: number;
  y: number;
}

export type DagEdgeKind = "lit" | "recommended" | "unlit";

export interface DagPoint {
  x: number;
  y: number;
}

export interface DagEdgeLayout {
  key: string;
  fromId: string;
  toId: string;
  /**
   * Polyline anchors: source right-middle, then an (enter, exit) pair per layer the edge passes
   * through (a reserved lane, never a card), then target left-middle. Even segments (gaps between
   * layers) are drawn as horizontal-tangent Béziers, odd segments as straight lane runs.
   */
  points: DagPoint[];
  kind: DagEdgeKind;
}

export interface DomainDagLayout {
  nodes: DagNodeLayout[];
  edges: DagEdgeLayout[];
  width: number;
  height: number;
  columnCount: number;
}

export function isLitLevel(level: MasteryLevel): boolean {
  return level === "novice" || level === "familiar" || level === "proficient";
}

/** Lit for layout/edge purposes: proven/manual lit, or inferred from a downstream skill. */
export function isKnownNode(node: Pick<SkillNodeState, "level" | "inferred">): boolean {
  return isLitLevel(node.level) || node.inferred === true;
}

export function edgeKey(fromId: string, toId: string): string {
  return `${fromId}->${toId}`;
}

type LayoutItem =
  | { kind: "node"; id: string; node: SkillNodeState }
  | { kind: "lane"; id: string; edge: string };

/** Counts edge crossings between two adjacent ordered layers (`links` are index pairs). */
function countLayerCrossings(links: Array<[number, number]>): number {
  let crossings = 0;
  for (let i = 0; i < links.length; i += 1) {
    for (let j = i + 1; j < links.length; j += 1) {
      const [a1, b1] = links[i];
      const [a2, b2] = links[j];
      if ((a1 - a2) * (b1 - b2) < 0) crossings += 1;
    }
  }
  return crossings;
}

/**
 * Lays out one domain as a left-to-right layered DAG (Sugiyama):
 * 1. layers come from Core (`node.layer`, longest in-domain prerequisite chain), so every edge
 *    points strictly rightwards and no two nodes of the same layer are linked;
 * 2. edges spanning several layers get a thin reserved lane in each intermediate layer, so they
 *    never run underneath a card;
 * 3. the order inside each layer is refined with alternating barycenter sweeps, keeping the
 *    ordering with the fewest crossings (ties keep declaration order — fully deterministic).
 */
export function layoutDomainDag(domainNodes: readonly SkillNodeState[]): DomainDagLayout {
  if (domainNodes.length === 0) {
    return {
      nodes: [],
      edges: [],
      width: DAG_PAD_X * 2 + DAG_NODE_W,
      height: DAG_PAD_Y * 2 + DAG_NODE_H,
      columnCount: 0,
    };
  }

  const byId = new Map<string, SkillNodeState>();
  for (const n of domainNodes) byId.set(n.id, n);

  // Compact layer indices (a domain may skip a Core layer after filtering).
  const rawLayers = [...new Set(domainNodes.map((n) => Math.max(0, Math.floor(n.layer ?? 0))))].sort(
    (a, b) => a - b,
  );
  const layerOf = new Map<string, number>();
  for (const n of domainNodes) layerOf.set(n.id, rawLayers.indexOf(Math.max(0, Math.floor(n.layer ?? 0))));
  const layerCount = rawLayers.length;

  const layers: LayoutItem[][] = Array.from({ length: layerCount }, () => []);
  for (const n of domainNodes) layers[layerOf.get(n.id)!].push({ kind: "node", id: n.id, node: n });

  // Edge chains through lanes: from -> lane(s) -> to. Links connect items in adjacent layers.
  interface Chain {
    key: string;
    from: SkillNodeState;
    to: SkillNodeState;
    ids: string[];
  }
  const chains: Chain[] = [];
  const up = new Map<string, string[]>(); // item -> neighbours in the previous layer
  const down = new Map<string, string[]>(); // item -> neighbours in the next layer
  const link = (a: string, b: string) => {
    (down.get(a) ?? down.set(a, []).get(a)!).push(b);
    (up.get(b) ?? up.set(b, []).get(b)!).push(a);
  };
  for (const to of domainNodes) {
    for (const pre of to.prereqs) {
      const from = byId.get(pre);
      if (!from) continue;
      const lf = layerOf.get(from.id)!;
      const lt = layerOf.get(to.id)!;
      if (lf >= lt) continue; // cannot happen with Core layers; never draw backwards
      const key = edgeKey(from.id, to.id);
      const ids = [from.id];
      for (let l = lf + 1; l < lt; l += 1) {
        const laneId = `lane:${key}:${l}`;
        layers[l].push({ kind: "lane", id: laneId, edge: key });
        ids.push(laneId);
      }
      ids.push(to.id);
      for (let i = 0; i + 1 < ids.length; i += 1) link(ids[i], ids[i + 1]);
      chains.push({ key, from, to, ids });
    }
  }

  const position = (order: LayoutItem[][]) => {
    const pos = new Map<string, number>();
    for (const layer of order) layer.forEach((item, i) => pos.set(item.id, i));
    return pos;
  };
  const totalCrossings = (order: LayoutItem[][]) => {
    const pos = position(order);
    let total = 0;
    for (let l = 0; l + 1 < order.length; l += 1) {
      const links: Array<[number, number]> = [];
      for (const item of order[l]) {
        for (const nb of down.get(item.id) ?? []) links.push([pos.get(item.id)!, pos.get(nb)!]);
      }
      total += countLayerCrossings(links);
    }
    return total;
  };
  const sortByBarycenter = (layer: LayoutItem[], neighbours: Map<string, string[]>, pos: Map<string, number>) => {
    const keyed = layer.map((item, i) => {
      const nbs = neighbours.get(item.id) ?? [];
      const bary = nbs.length > 0 ? nbs.reduce((s, id) => s + pos.get(id)!, 0) / nbs.length : i;
      return { item, bary, i };
    });
    keyed.sort((a, b) => a.bary - b.bary || a.i - b.i);
    return keyed.map((k) => k.item);
  };

  let order = layers.map((l) => [...l]);
  let best = order.map((l) => [...l]);
  let bestCrossings = totalCrossings(best);
  for (let sweep = 0; sweep < DAG_SWEEPS && bestCrossings > 0; sweep += 1) {
    const downward = sweep % 2 === 0;
    const pos = position(order);
    if (downward) {
      for (let l = 1; l < layerCount; l += 1) {
        order[l] = sortByBarycenter(order[l], up, pos);
        order[l].forEach((item, i) => pos.set(item.id, i));
      }
    } else {
      for (let l = layerCount - 2; l >= 0; l -= 1) {
        order[l] = sortByBarycenter(order[l], down, pos);
        order[l].forEach((item, i) => pos.set(item.id, i));
      }
    }
    const c = totalCrossings(order);
    if (c < bestCrossings) {
      bestCrossings = c;
      best = order.map((l) => [...l]);
    }
  }
  order = best;

  // Coordinates: stack each layer (cards + thin lanes), then centre it vertically.
  const slotH = (item: LayoutItem) => (item.kind === "node" ? DAG_NODE_H : DAG_LANE_H);
  const layerHeight = (layer: LayoutItem[]) =>
    layer.reduce((h, item) => h + slotH(item), 0) + Math.max(0, layer.length - 1) * DAG_ROW_GAP;
  const contentH = Math.max(DAG_NODE_H, ...order.map(layerHeight));
  const contentW = layerCount * DAG_NODE_W + Math.max(0, layerCount - 1) * DAG_COL_GAP;

  const nodes: DagNodeLayout[] = [];
  const nodeLayout = new Map<string, DagNodeLayout>();
  const laneMidY = new Map<string, number>();
  order.forEach((layer, col) => {
    const x = DAG_PAD_X + col * (DAG_NODE_W + DAG_COL_GAP);
    let y = DAG_PAD_Y + Math.round((contentH - layerHeight(layer)) / 2);
    let row = 0;
    for (const item of layer) {
      if (item.kind === "node") {
        const nl: DagNodeLayout = { node: item.node, col, row, x, y };
        nodes.push(nl);
        nodeLayout.set(item.id, nl);
        row += 1;
      } else {
        laneMidY.set(item.id, y + DAG_LANE_H / 2);
      }
      y += slotH(item) + DAG_ROW_GAP;
    }
  });

  const edges: DagEdgeLayout[] = chains.map((chain) => {
    const fromL = nodeLayout.get(chain.from.id)!;
    const toL = nodeLayout.get(chain.to.id)!;
    const points: DagPoint[] = [{ x: fromL.x + DAG_NODE_W, y: fromL.y + DAG_NODE_H / 2 }];
    const lanes = chain.ids.slice(1, -1);
    lanes.forEach((id, i) => {
      const col = fromL.col + 1 + i;
      const x = DAG_PAD_X + col * (DAG_NODE_W + DAG_COL_GAP);
      const y = laneMidY.get(id)!;
      points.push({ x, y }, { x: x + DAG_NODE_W, y });
    });
    points.push({ x: toL.x, y: toL.y + DAG_NODE_H / 2 });

    const fromKnown = isKnownNode(chain.from);
    let kind: DagEdgeKind = "unlit";
    if (fromKnown && isKnownNode(chain.to)) kind = "lit";
    else if (fromKnown && chain.to.recommended_next) kind = "recommended";
    return { key: chain.key, fromId: chain.from.id, toId: chain.to.id, points, kind };
  });

  return {
    nodes,
    edges,
    width: contentW + DAG_PAD_X * 2,
    height: contentH + DAG_PAD_Y * 2,
    columnCount: layerCount,
  };
}

/** Total crossings of a computed layout (for tests): pairs of edge segments between the same
 * two adjacent layers whose endpoints are in opposite vertical order. */
export function countDagCrossings(layout: DomainDagLayout): number {
  const segs = new Map<number, Array<[number, number]>>();
  for (const e of layout.edges) {
    for (let i = 0; i + 1 < e.points.length; i += 2) {
      const a = e.points[i];
      const b = e.points[i + 1];
      const gap = Math.round(a.x);
      (segs.get(gap) ?? segs.set(gap, []).get(gap)!).push([a.y, b.y]);
    }
  }
  let total = 0;
  for (const list of segs.values()) total += countLayerCrossings(list);
  return total;
}

export interface ChainHighlight {
  activeNodeIds: Set<string>;
  activeEdgeKeys: Set<string>;
}

/**
 * Computes bidirectional DAG lineage (full upstream prerequisite chain + full downstream unlock chain)
 * for `hoveredId` within `domainNodes`.
 */
export function computeChainHighlight(
  domainNodes: readonly SkillNodeState[],
  hoveredId: string | null,
): ChainHighlight {
  const activeNodeIds = new Set<string>();
  const activeEdgeKeys = new Set<string>();
  if (!hoveredId) return { activeNodeIds, activeEdgeKeys };

  const byId = new Map<string, SkillNodeState>();
  const childrenMap = new Map<string, string[]>();
  for (const n of domainNodes) {
    byId.set(n.id, n);
  }
  if (!byId.has(hoveredId)) return { activeNodeIds, activeEdgeKeys };

  for (const n of domainNodes) {
    for (const p of n.prereqs) {
      if (!byId.has(p)) continue;
      const list = childrenMap.get(p) ?? [];
      list.push(n.id);
      childrenMap.set(p, list);
    }
  }

  activeNodeIds.add(hoveredId);

  const upQueue: string[] = [hoveredId];
  const upVisited = new Set<string>([hoveredId]);
  while (upQueue.length > 0) {
    const cur = upQueue.shift()!;
    const node = byId.get(cur);
    if (!node) continue;
    for (const prereq of node.prereqs) {
      if (!byId.has(prereq)) continue;
      activeEdgeKeys.add(edgeKey(prereq, cur));
      activeNodeIds.add(prereq);
      if (!upVisited.has(prereq)) {
        upVisited.add(prereq);
        upQueue.push(prereq);
      }
    }
  }

  const downQueue: string[] = [hoveredId];
  const downVisited = new Set<string>([hoveredId]);
  while (downQueue.length > 0) {
    const cur = downQueue.shift()!;
    const children = childrenMap.get(cur) ?? [];
    for (const child of children) {
      activeEdgeKeys.add(edgeKey(cur, child));
      activeNodeIds.add(child);
      if (!downVisited.has(child)) {
        downVisited.add(child);
        downQueue.push(child);
      }
    }
  }

  return { activeNodeIds, activeEdgeKeys };
}

export const DAG_MIN_SCALE = 0.35;
export const DAG_MAX_SCALE = 1.6;

export interface DagTransform {
  scale: number;
  tx: number;
  ty: number;
}

export function clampDagScale(scale: number): number {
  return Math.min(DAG_MAX_SCALE, Math.max(DAG_MIN_SCALE, Math.round(scale * 1000) / 1000));
}

/** Computes a centered fit-to-viewport transform for a domain DAG canvas. */
export function computeFitTransform(
  contentW: number,
  contentH: number,
  viewportW: number,
  viewportH: number,
): DagTransform {
  if (contentW <= 0 || contentH <= 0 || viewportW <= 0 || viewportH <= 0) {
    return { scale: 1, tx: 0, ty: 0 };
  }
  const usableW = Math.max(120, viewportW - 32);
  const usableH = Math.max(120, viewportH - 80);
  const rawScale = Math.min(usableW / contentW, usableH / contentH, 1.05);
  const scale = clampDagScale(rawScale);
  const tx = Math.round((viewportW - contentW * scale) / 2);
  const ty = Math.round((viewportH - contentH * scale) / 2) - 8;
  return { scale, tx, ty };
}

/** Computes a new transform after zooming toward a focal point `(pivotX, pivotY)` in viewport coordinates. */
export function zoomAtPoint(
  cur: DagTransform,
  nextScaleRaw: number,
  pivotX: number,
  pivotY: number,
): DagTransform {
  const nextScale = clampDagScale(nextScaleRaw);
  if (Math.abs(nextScale - cur.scale) < 1e-4) return cur;
  const ratio = nextScale / cur.scale;
  const tx = pivotX - (pivotX - cur.tx) * ratio;
  const ty = pivotY - (pivotY - cur.ty) * ratio;
  return { scale: nextScale, tx, ty };
}

// ── Problem Sheets Filtering & Lookup Helpers (Phase 8C) ────────────────────

export interface FilteredSheetSection {
  section: ProblemSheetSectionState;
  items: ProblemSheetItemState[];
}

/** Filters a sheet's sections and items by completion/required status and search query. */
export function filterSheetSections(
  sections: readonly ProblemSheetSectionState[],
  filter: SheetItemFilter,
  search: string,
  resolveText: (text: LocalizedText | null | undefined) => string,
): FilteredSheetSection[] {
  const q = search.trim().toLowerCase();
  const hasFilter = filter !== "all" || q.length > 0;
  const result: FilteredSheetSection[] = [];

  for (const sec of sections) {
    const secNameMatch = q.length > 0 && resolveText(sec.name).toLowerCase().includes(q);
    const matchedItems = sec.items.filter((item) => {
      if (filter === "unsolved" && item.solved) return false;
      if (filter === "required" && !item.required) return false;
      if (q.length > 0 && !secNameMatch) {
        const hay = [
          item.title,
          item.problem_key ?? "",
          item.problem_id ?? "",
          item.platform ?? "",
          resolveText(item.note),
        ]
          .join(" ")
          .toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (matchedItems.length > 0 || !hasFilter) {
      result.push({ section: sec, items: matchedItems });
    }
  }
  return result;
}

export interface SheetSectionGroup {
  /** Domain ID, `"other"` for unbound sections, or `""` when the sheet is not domain-related. */
  id: string;
  name: string;
  sections: ProblemSheetSectionState[];
  completed: number;
  solvedItems: number;
  totalItems: number;
}

/**
 * Groups a sheet's sections by the domain of their first bound skill node (8D §5.3), in domain
 * order; unbound sections go to a trailing "other" group. A sheet with no domain-bound section at
 * all yields a single flat group with an empty `id`.
 */
export function groupSheetSections(
  sections: readonly ProblemSheetSectionState[],
  nodeById: ReadonlyMap<string, Pick<SkillNodeState, "domain">>,
  domains: readonly Pick<SkillDomainState, "id" | "name" | "order">[],
  otherLabel: string,
  resolveText: (text: LocalizedText | null | undefined) => string,
): SheetSectionGroup[] {
  const domainOf = (sec: ProblemSheetSectionState) => {
    for (const nid of sec.skill_nodes) {
      const d = nodeById.get(nid)?.domain;
      if (d && domains.some((dom) => dom.id === d)) return d;
    }
    return undefined;
  };
  const make = (id: string, name: string, secs: ProblemSheetSectionState[]): SheetSectionGroup => ({
    id,
    name,
    sections: secs,
    completed: secs.filter((s) => s.completed).length,
    solvedItems: secs.reduce((sum, s) => sum + s.solved_items, 0),
    totalItems: secs.reduce((sum, s) => sum + s.total_items, 0),
  });
  if (!sections.some((sec) => domainOf(sec) !== undefined)) {
    return sections.length > 0 ? [make("", "", [...sections])] : [];
  }
  const byDomain = new Map<string, ProblemSheetSectionState[]>();
  const other: ProblemSheetSectionState[] = [];
  for (const sec of sections) {
    const d = domainOf(sec);
    if (d) (byDomain.get(d) ?? byDomain.set(d, []).get(d)!).push(sec);
    else other.push(sec);
  }
  const ordered = [...domains].sort((a, b) => a.order - b.order);
  const groups = ordered
    .filter((d) => byDomain.has(d.id))
    .map((d) => make(d.id, resolveText(d.name) || d.id, byDomain.get(d.id)!));
  if (other.length > 0) groups.push(make("other", otherLabel, other));
  return groups;
}

export interface ResolvedBoundSection {
  ref: BoundSheetSectionRef;
  section?: ProblemSheetSectionState;
}

/** Resolves bound sheet section references on a skill node against the loaded sheets list. */
export function resolveBoundSections(
  sheets: readonly ProblemSheetState[],
  boundRefs: readonly BoundSheetSectionRef[],
): ResolvedBoundSection[] {
  return boundRefs.map((ref) => {
    const sheet = sheets.find((s) => s.id === ref.sheet_id);
    const section = sheet?.sections.find((sec) => sec.id === ref.section_id);
    return { ref, section };
  });
}

/** Stable identity key for a sheet item row. */
export function sheetItemKey(item: {
  platform?: string | null;
  problem_key?: string | null;
  problem_id?: string | null;
  title: string;
}): string {
  if (item.problem_id) return `lib:${item.problem_id}`;
  if (item.platform && item.problem_key) return `${item.platform.toLowerCase()}:${item.problem_key}`;
  return `title:${item.title}`;
}

/** Validates a workspace sheet or section ID (`^[a-z0-9][a-z0-9:_-]{0,63}$`). */
export function isValidSheetSlug(id: string): boolean {
  return /^[a-z0-9][a-z0-9:_-]{0,63}$/.test(id.trim());
}

// ── Achievement Filtering & Toast Formatting ────────────────────────────────

export function filterAchievements(
  items: readonly AchievementState[],
  filter: AchievementFilter,
): AchievementState[] {
  switch (filter) {
    case "all":
      return [...items];
    case "unlocked":
      return items.filter((a) => a.unlocked);
    case "in_progress":
      return items.filter((a) => !a.unlocked && a.kind !== "hidden");
    case "easter_egg":
      return items.filter((a) => a.kind === "highlight" || a.kind === "hidden");
  }
}

export function formatNewlyUnlockedToastText(
  newlyUnlocked: readonly NewlyUnlockedAchievement[],
  resolveText: (text: LocalizedText) => string,
  formatters: {
    single: (title: string) => string;
    multiple: (count: number) => string;
  },
): string | null {
  if (newlyUnlocked.length === 0) return null;
  if (newlyUnlocked.length === 1) {
    const title = resolveText(newlyUnlocked[0].title) || newlyUnlocked[0].id;
    return formatters.single(title);
  }
  return formatters.multiple(newlyUnlocked.length);
}

export function romanTier(tier: number): string {
  switch (tier) {
    case 1:
      return "I";
    case 2:
      return "II";
    case 3:
      return "III";
    case 4:
      return "IV";
    default:
      return "";
  }
}

// ── Optimistic Manual Skill Status Update ───────────────────────────────────

function recomputeProgressionCounts(
  prog: TrainingProgression,
  nextNodes: SkillNodeState[],
): TrainingProgression {
  let lit = 0;
  let proficient = 0;
  let familiar = 0;
  let novice = 0;
  let learning = 0;
  let inferred = 0;
  let untouched = 0;
  for (const n of nextNodes) {
    if (isLitLevel(n.level)) lit += 1;
    if (n.level === "proficient") proficient += 1;
    if (n.level === "familiar") familiar += 1;
    if (n.level === "novice") novice += 1;
    if (n.level === "learning") learning += 1;
    if (n.inferred) inferred += 1;
    if (n.level === "untouched") untouched += 1;
  }

  const nextDomains = prog.domains.map((d) => {
    const dn = nextNodes.filter((n) => n.domain === d.id);
    return {
      ...d,
      lit_nodes: dn.filter((n) => isLitLevel(n.level)).length,
      proficient_nodes: dn.filter((n) => n.level === "proficient").length,
      has_recommended_next: dn.some((n) => n.recommended_next),
    };
  });

  return {
    ...prog,
    nodes: nextNodes,
    domains: nextDomains,
    tree_summary: {
      ...prog.tree_summary,
      lit_nodes: lit,
      proficient_nodes: proficient,
      familiar_nodes: familiar,
      novice_nodes: novice,
      learning_nodes: learning,
      inferred_nodes: inferred,
      untouched_nodes: untouched,
    },
  };
}

/**
 * Applies a manual status change optimistically so the UI responds in 1 frame before the
 * Rust Core returns the recomputed `TrainingProgression`.
 */
export function applyOptimisticSkillStatus(
  prog: TrainingProgression,
  nodeId: string,
  status: SkillManualStatus,
): TrainingProgression {
  const nextNodes = prog.nodes.map((n) => {
    if (n.id !== nodeId) return n;
    let level: MasteryLevel = n.proven_level;
    let selfAssessed = false;
    let inferred = n.inferred;
    if (status === "learning") {
      level = "learning";
      inferred = false;
    } else if (status === "proficient") {
      level = "proficient";
      selfAssessed = n.proven_level !== "proficient";
      inferred = false;
    }
    return {
      ...n,
      manual_status: status,
      level,
      self_assessed: selfAssessed,
      inferred,
      recommended_next: level === "untouched" ? n.recommended_next : false,
    };
  });

  return recomputeProgressionCounts(prog, nextNodes);
}

/**
 * Applies a domain-wide manual status change optimistically (Phase 8E A-7).
 */
export function applyOptimisticDomainSkillStatus(
  prog: TrainingProgression,
  domainId: string,
  status: SkillManualStatus,
): TrainingProgression {
  const nextNodes = prog.nodes.map((n) => {
    if (n.domain !== domainId) return n;
    if (status === "proficient") {
      if (n.level === "proficient") return n;
      return {
        ...n,
        manual_status: "proficient" as const,
        level: "proficient" as const,
        self_assessed: n.proven_level !== "proficient",
        inferred: false,
        recommended_next: false,
      };
    }
    if (status === "auto") {
      return {
        ...n,
        manual_status: "auto" as const,
        level: n.proven_level,
        self_assessed: false,
      };
    }
    return {
      ...n,
      manual_status: status,
      level: "learning" as const,
      self_assessed: false,
      inferred: false,
      recommended_next: false,
    };
  });
  return recomputeProgressionCounts(prog, nextNodes);
}

/**
 * Finds the nearest downstream proven (familiar or proficient) skill node that triggered
 * inference for `nodeId`, so the inspector can show "由「X」推断" (Phase 8E A-8).
 */
export function findInferredSourceNode(
  allNodes: readonly SkillNodeState[],
  nodeId: string,
): SkillNodeState | undefined {
  const childrenMap = new Map<string, SkillNodeState[]>();
  for (const n of allNodes) {
    for (const pre of n.prereqs) {
      const list = childrenMap.get(pre);
      if (list) list.push(n);
      else childrenMap.set(pre, [n]);
    }
  }
  const visited = new Set<string>([nodeId]);
  const queue: string[] = [nodeId];
  while (queue.length > 0) {
    const cur = queue.shift()!;
    for (const child of childrenMap.get(cur) ?? []) {
      if (visited.has(child.id)) continue;
      visited.add(child.id);
      if (child.proven_level === "familiar" || child.proven_level === "proficient") {
        return child;
      }
      queue.push(child.id);
    }
  }
  return undefined;
}

/** Builds a SubmissionsFilter when drilling down from a skill node inspector to Submissions tab. */
export function drilldownFromSkillNode(node: SkillNodeState): SubmissionsFilter {
  const primaryTag = node.tags[0] ?? node.id;
  return {
    ...DEFAULT_SUBMISSIONS_FILTER,
    byProblem: true,
    verdict: "AC",
    tag: primaryTag,
  };
}
