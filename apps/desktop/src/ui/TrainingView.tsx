// Training space shell (Phase 4B+ / Phase 6D §8.4):
// 52pt `SpaceTabs` (Phase 9D G-1) with underline tabs (Overview | Progression | Contests | Submissions | Editorials | To Do) on the left,
// Overview-only time-range pill Segmented, spinning Sync IconBtn (last-synced in tooltip only),
// and primary Manual Log ("记一题") button on the right.

import { computed, effect, signal, untracked, View } from "nsh";
import { resolveLocalized, t } from "./i18n";
import { Btn, Chevron, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "./kit";
import { SpaceTabs, SubTabs } from "./layout";
import { AppMenu, type MenuEntry } from "./Menu";
import { syncOjWithWebSession } from "./ojWebSession";
import {
  globalLastSyncedAt,
  goInfoWiki,
  info,
  jumpToSnippet,
  openStudio,
  pluginsRevision,
  preview,
  refresh,
  refreshPluginsOverview,
  revision,
  setGlobalLastSyncedAt,
  snippetsRevision,
  trainingRouteRequest,
  workspaceVersion,
} from "./store";
import { showToast } from "./Toast";
import { AchievementsPane } from "./training/AchievementsPane";
import { ContestsTab } from "./training/ContestsTab";
import { EditorialsTab } from "./training/EditorialsTab";
import { isEn, zhEn } from "./training/locale";
import { ManualLogModal } from "./training/ManualLogModal";
import { parseJsonOpt, type OjMetaSpec } from "./training/difficulty";
import type { OnboardingOjSource } from "./training/OnboardingEmptyState";
import { OverviewTab } from "./training/OverviewTab";
import { ProblemSheetsPane } from "./training/ProblemSheetsPane";
import {
  addWorkspaceProblemSheetItem,
  createWorkspaceProblemSheet,
  fetchTrainingProgression,
  markTrainingAchievementsSeen,
  ProgressionLoadError,
  setTrainingDomainSkillStatus,
  setTrainingSkillStatus,
  showNewlyUnlockedAchievementsToast,
  toggleProblemSheetItemAc,
  upsertWorkspaceProblemSheetSection,
  type AddSheetItemPayload,
  type CreateSheetPayload,
  type UpsertSheetSectionPayload,
} from "./training/progressionBridge";
import {
  applyOptimisticDomainSkillStatus,
  applyOptimisticSkillStatus,
  drilldownFromSkillNode,
  type ConfigFileIssue,
  type ProblemSheetItemState,
  type ProgressionSubTab,
  type SkillManualStatus,
  type SkillNodeState,
  type SkillPracticePlatform,
  type ToggleSheetItemAcRequest,
  type TrainingProgression,
} from "./training/progressionLogic";
import { ProgressionErrorState, ProgressionWarningBar } from "./training/ProgressionNotice";
import { SkillTreePane } from "./training/SkillTreePane";
import { SubmissionsTab } from "./training/SubmissionsTab";
import { TodoTab } from "./training/TodoTab";
import {
  DEFAULT_EDITORIAL_FILTER,
  registerPlatformDisplayNames,
  DEFAULT_SUBMISSIONS_FILTER,
  drilldownFromBucket,
  drilldownFromTag,
  formatSyncTimestamp,
  formatTagLabel,
  isManualOnlyOj,
  type ContestCalendarItem,
  type DifficultyBucket,
  type EditorialFilter,
  type EditorialSummaryItem,
  type HeatmapCell,
  type SubmissionsFilter,
  type SubmissionsPage,
  type TimeWindow,
  type TrainingDashboardData,
  type TrainingTab,
} from "./training/types";

import { colorTransition, CONTROL, RADIUS, SPACE, TYPE } from "./tokens";
const PAGE_LIMIT = 50;

const EMPTY_SUBMISSIONS_PAGE: SubmissionsPage = {
  total: 0,
  offset: 0,
  limit: PAGE_LIMIT,
  items: [],
};

export interface TrainingViewProps {
  active: boolean;
  onOpenProblem?: (id: string, opts?: { initialTab?: "statement" | "editorial" }) => void;
  onOpenSnippet?: (slug: string) => void;
  submitManualLog?: (reqJson: string) => {
    ok: boolean;
    libraryProblemId?: string | null;
    createdInLibrary: boolean;
    error?: string | null;
  };
  fetchEditorials?: (queryJson: string) => {
    items: EditorialSummaryItem[];
    total: number;
    availableTags: string[];
    error?: string | null;
  };
  fetchDashboard?: (
    window: TimeWindow,
    year: number | null,
    tagMinRating: number | null,
  ) => TrainingDashboardData | undefined;
  fetchProgression?: (preset?: string | null) => TrainingProgression | Promise<TrainingProgression | undefined> | undefined;
  setSkillStatus?: (
    nodeId: string,
    status: SkillManualStatus,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  setDomainSkillStatus?: (
    domainId: string,
    status: SkillManualStatus,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  toggleSheetItemAc?: (
    req: ToggleSheetItemAcRequest,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  createWorkspaceSheet?: (
    req: CreateSheetPayload,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  upsertWorkspaceSheetSection?: (
    sheetId: string,
    sec: UpsertSheetSectionPayload,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  addWorkspaceSheetItem?: (
    sheetId: string,
    sectionId: string,
    item: AddSheetItemPayload,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  markAchievementsSeen?: () => boolean | Promise<boolean>;
  fetchOjSources?: () => OnboardingOjSource[];
  fetchContests?: (platform: string | null, includeFinished: boolean) => ContestCalendarItem[];
  fetchSubmissions?: (filter: SubmissionsFilter, offset: number) => SubmissionsPage;
}

function mergeHeatmapCells(prev: readonly HeatmapCell[], current: readonly HeatmapCell[]): HeatmapCell[] {
  const byDate = new Map<string, HeatmapCell>();
  for (const c of prev) byDate.set(c.date, c);
  for (const c of current) byDate.set(c.date, c);
  return [...byDate.values()].sort((a, b) => a.date.localeCompare(b.date));
}

export function TrainingView(props: TrainingViewProps) {
  const tab = signal<TrainingTab>("overview");
  const windowVal = signal<TimeWindow>("all");

  const contestsPlatform = signal<string>("");
  const includeFinished = signal<boolean>(false);

  const subFilter = signal<SubmissionsFilter>(DEFAULT_SUBMISSIONS_FILTER);
  const subOffset = signal<number>(0);

  const editorialFilter = signal<EditorialFilter>({ ...DEFAULT_EDITORIAL_FILTER });
  const editorials = signal<EditorialSummaryItem[]>([]);
  const editorialsTotal = signal<number>(0);
  const editorialTags = signal<string[]>([]);

  const dashboard = signal<TrainingDashboardData | undefined>(undefined);
  const progression = signal<TrainingProgression | undefined>(undefined);
  const progressionError = signal<ProgressionLoadError | null>(null);
  const dismissedWarningKey = signal("");
  const progressionSubTab = signal<ProgressionSubTab>("skills");
  const skillPracticePlatform = signal<SkillPracticePlatform>("luogu");
  const selectedPreset = signal<string | null>(null);
  const selectedDomainId = signal<string>("");
  const selectedNodeId = signal<string | null>(null);
  const selectedSheetId = signal<string>("");
  const focusedSectionId = signal<string | null>(null);
  const contests = signal<ContestCalendarItem[]>([]);
  const seenContestPlatforms = signal<string[]>([]);
  const submissions = signal<SubmissionsPage>(EMPTY_SUBMISSIONS_PAGE);
  const ojSources = signal<OnboardingOjSource[]>([]);

  const manualLogOpen = signal(false);
  const syncing = signal(false);
  const reloadTick = signal(0);
  const viewWidth = signal(1120);
  const isNarrowToolbar = computed(() => viewWidth() < 960);
  let progressionReqSeq = 0;
  let pendingNotifyNew = false;
  let lastHandledRouteSeq = 0;

  const loadOjSources = () => {
    try {
      if (props.fetchOjSources) {
        const sources = props.fetchOjSources();
        registerPlatformDisplayNames(sources);
        ojSources.set(sources);
        return;
      }
      const ov = refreshPluginsOverview(false);
      const sources: OnboardingOjSource[] = (ov.plugins ?? [])
        .filter((p) => p.enabled && p.capabilities.includes("oj_source"))
        .map((p) => {
          const oj = parseJsonOpt<OjMetaSpec>(p.ojJson);
          return {
            id: p.id,
            name: p.name,
            handle: (p.handle ?? "").trim(),
            handlePlaceholder: oj?.handle_placeholder ?? null,
            handlePlaceholderEn: oj?.handle_placeholder_en ?? null,
          };
        });
      registerPlatformDisplayNames(sources);
      ojSources.set(sources);
    } catch {
      // Ignore in headless tests without plugin overview.
    }
  };

  const dashboardCache = new Map<string, TrainingDashboardData>();
  let dashboardReqSeq = 0;

  const loadDashboard = () => {
    const win = windowVal();
    const minRating = null;
    const cacheKey = win;
    try {
      if (props.fetchDashboard) {
        const next = props.fetchDashboard(win, null, minRating);
        dashboard.set(next);
        if (next) {
          dashboardCache.set(cacheKey, next);
          setGlobalLastSyncedAt(next.last_synced_at);
        }
        return;
      }
      // Show cached snapshot immediately (stale-while-revalidate) so space switch never blocks.
      // Read `dashboard` untracked so the outer reload `effect` never subscribes to `dashboard`
      // and enters a self-triggering async refetch loop.
      const cached = dashboardCache.get(cacheKey);
      if (cached && untracked(dashboard) !== cached) {
        dashboard.set(cached);
      }
      if (typeof preview.trainingDashboardAsync === "function") {
        const seq = ++dashboardReqSeq;
        void preview
          .trainingDashboardAsync(win, null, minRating)
          .then((res) => {
            if (seq !== dashboardReqSeq) return;
            if (res.ok && res.reportJson) {
              const next = JSON.parse(res.reportJson) as TrainingDashboardData;
              dashboardCache.set(cacheKey, next);
              dashboard.set(next);
              setGlobalLastSyncedAt(next.last_synced_at);
              // Merge previous year's heatmap cells so the rolling 12-month window spans year boundaries.
              const prevYear = next.heatmap_year - 1;
              if (next.available_years.includes(prevYear)) {
                void preview
                  .trainingDashboardAsync(win, prevYear, minRating)
                  .then((prevRes) => {
                    if (seq !== dashboardReqSeq) return;
                    if (prevRes.ok && prevRes.reportJson) {
                      const prevData = JSON.parse(prevRes.reportJson) as TrainingDashboardData;
                      const merged: TrainingDashboardData = {
                        ...next,
                        heatmap: mergeHeatmapCells(prevData.heatmap, next.heatmap),
                      };
                      dashboardCache.set(cacheKey, merged);
                      dashboard.set(merged);
                    }
                  })
                  .catch(() => {});
              }
            }
          })
          .catch(() => {
            // Ignore in headless tests without a native sync DB.
          });
        return;
      }
      const res = preview.trainingDashboard(win, null, minRating);
      if (res.ok && res.reportJson) {
        let next = JSON.parse(res.reportJson) as TrainingDashboardData;
        const prevYear = next.heatmap_year - 1;
        if (next.available_years.includes(prevYear)) {
          const prevRes = preview.trainingDashboard(win, prevYear, minRating);
          if (prevRes.ok && prevRes.reportJson) {
            const prevData = JSON.parse(prevRes.reportJson) as TrainingDashboardData;
            next = {
              ...next,
              heatmap: mergeHeatmapCells(prevData.heatmap, next.heatmap),
            };
          }
        }
        dashboardCache.set(cacheKey, next);
        dashboard.set(next);
        setGlobalLastSyncedAt(next.last_synced_at);
      }
    } catch {
      // Ignore in headless tests without a native sync DB.
    }
  };

  const loadContests = () => {
    try {
      const plat = contestsPlatform().trim();
      if (props.fetchContests) {
        const items = props.fetchContests(plat || null, includeFinished());
        contests.set(items);
        if (items.length > 0) {
          const prev = seenContestPlatforms();
          const merged = new Set<string>(prev);
          for (const c of items) {
            if (c.platform) merged.add(c.platform);
          }
          if (merged.size !== prev.length) {
            seenContestPlatforms.set([...merged].sort());
          }
        }
        return;
      }
      const res = preview.trainingContests(plat || null, includeFinished());
      if (res.ok && res.reportJson) {
        const items = JSON.parse(res.reportJson) as ContestCalendarItem[];
        contests.set(items);
        if (items.length > 0) {
          const prev = seenContestPlatforms();
          const merged = new Set<string>(prev);
          for (const c of items) {
            if (c.platform) merged.add(c.platform);
          }
          if (merged.size !== prev.length) {
            seenContestPlatforms.set([...merged].sort());
          }
        }
      }
    } catch {
      // Ignore in headless tests.
    }
  };

  const loadSubmissions = () => {
    try {
      const f = subFilter();
      if (props.fetchSubmissions) {
        submissions.set(props.fetchSubmissions(f, subOffset()));
        return;
      }
      const res = preview.trainingSubmissions({
        byProblem: f.byProblem,
        platform: f.platform || null,
        verdict: f.verdict || null,
        unsolvedOnly: f.unsolvedOnly,
        minRating: f.minRating,
        maxRating: f.maxRating,
        tag: f.tag || null,
        search: f.search.trim() || null,
        sortBy: f.sortBy === "submitted_at" ? null : f.sortBy,
        limit: PAGE_LIMIT,
        offset: subOffset(),
      });
      if (res.ok && res.reportJson) {
        submissions.set(JSON.parse(res.reportJson) as SubmissionsPage);
      }
    } catch {
      // Ignore in headless tests.
    }
  };

  const loadEditorials = () => {
    try {
      const f = editorialFilter();
      const query: Record<string, unknown> = {};
      if (f.search.trim()) query.search = f.search.trim();
      if (f.tag) query.tag = f.tag;
      if (f.minRating !== null) query.min_rating = f.minRating;
      if (f.maxRating !== null) query.max_rating = f.maxRating;
      const fetchFn = props.fetchEditorials ?? ((json: string) => preview.trainingListEditorials(json));
      const res = fetchFn(JSON.stringify(query));
      if (!res.error) {
        editorials.set(res.items ?? []);
        editorialsTotal.set(res.total ?? 0);
        editorialTags.set(res.availableTags ?? []);
      }
    } catch {
      // Ignore in headless tests.
    }
  };

  const applyProgressionData = (next: TrainingProgression | undefined) => {
    if (!next) return;
    progression.set(next);
    const curDom = untracked(selectedDomainId);
    if (!curDom || !next.domains.some((d) => d.id === curDom)) {
      // Open where the overall next problem lives, not blindly on the first domain (8D §2).
      const nextDomain = next.recommended_problems[0]?.domain_id;
      const fallback = next.domains.some((d) => d.id === nextDomain) ? nextDomain! : next.domains[0]?.id;
      selectedDomainId.set(fallback ?? "");
    }
    const curSheet = untracked(selectedSheetId);
    if (!curSheet || !next.sheets.some((s) => s.id === curSheet)) {
      selectedSheetId.set(next.sheets[0]?.id ?? "");
    }
  };

  const loadProgression = async (opts?: { notifyNew?: boolean }): Promise<{
    data?: TrainingProgression;
    toasted: boolean;
  }> => {
    if (opts?.notifyNew) {
      pendingNotifyNew = true;
    }
    const seq = ++progressionReqSeq;
    const preset = selectedPreset();
    try {
      const next = props.fetchProgression
        ? await Promise.resolve(props.fetchProgression(preset))
        : await fetchTrainingProgression(preset);
      if (seq !== progressionReqSeq) return { toasted: false };
      if (next) progressionError.set(null);
      applyProgressionData(next);
      const shouldNotify = pendingNotifyNew;
      pendingNotifyNew = false;
      let toasted = false;
      if (shouldNotify && next && next.newly_unlocked.length > 0) {
        toasted = showNewlyUnlockedAchievementsToast(next.newly_unlocked, () => {
          openAchievements();
        });
      }
      return { data: next, toasted };
    } catch (err) {
      if (seq === progressionReqSeq) {
        pendingNotifyNew = false;
        progressionError.set(
          err instanceof ProgressionLoadError
            ? err
            : new ProgressionLoadError(err instanceof Error ? err.message : String(err)),
        );
      }
      return { toasted: false };
    }
  };

  const handleSetSkillStatus = (nodeId: string, status: SkillManualStatus) => {
    const prev = progression();
    if (prev) {
      progression.set(applyOptimisticSkillStatus(prev, nodeId, status));
    }
    const run = props.setSkillStatus
      ? Promise.resolve(props.setSkillStatus(nodeId, status))
      : setTrainingSkillStatus(nodeId, status);
    void run.then((res) => {
      if (res.ok && res.data) {
        applyProgressionData(res.data);
      } else if (!res.ok) {
        if (prev) progression.set(prev);
        if (res.error) showToast({ tone: "issues", text: res.error });
      }
    });
  };

  const handleSetDomainSkillStatus = (domainId: string, status: SkillManualStatus) => {
    const prev = progression();
    if (prev) {
      progression.set(applyOptimisticDomainSkillStatus(prev, domainId, status));
    }
    const run = props.setDomainSkillStatus
      ? Promise.resolve(props.setDomainSkillStatus(domainId, status))
      : setTrainingDomainSkillStatus(domainId, status);
    void run.then((res) => {
      if (res.ok && res.data) {
        applyProgressionData(res.data);
      } else if (!res.ok) {
        if (prev) progression.set(prev);
        if (res.error) showToast({ tone: "issues", text: res.error });
      }
    });
  };

  const handleMarkAchievementsSeen = () => {
    const prev = progression();
    if (prev && prev.achievement_summary.unread_count > 0) {
      progression.set({
        ...prev,
        achievement_summary: {
          ...prev.achievement_summary,
          unread_count: 0,
        },
        achievements: prev.achievements.map((a) => (a.is_new ? { ...a, is_new: false } : a)),
        newly_unlocked: [],
      });
    }
    const run = props.markAchievementsSeen
      ? Promise.resolve(props.markAchievementsSeen())
      : markTrainingAchievementsSeen();
    void run;
  };

  const openSkillTree = (opts?: { domainId?: string; nodeId?: string }) => {
    if (opts?.domainId) selectedDomainId.set(opts.domainId);
    if (opts?.nodeId !== undefined) selectedNodeId.set(opts.nodeId);
    progressionSubTab.set("skills");
    tab.set("progression");
  };

  const openSheetSection = (sheetId: string, sectionId: string) => {
    selectedSheetId.set(sheetId);
    focusedSectionId.set(sectionId);
    progressionSubTab.set("sheets");
    tab.set("progression");
  };

  const jumpToSkillNodeFromSheet = (nodeId: string) => {
    const target = progression()?.nodes.find((n) => n.id === nodeId);
    if (target) {
      selectedDomainId.set(target.domain);
    }
    selectedNodeId.set(nodeId);
    progressionSubTab.set("skills");
    tab.set("progression");
  };

  const handleToggleSheetItemAc = (req: ToggleSheetItemAcRequest) => {
    const run = props.toggleSheetItemAc
      ? Promise.resolve(props.toggleSheetItemAc(req))
      : toggleProblemSheetItemAc(req);
    void run.then((res) => {
      if (res.ok && res.data) {
        applyProgressionData(res.data);
        reloadTick.set(reloadTick() + 1);
        if (res.data.newly_unlocked.length > 0) {
          showNewlyUnlockedAchievementsToast(res.data.newly_unlocked, () => {
            openAchievements();
          });
        }
      } else if (!res.ok && res.error) {
        showToast({ tone: "issues", text: res.error });
      }
    });
  };

  const handleIngestSheetItem = (item: ProblemSheetItemState) => {
    const res = preview.trainingIngestProblem({
      url: item.url ?? null,
      platform: item.platform ?? null,
      problemKey: item.problem_key ?? null,
      title: item.title || null,
      rating: item.rating ?? null,
      tags: null,
    });
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error || t("training.submissions.ingestFailed") });
      return;
    }
    refresh();
    reloadTick.set(reloadTick() + 1);
    const pid = res.problemId ?? "";
    const displayTitle = res.title || pid;
    showToast({
      tone: "success",
      text: res.created
        ? t("training.submissions.ingestedToast", { title: displayTitle })
        : t("training.submissions.alreadyInLibraryToast", { title: displayTitle }),
      action: pid
        ? {
            label: t("training.submissions.openEditorial"),
            run: () => openProblemEditorial(pid),
          }
        : undefined,
      durationMs: 4500,
    });
  };

  const handleCreateSheet = async (req: CreateSheetPayload): Promise<boolean> => {
    const res = props.createWorkspaceSheet
      ? await Promise.resolve(props.createWorkspaceSheet(req))
      : await createWorkspaceProblemSheet(req);
    if (res.ok && res.data) {
      applyProgressionData(res.data);
      return true;
    }
    if (res.error) showToast({ tone: "issues", text: res.error });
    return false;
  };

  const handleAddSheetSection = async (
    sheetId: string,
    sec: UpsertSheetSectionPayload,
  ): Promise<boolean> => {
    const res = props.upsertWorkspaceSheetSection
      ? await Promise.resolve(props.upsertWorkspaceSheetSection(sheetId, sec))
      : await upsertWorkspaceProblemSheetSection(sheetId, sec);
    if (res.ok && res.data) {
      applyProgressionData(res.data);
      return true;
    }
    if (res.error) showToast({ tone: "issues", text: res.error });
    return false;
  };

  const handleAddSheetItem = async (
    sheetId: string,
    sectionId: string,
    item: AddSheetItemPayload,
  ): Promise<boolean> => {
    const res = props.addWorkspaceSheetItem
      ? await Promise.resolve(props.addWorkspaceSheetItem(sheetId, sectionId, item))
      : await addWorkspaceProblemSheetItem(sheetId, sectionId, item);
    if (res.ok && res.data) {
      applyProgressionData(res.data);
      return true;
    }
    if (res.error) showToast({ tone: "issues", text: res.error });
    return false;
  };

  const openAchievements = () => {
    progressionSubTab.set("achievements");
    tab.set("progression");
  };

  // Honor external route requests (e.g. clicking "View" on achievement Toast from Snippets space).
  effect(() => {
    const req = trainingRouteRequest();
    if (!req || req.seq === lastHandledRouteSeq) return;
    lastHandledRouteSeq = req.seq;
    if (req.domainId) selectedDomainId.set(req.domainId);
    if (req.nodeId !== undefined) selectedNodeId.set(req.nodeId);
    if (req.sheetId) selectedSheetId.set(req.sheetId);
    if (req.sectionId !== undefined) focusedSectionId.set(req.sectionId);
    if (req.subTab) progressionSubTab.set(req.subTab);
    tab.set(req.tab);
  });

  // Reload active data when view is active or workspace/filter inputs change.
  effect(() => {
    void revision();
    void workspaceVersion();
    void pluginsRevision();
    void snippetsRevision();
    void reloadTick();
    void selectedPreset();
    if (!props.active) return;
    loadOjSources();
    loadDashboard();
    void loadProgression();
  });

  effect(() => {
    void revision();
    void pluginsRevision();
    void reloadTick();
    void contestsPlatform();
    void includeFinished();
    if (!props.active || tab() !== "contests") return;
    loadContests();
  });

  effect(() => {
    void revision();
    void workspaceVersion();
    void reloadTick();
    void subFilter();
    void subOffset();
    if (!props.active || tab() !== "submissions") return;
    loadSubmissions();
  });

  effect(() => {
    void revision();
    void workspaceVersion();
    void reloadTick();
    void editorialFilter();
    if (!props.active || tab() !== "editorials") return;
    loadEditorials();
  });

  const hasConfiguredAccounts = computed(() => {
    if ((dashboard()?.accounts.length ?? 0) > 0) return true;
    return ojSources().some((s) => s.handle.length > 0);
  });

  const hasAnyOverviewData = computed(() => {
    const cur = dashboard();
    if (!cur) return false;
    return (
      cur.accounts.length > 0 ||
      Boolean(cur.has_local_records) ||
      cur.kpi.total_ac > 0 ||
      cur.kpi.total_submissions > 0 ||
      cur.rating_series.length > 0
    );
  });

  const showingOnboarding = computed(() => tab() === "overview" && !hasAnyOverviewData());

  const knownContestPlatforms = computed(() => {
    const set = new Set<string>(seenContestPlatforms());
    for (const s of ojSources()) {
      if (s.id) set.add(s.id);
    }
    for (const a of dashboard()?.accounts ?? []) {
      if (a.platform) set.add(a.platform);
    }
    for (const c of contests()) {
      if (c.platform) set.add(c.platform);
    }
    const activePlat = contestsPlatform().trim();
    if (activePlat) set.add(activePlat);
    return [...set].sort();
  });

  const knownSubmissionPlatforms = computed(() => {
    const set = new Set<string>(knownContestPlatforms());
    if (dashboard()?.has_local_records || submissions().items.some((r) => r.platform === "local")) {
      set.add("local");
    }
    if (subFilter().platform) set.add(subFilter().platform);
    return [...set].sort();
  });

  const runSync = async (platform: string | null = null) => {
    if (syncing() || !hasConfiguredAccounts()) return;
    syncing.set(true);
    showToast({
      tone: "info",
      text: zhEn("正在同步…", "Syncing…"),
      durationMs: 60_000,
    });
    try {
      const report = await syncOjWithWebSession(platform, false);
      if (report.error) {
        showToast({ tone: "issues", text: report.error });
        return;
      }
      const platforms = report.platforms ?? [];
      const totalSubs = platforms.reduce((acc, p) => acc + p.submissionsSynced, 0);
      const failed = platforms.filter((p) => !p.ok);
      if (platforms.length === 0) {
        showToast({ tone: "info", text: zhEn("先填写账号", "Configure an account first") });
      } else if (failed.length > 0) {
        showToast({
          tone: "issues",
          text: t("settings.plugins.syncPartialFailure", {
            failed: failed.map((f) => f.platform).join(", "),
          }),
        });
      } else {
        const fallbackText =
          totalSubs > 0
            ? zhEn(`已同步，新增 ${totalSubs} 条提交`, `Synced, ${totalSubs} new submissions`)
            : zhEn("已是最新", "Already up to date");
        const progRes = await loadProgression({ notifyNew: true });
        if (!progRes.toasted) {
          showToast({ tone: "success", text: fallbackText });
        }
      }
      refresh();
      loadOjSources();
      reloadTick.set(reloadTick() + 1);
    } catch (err) {
      showToast({
        tone: "issues",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      syncing.set(false);
    }
  };

  const applyDrilldown = (nextFilter: SubmissionsFilter) => {
    subFilter.set(nextFilter);
    subOffset.set(0);
    tab.set("submissions");
  };

  const handleDrilldownBucket = (bucket: DifficultyBucket, platform?: string) => {
    applyDrilldown(drilldownFromBucket(bucket, platform));
  };

  // P-1 / R2-4: OJ tags read through the built-in tag names first (generic tags: `math` -> 数学),
  // then the skill tree's aliases for specific ones (`segtree` -> 线段树), else as the OJ wrote them.
  const skillTagNames = computed(() => {
    const map = new Map<string, string>();
    for (const node of progression()?.nodes ?? []) {
      const name = resolveLocalized(node.name);
      if (!name) continue;
      for (const tag of node.tags) {
        const k = tag.trim().toLowerCase();
        if (k && !map.has(k)) map.set(k, name);
      }
    }
    return map;
  });
  const tagDisplayName = (tag: string): string | undefined => {
    const builtin = formatTagLabel(tag, isEn());
    if (builtin !== tag) return builtin;
    return isEn() ? undefined : skillTagNames().get(tag.trim().toLowerCase());
  };

  const handleDrilldownTag = (tag: string) => {
    applyDrilldown(drilldownFromTag(tag));
  };

  const handleDrilldownSkillNode = (node: SkillNodeState) => {
    applyDrilldown(drilldownFromSkillNode(node));
  };

  const openProblemStatement = (problemId: string) => {
    if (props.onOpenProblem) {
      props.onOpenProblem(problemId, { initialTab: "statement" });
    } else {
      openStudio({ target: "problem", id: problemId, initialTab: "statement" });
    }
  };

  const openProblemEditorial = (problemId: string) => {
    if (props.onOpenProblem) {
      props.onOpenProblem(problemId, { initialTab: "editorial" });
    } else {
      openStudio({
        target: "problem",
        id: problemId,
        initialTab: "editorial",
      });
    }
  };

  const openSnippet = (slug: string) => {
    if (props.onOpenSnippet) {
      props.onOpenSnippet(slug);
    } else {
      jumpToSnippet(slug);
    }
  };

  const warningKey = (w: ConfigFileIssue) => `${w.file}:${w.line ?? ""}:${w.message}`;
  const activeWarning = computed<ConfigFileIssue | undefined>(() => {
    const w = progression()?.warnings?.[0];
    return w && warningKey(w) !== dismissedWarningKey() ? w : undefined;
  });

  const unreadAchievementsCount = computed(() => {
    const p = progression();
    if (!p) return 0;
    return Math.max(p.achievement_summary.unread_count, p.newly_unlocked.length);
  });

  const tabItems = computed(() => [
    { value: "overview" as const, label: t("training.tab.overview"), testID: "training-tab-overview" },
    {
      value: "progression" as const,
      label: t("training.tab.progression"),
      testID: "training-tab-progression",
      // One dot at a time (8D §9.3): on the tab until the user is inside Growth.
      dot: unreadAchievementsCount() > 0 && tab() !== "progression",
    },
    { value: "contests" as const, label: t("training.tab.contests"), testID: "training-tab-contests" },
    { value: "submissions" as const, label: t("training.tab.submissions"), testID: "training-tab-submissions" },
    { value: "editorials" as const, label: t("training.tab.editorials"), testID: "training-tab-editorials" },
    { value: "todo" as const, label: t("training.tab.todo"), testID: "training-tab-todo" },
  ]);

  const progressionSubItems = computed(() => [
    { value: "skills" as const, label: t("training.progression.subSkills"), testID: "progression-subtab-skills" },
    { value: "sheets" as const, label: t("training.progression.subSheets"), testID: "progression-subtab-sheets" },
    {
      value: "achievements" as const,
      label: t("training.progression.subAchievements"),
      testID: "progression-subtab-achievements",
      dot: unreadAchievementsCount() > 0,
    },
  ]);

  const presetMenuEntries = computed<MenuEntry[]>(() => {
    const p = progression();
    if (!p) return [];
    return p.available_presets.map((opt) => ({
      id: opt.id,
      label: resolveLocalized(opt.name) || opt.id,
      checked: opt.id === p.active_preset_id,
    }));
  });

  const syncTooltipLabel = () =>
    `${t("training.sync")}　${t("settings.plugins.lastSyncedAt", {
      time: formatSyncTimestamp(
        globalLastSyncedAt() ?? dashboard()?.last_synced_at,
        t("settings.plugins.neverSynced"),
      ),
    })}`;

  const readOnly = () => info().readOnly;

  return (
    <View
      testID="training-view"
      onLayout={(e) => {
        if (e.bounds.size.width > 0 && Math.abs(e.bounds.size.width - viewWidth()) > 1) {
          viewWidth.set(e.bounds.size.width);
        }
      }}
      style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}
      class="bg-card"
    >
      {/* The space's sub-pages (Phase 9D G-1): underline tabs left, page-level controls right */}
      <SpaceTabs
        testID="training-topbar"
        items={tabItems()}
        value={tab()}
        onChange={(next) => tab.set(next)}
        trailing={
          <>
              <If when={hasConfiguredAccounts()}>
                <IconBtn
                  testID="training-sync-btn"
                  icon="refreshCw"
                  disabled={syncing()}
                  tooltip={tip(syncTooltipLabel(), undefined, "bottom")}
                  style={
                    syncing()
                      ? {
                          animationName: "spin",
                          animationDuration: 700,
                          animationIterationCount: "infinite",
                          animationTimingFunction: "linear",
                          animationFrameRate: 30,
                        }
                      : undefined
                  }
                  onPress={() => void runSync()}
                />
              </If>

              <If when={!showingOnboarding()}>
                <Btn
                  testID="training-manual-log-btn"
                  label={isNarrowToolbar() ? undefined : t("training.manualLog.button")}
                  tooltip={isNarrowToolbar() ? tip(t("training.manualLog.button"), undefined, "bottom") : undefined}
                  icon="plus"
                  variant="primary"
                  disabled={readOnly()}
                  onPress={() => manualLogOpen.set(true)}
                />
              </If>
          </>
        }
      />

      {/* Active tab body: full-width Scroll (scrollbar flush right) with centered maxWidth 1120 content inside each tab */}
      <View
        testID="training-body"
        style={{ flex: 1, minHeight: 0, overflow: "hidden", flexDirection: "column" }}
      >
        <If when={tab() === "overview"}>
          <OverviewTab
            data={dashboard()}
            progression={progression()}
            ojSources={ojSources()}
            hasConfiguredAccounts={hasConfiguredAccounts()}
            window={windowVal()}
            onWindowChange={(w) => windowVal.set(w)}
            onDrilldownBucket={handleDrilldownBucket}
            onDrilldownTag={handleDrilldownTag}
            tagName={tagDisplayName}
            onOpenSkillTree={openSkillTree}
            onOpenAchievements={openAchievements}
            onOpenManualLog={() => manualLogOpen.set(true)}
            onAccountConfigured={(platform) => {
              loadOjSources();
              reloadTick.set(reloadTick() + 1);
              if (!isManualOnlyOj(platform)) void runSync(platform);
            }}
          />
        </If>

        <If when={tab() === "progression"}>
          <SubTabs
            testID="progression-subtabs"
            items={progressionSubItems()}
            value={progressionSubTab()}
            onChange={(sub) => progressionSubTab.set(sub)}
            trailing={
              <If when={progressionSubTab() === "skills"}>
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                  <Segmented<SkillPracticePlatform>
                    size="sm"
                    autoWidth
                    items={[
                      { value: "luogu", label: zhEn("洛谷", "Luogu"), testID: "skill-practice-luogu" },
                      { value: "codeforces", label: "CF", testID: "skill-practice-codeforces" },
                      { value: "atcoder", label: "AtCoder", testID: "skill-practice-atcoder" },
                    ]}
                    value={skillPracticePlatform()}
                    onChange={(platform) => skillPracticePlatform.set(platform)}
                  />
                  <If when={(progression()?.available_presets.length ?? 0) > 1}>
                    <AppMenu
                      entries={presetMenuEntries()}
                      align="end"
                      minWidth={200}
                      onSelect={(presetId) => {
                        selectedPreset.set(presetId);
                        selectedNodeId.set(null);
                      }}
                      trigger={
                        <View
                          testID="progression-preset-menu"
                          class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                          style={{
                            height: CONTROL.md,
                            maxWidth: isNarrowToolbar() ? 120 : 180,
                            paddingLeft: SPACE[8],
                            paddingRight: SPACE[8],
                            borderRadius: RADIUS.sm,
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[6],
                            ...colorTransition(),
                          }}
                        >
                          <TruncText
                            style={[TYPE.caption, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                            class="text-foreground"
                          >
                            {resolveLocalized(progression()?.active_preset_name) || progression()?.active_preset_id || ""}
                          </TruncText>
                          <Chevron />
                        </View>
                      }
                    />
                  </If>
                </View>
              </If>
            }
          />
        </If>

        <If when={tab() === "progression" && progressionError()}>
          <ProgressionErrorState
            error={progressionError()!}
            onRetry={() => void loadProgression()}
          />
        </If>

        <If when={tab() === "progression" && !progressionError() && activeWarning()}>
          <ProgressionWarningBar
            issue={activeWarning()!}
            onDismiss={() => dismissedWarningKey.set(warningKey(activeWarning()!))}
          />
        </If>

        <If when={tab() === "progression" && !progressionError()}>
          <If when={progressionSubTab() === "skills"}>
            <SkillTreePane
              progression={progression()}
              practicePlatform={skillPracticePlatform()}
              selectedDomainId={selectedDomainId()}
              selectedNodeId={selectedNodeId()}
              readOnly={readOnly()}
              onSelectDomain={(domId) => selectedDomainId.set(domId)}
              onSelectNode={(nodeId) => selectedNodeId.set(nodeId)}
              onSetNodeStatus={handleSetSkillStatus}
              onSetDomainStatus={handleSetDomainSkillStatus}
              onToggleSheetItemAc={handleToggleSheetItemAc}
              onIngestSheetItem={handleIngestSheetItem}
              onOpenSheetSection={openSheetSection}
              onDrilldownNode={handleDrilldownSkillNode}
              onOpenSnippet={openSnippet}
              onOpenWiki={(target) => goInfoWiki(target)}
              onOpenProblem={openProblemStatement}
            />
          </If>
          <If when={progressionSubTab() === "sheets"}>
            <ProblemSheetsPane
              progression={progression()}
              selectedSheetId={selectedSheetId()}
              focusedSectionId={focusedSectionId()}
              readOnly={readOnly()}
              onSelectSheet={(sid) => selectedSheetId.set(sid)}
              onFocusSection={(secId) => focusedSectionId.set(secId)}
              onJumpToSkillNode={jumpToSkillNodeFromSheet}
              onToggleItemAc={handleToggleSheetItemAc}
              onIngestItem={handleIngestSheetItem}
              onOpenProblem={openProblemStatement}
              onCreateSheet={handleCreateSheet}
              onAddSection={handleAddSheetSection}
              onAddItem={handleAddSheetItem}
            />
          </If>
          <If when={progressionSubTab() === "achievements"}>
            <AchievementsPane
              progression={progression()}
              active={props.active && tab() === "progression" && progressionSubTab() === "achievements"}
              onMarkSeen={handleMarkAchievementsSeen}
            />
          </If>
        </If>

        <If when={tab() === "contests"}>
          <ContestsTab
            contests={contests()}
            platforms={knownContestPlatforms()}
            platformFilter={contestsPlatform()}
            includeFinished={includeFinished()}
            onPlatformChange={(p) => contestsPlatform.set(p)}
            onIncludeFinishedChange={(v) => includeFinished.set(v)}
          />
        </If>

        <If when={tab() === "submissions"}>
          <SubmissionsTab
            page={submissions()}
            platforms={knownSubmissionPlatforms()}
            filter={subFilter()}
            hasConfiguredAccounts={hasConfiguredAccounts()}
            onOpenManualLog={() => manualLogOpen.set(true)}
            onFilterChange={(next) => {
              subFilter.set(next);
              subOffset.set(0);
            }}
            onPageChange={(nextOffset) => subOffset.set(nextOffset)}
            onReload={() => reloadTick.set(reloadTick() + 1)}
            onOpenProblem={props.onOpenProblem}
            tagName={tagDisplayName}
          />
        </If>

        <If when={tab() === "editorials"}>
          <EditorialsTab
            active={props.active && tab() === "editorials"}
            items={editorials()}
            total={editorialsTotal()}
            availableTags={editorialTags()}
            filter={editorialFilter()}
            onFilterChange={(next) => editorialFilter.set(next)}
            onOpenProblem={props.onOpenProblem}
            onOpenManualLog={() => manualLogOpen.set(true)}
          />
        </If>
        <If when={tab() === "todo"}>
          <TodoTab active={props.active} reloadKey={reloadTick()} onOpenProblem={openProblemStatement} />
        </If>
      </View>

      <ManualLogModal
        open={manualLogOpen()}
        onClose={() => manualLogOpen.set(false)}
        submitRecord={props.submitManualLog}
        onSaved={(res) => {
          reloadTick.set(reloadTick() + 1);
          if (res.openEditorial && res.libraryProblemId) {
            openProblemEditorial(res.libraryProblemId);
            void loadProgression({ notifyNew: true });
          } else {
            void loadProgression({ notifyNew: true }).then((progRes) => {
              if (!progRes.toasted) {
                showToast({
                  tone: "success",
                  text: t("training.manualLog.savedToast"),
                });
              }
            });
          }
        }}
      />
    </View>
  );
}
