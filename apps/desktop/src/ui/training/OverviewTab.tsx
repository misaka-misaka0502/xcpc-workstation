// Training space View 1: Overview (Phase 8F-Refine §3) — a panoramic dashboard, top to bottom:
// header (cross-OJ numbers) → progress band (点亮 / 下一题 / 成就) → heatmap → 难度与标签 →
// OJ section. Unified data first, OJ-specific last; recent to long-term. No rules or cards:
// sections are separated by space (48) and titled by `SectionTitle` (O-1).

import { computed, Scroll, Text, View, type JSX } from "nsh";
import { Preview } from "xcpc-workstation/native";
import { resolveLocalized, t } from "../i18n";
import { FOCUS_RING, Segmented, TruncText } from "../kit";
import { showToast } from "../Toast";
import { PanelAnchorSpacer } from "../layout";
import { LINE_HEIGHT, RADIUS, SPACE, TOOLBAR, TYPE } from "../tokens";
import { DifficultyTrendCard } from "./DifficultyTrendCard";
import { TagDistributionCard } from "./DistributionsRow";
import { HeatmapCard } from "./HeatmapCard";
import { zhEn } from "./locale";
import { OnboardingEmptyState, type OnboardingOjSource } from "./OnboardingEmptyState";
import { SECTION_GAP, SECTION_HEAD_GAP, SectionTitle } from "./OverviewSection";
import type { TrainingProgression } from "./progressionLogic";
import { RatingChartCard } from "./RatingChartCard";
import type { DifficultyBucket, TimeWindow, TrainingDashboardData } from "./types";


/** One header cell: caption label, display number, caption sub line. 0 looks like any number. */
function HeaderMetric(props: { label: string; value: string; sub: string; testID?: string }) {
  return (
    <View testID={props.testID} style={{ flex: 1, minWidth: 0, gap: SPACE[4], alignItems: "center" }}>
      <Text style={TYPE.caption} class="text-muted-foreground">
        {props.label}
      </Text>
      <Text style={[TYPE.display, { fontVariant: ["tabular-nums"] }]} class="text-foreground">
        {props.value}
      </Text>
      <TruncText
        style={[TYPE.caption, { fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }]}
        class="text-muted-foreground"
      >
        {props.sub}
      </TruncText>
    </View>
  );
}

/** One progress-band column: a single click target; hover only tints its primary text (no blocks). */
function BandSegment(props: { label: string; onPress?: () => void; testID?: string; children?: JSX.Element }) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={props.onPress ? `group ${FOCUS_RING}` : undefined}
      style={{ flex: 1, minWidth: 0, gap: SPACE[4], alignItems: "center", borderRadius: RADIUS.xs }}
    >
      <Text style={TYPE.caption} class="text-muted-foreground">
        {props.label}
      </Text>
      <View style={{ height: LINE_HEIGHT.strong, maxWidth: "100%", flexDirection: "row", alignItems: "center", justifyContent: "center", gap: SPACE[8], minWidth: 0 }}>
        {props.children}
      </View>
    </View>
  );
}

/** The clickable text of a band column: foreground, link color while its column is hovered. */
const BAND_LINK = "text-foreground group-hover:text-ring";

function ProgressBand(props: {
  progression: TrainingProgression;
  onOpenSkillTree?: (opts?: { domainId?: string; nodeId?: string }) => void;
  onOpenAchievements?: () => void;
}) {
  const p = () => props.progression;
  const lit = () => p().tree_summary.lit_nodes;
  const total = () => p().tree_summary.total_nodes;
  const next = () => p().recommended_problems[0];
  const ach = () => p().achievement_summary;
  const latest = () => {
    const id = ach().latest_unlocked_id;
    const found = id ? p().achievements.find((a) => a.id === id) : undefined;
    return found ? resolveLocalized(found.title) : undefined;
  };
  // The skill tree opens on the next node to light, if any.
  const openSkills = () => {
    const id = p().recommended_next_ids[0];
    const node = id ? p().nodes.find((n) => n.id === id) : undefined;
    props.onOpenSkillTree?.(node ? { domainId: node.domain, nodeId: node.id } : undefined);
  };
  const openNext = () => {
    const rec = next();
    if (!rec) {
      props.onOpenSkillTree?.();
      return;
    }
    if (rec.url) {
      const res = Preview.openExternalUrl(rec.url);
      if (!res.ok && res.error) showToast({ tone: "issues", text: res.error });
    } else {
      props.onOpenSkillTree?.({ domainId: rec.domain_id, nodeId: rec.node_id });
    }
  };

  return (
    <View testID="training-progression-strip" style={{ flexDirection: "row", gap: SPACE[24] }}>
      <BandSegment testID="progression-strip-skills" label={zhEn("点亮", "Lit")} onPress={openSkills}>
        <Text style={[TYPE.strong, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class={BAND_LINK}>
          {`${lit()} / ${total()}`}
        </Text>
        <View style={{ width: 96, flexShrink: 1, height: SPACE[4], borderRadius: RADIUS.full, overflow: "hidden" }} class="bg-muted">
          <View class="bg-primary" style={{ width: `${total() > 0 ? (lit() / total()) * 100 : 0}%`, height: SPACE[4] }} />
        </View>
      </BandSegment>

      <BandSegment testID="progression-strip-next-problem" label={t("training.progression.stripNext")} onPress={openNext}>
        <If
          when={next()}
          else={
            <Text style={TYPE.body} class="text-secondary-foreground">
              {t("training.progression.stripAllLit")}
            </Text>
          }
        >
          {(rec) => (
            <>
              <TruncText style={[TYPE.body, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]} class={BAND_LINK}>
                {[rec().problem_key ?? rec().problem_id, rec().title].filter(Boolean).join(" ")}
              </TruncText>
              <TruncText style={[TYPE.caption, { flexShrink: 2, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-muted-foreground">
                {resolveLocalized(rec().node_name) || rec().node_id}
              </TruncText>
            </>
          )}
        </If>
      </BandSegment>

      <BandSegment testID="progression-strip-achievements" label={zhEn("成就", "Achievements")} onPress={props.onOpenAchievements}>
        <Text style={[TYPE.strong, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class={BAND_LINK}>
          {`${ach().unlocked_count} / ${ach().total_count}`}
        </Text>
        <If when={latest()}>
          <TruncText style={[TYPE.caption, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-muted-foreground">
            {zhEn(`最近：${latest()}`, `Latest: ${latest()}`)}
          </TruncText>
        </If>
      </BandSegment>
    </View>
  );
}

export function OverviewTab(props: {
  data: TrainingDashboardData | undefined;
  progression?: TrainingProgression;
  ojSources?: readonly OnboardingOjSource[];
  hasConfiguredAccounts?: boolean;
  window: TimeWindow;
  onWindowChange?: (w: TimeWindow) => void;
  onDrilldownBucket: (bucket: DifficultyBucket, platform?: string) => void;
  onDrilldownTag: (tag: string) => void;
  /** Skill-tree alias of an OJ tag (`segtree` -> 线段树). */
  tagName?: (tag: string) => string | undefined;
  onOpenSkillTree?: (opts?: { domainId?: string; nodeId?: string }) => void;
  onOpenAchievements?: () => void;
  onAccountConfigured?: (platform: string) => void;
  onOpenManualLog?: () => void;
}) {
  const d = () => props.data;
  const hasAnyData = () => {
    const cur = d();
    if (!cur) return false;
    return (
      cur.accounts.length > 0 ||
      Boolean(cur.has_local_records) ||
      cur.kpi.total_ac > 0 ||
      cur.kpi.total_submissions > 0 ||
      cur.rating_series.length > 0
    );
  };

  const windowItems = computed(() => [
    { value: "90d" as const, label: t("training.window.90d"), testID: "training-window-90d" },
    { value: "year" as const, label: t("training.window.year"), testID: "training-window-year" },
    { value: "all" as const, label: t("training.window.all"), testID: "training-window-all" },
  ]);

  return (
    <If
      when={hasAnyData()}
      else={
        // First-run guide (Phase 9D G-3): the form starts at the panel anchor, like an empty
        // state, and only the part below it scrolls when the window is short.
        <View testID="training-overview-onboarding" style={{ flex: 1, minHeight: 0 }}>
          <PanelAnchorSpacer inset={TOOLBAR} />
          <Scroll
            testID="training-overview-scroll"
            style={{ flex: 1, minHeight: 0 }}
            contentStyle={{ alignItems: "center", paddingLeft: SPACE[20], paddingRight: SPACE[20], paddingBottom: SPACE[48] }}
          >
            <OnboardingEmptyState
              sources={props.ojSources ?? []}
              onAccountConfigured={props.onAccountConfigured ?? (() => {})}
              onOpenManualLog={props.onOpenManualLog}
            />
          </Scroll>
        </View>
      }
    >
    <Scroll
      smoothWheel
      testID="training-overview-scroll"
      style={{ flex: 1, minHeight: 0 }}
      contentStyle={{ alignItems: "center", padding: SPACE[20], paddingTop: SPACE[24], paddingBottom: SPACE[48] }}
    >
      <View style={{ width: "100%", maxWidth: 1120, gap: SECTION_GAP }}>
          <If when={d()}>
            {(cur) => (
              <>
                {/* Header + progress band read as one block */}
                <View style={{ gap: SPACE[24] }}>
                  <View testID="training-overview-band" style={{ flexDirection: "row", gap: SPACE[24] }}>
                    <HeaderMetric
                      testID="training-kpi-total"
                      label={zhEn("过题", "Solved")}
                      value={String(cur().kpi.total_ac)}
                      sub={zhEn(`近 30 天 +${cur().kpi.month_ac}`, `+${cur().kpi.month_ac} in 30 days`)}
                    />
                    <HeaderMetric
                      testID="training-kpi-streak"
                      label={zhEn("连续", "Streak")}
                      value={t("training.kpi.days", { count: cur().kpi.streak_days })}
                      sub={t("training.kpi.longestStreak", { count: cur().kpi.longest_streak_days })}
                    />
                    <HeaderMetric
                      testID="training-kpi-today"
                      label={zhEn("今日", "Today")}
                      value={String(cur().kpi.today_ac)}
                      sub={t("training.kpi.subsCount", { count: cur().kpi.today_submissions })}
                    />
                  </View>
                  <If when={props.progression}>
                    {(prog) => (
                      <ProgressBand
                        progression={prog()}
                        onOpenSkillTree={props.onOpenSkillTree}
                        onOpenAchievements={props.onOpenAchievements}
                      />
                    )}
                  </If>
                </View>

                <HeatmapCard cells={cur().heatmap} />

                <View testID="training-difficulty-section" style={{ gap: SECTION_HEAD_GAP }}>
                  <SectionTitle
                    title={zhEn("难度与标签", "Difficulty & Tags")}
                    trailing={
                      <Segmented
                        size="sm"
                        items={windowItems()}
                        value={props.window === "30d" ? "90d" : props.window}
                        onChange={(w) => props.onWindowChange?.(w)}
                        autoWidth
                      />
                    }
                  />
                  <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[32] }}>
                    <DifficultyTrendCard platformDifficulty={cur().platform_difficulty} onSelectBucket={props.onDrilldownBucket} />
                    <TagDistributionCard tags={cur().tag_distribution} onSelectTag={props.onDrilldownTag} tagName={props.tagName} />
                  </View>
                </View>

                <RatingChartCard accounts={cur().accounts} series={cur().rating_series} />
              </>
            )}
          </If>
      </View>
    </Scroll>
    </If>
  );
}
