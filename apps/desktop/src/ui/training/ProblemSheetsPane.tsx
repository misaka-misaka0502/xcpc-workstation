//「成长 → 题单」problem sheets (Phase 8C §7.3, collapsed by 8D §5):
// - Left 188px rail (same skeleton as the skill tree's domain rail): sheet switcher menu (with
//   "New Sheet"), then the section directory grouped by skill domain (collapsible groups).
// - Right: sheet header (name, description, one progress, filter, search, workspace actions),
//   sections separated by whitespace only, unified ProblemRow rows, attribution footer.
// - Lightweight workspace sheet modals (New Sheet, Add Section, Add Problem).

import { computed, effect, Scroll, signal, Text, untracked, View, type ScrollRef } from "nsh";
import { Input } from "nsh/base";
import { Preview } from "xcpc-workstation/native";
import { Icon } from "../Icon";
import { resolveLocalized, t } from "../i18n";
import { Btn, Chevron, Chip, FieldLabel, FOCUS_RING, Segmented, TruncText } from "../kit";
import { FilterEmpty, PageLoading } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { DialogHeader, Modal } from "../Modal";
import { showToast } from "../Toast";
import {
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  RADIUS,
  SPACE,
  TYPE,
} from "../tokens";
import type {
  AddSheetItemPayload,
  CreateSheetPayload,
  UpsertSheetSectionPayload,
} from "./progressionBridge";
import {
  filterSheetSections,
  groupSheetSections,
  isValidSheetSlug,
  sheetItemKey,
  type ProblemSheetItemState,
  type ProblemSheetSectionState,
  type ProblemSheetState,
  type SheetItemFilter,
  type SheetSourceKind,
  type SkillNodeState,
  type ToggleSheetItemAcRequest,
  type TrainingProgression,
} from "./progressionLogic";
import { PROBLEM_ROW_H, ProblemRow } from "./ProblemRow";

const SHEETS_RAIL_W = 188;
const SECTION_HEADER_H = CONTROL.md;
const SECTION_INNER_GAP = SPACE[4];
const SECTION_GAP = SPACE[24];

/** Y of `sectionId` inside the section list, from fixed header/row heights (8D §5.2). */
function sectionOffset(
  entries: readonly { section: { id: string }; items: readonly unknown[] }[],
  collapsed: ReadonlySet<string>,
  sectionId: string,
): number | undefined {
  let y = 0;
  for (const entry of entries) {
    if (entry.section.id === sectionId) return y;
    const body = collapsed.has(entry.section.id) ? 0 : SECTION_INNER_GAP + entry.items.length * PROBLEM_ROW_H;
    y += SECTION_HEADER_H + body + SECTION_GAP;
  }
  return undefined;
}
const NEW_SHEET_MENU_ID = "__new_sheet__";

function sourceBadgeLabel(source: SheetSourceKind): string {
  switch (source) {
    case "builtin":
      return t("training.sheets.sourceBuiltin");
    case "plugin":
      return t("training.sheets.sourcePlugin");
    case "workspace":
      return t("training.sheets.sourceWorkspace");
  }
}

export function ProblemSheetsPane(props: {
  progression: TrainingProgression | undefined;
  selectedSheetId: string;
  focusedSectionId: string | null;
  readOnly?: boolean;
  onSelectSheet: (sheetId: string) => void;
  onFocusSection: (sectionId: string | null) => void;
  onJumpToSkillNode: (nodeId: string) => void;
  onToggleItemAc: (req: ToggleSheetItemAcRequest) => void;
  onIngestItem?: (item: ProblemSheetItemState) => void;
  onOpenProblem?: (problemId: string) => void;
  onCreateSheet: (req: CreateSheetPayload) => Promise<boolean>;
  onAddSection: (sheetId: string, sec: UpsertSheetSectionPayload) => Promise<boolean>;
  onAddItem: (sheetId: string, sectionId: string, item: AddSheetItemPayload) => Promise<boolean>;
}) {
  const filter = signal<SheetItemFilter>("all");
  const search = signal("");
  const collapsedSections = signal<Set<string>>(new Set());
  /** Open directory groups. The current group opens automatically; nothing ever auto-collapses,
   *  so the rail never shifts under the pointer. Reset when switching sheets. */
  const openGroups = signal<Set<string>>(new Set());

  // Lightweight modal states for workspace sheets
  const newSheetOpen = signal(false);
  const newSheetId = signal("");
  const newSheetName = signal("");
  const newSheetDesc = signal("");
  const newSheetError = signal("");

  const addSectionOpen = signal(false);
  const secId = signal("");
  const secName = signal("");
  const secNodes = signal("");
  const secError = signal("");

  const addItemOpen = signal(false);
  const itemTargetSecId = signal("");
  const itemMode = signal<"external" | "library">("external");
  const itemPlatform = signal("luogu");
  const itemKey = signal("");
  const itemLibraryId = signal("");
  const itemTitle = signal("");
  const itemUrl = signal("");
  const itemRequired = signal(true);
  const itemNote = signal("");
  const itemError = signal("");

  let mainScroll: ScrollRef | undefined;
  /** Offset of the section list inside the scroll content (measured; it is always on screen). */
  let sectionListY = 0;
  const measuredY = new Map<string, number>();

  const sheets = computed(() => props.progression?.sheets ?? []);
  const nodeById = computed(() => {
    const m = new Map<string, SkillNodeState>();
    for (const n of props.progression?.nodes ?? []) m.set(n.id, n);
    return m;
  });

  const activeSheet = computed<ProblemSheetState | undefined>(() => {
    const list = sheets();
    return list.find((s) => s.id === props.selectedSheetId) ?? list[0];
  });

  const hasOptional = computed(() => {
    const sheet = activeSheet();
    return !!sheet && sheet.required_items < sheet.total_items;
  });

  const directoryGroups = computed(() => {
    const sheet = activeSheet();
    if (!sheet) return [];
    return groupSheetSections(
      sheet.sections,
      nodeById(),
      props.progression?.domains ?? [],
      t("training.sheets.groupOther"),
      (lt) => resolveLocalized(lt),
    );
  });

  const currentGroupId = computed(() => {
    const groups = directoryGroups();
    const focus = props.focusedSectionId;
    const hit = focus ? groups.find((g) => g.sections.some((s) => s.id === focus)) : undefined;
    return (hit ?? groups[0])?.id ?? "";
  });

  effect(() => {
    const cur = currentGroupId();
    if (cur && !untracked(openGroups).has(cur)) openGroups.set(new Set([...untracked(openGroups), cur]));
  });

  const groupExpanded = (groupId: string) => openGroups().has(groupId);

  const toggleGroup = (groupId: string) => {
    const next = new Set(openGroups());
    if (next.has(groupId)) next.delete(groupId);
    else next.add(groupId);
    openGroups.set(next);
  };

  // When a section is focused (directory click or skill tree jump): expand it and scroll to it.
  effect(() => {
    const target = props.focusedSectionId;
    if (!target) return;
    const collapsedNow = untracked(collapsedSections);
    if (collapsedNow.has(target)) {
      const next = new Set(collapsedNow);
      next.delete(target);
      collapsedSections.set(next);
    }
    // Offscreen sections are never laid out: jump to the best guess (measured if known, else
    // computed from row metrics), then correct once the target has been laid out.
    const jump = (pass: number) => {
      const measured = measuredY.get(target);
      const y = measured ?? sectionOffset(untracked(filteredSections), untracked(collapsedSections), target);
      if (mainScroll && y !== undefined) {
        mainScroll.scrollTo({ y: Math.max(0, sectionListY + y - SPACE[8]), animated: false });
      }
      if (pass < 2) setTimeout(() => jump(pass + 1), 48);
    };
    queueMicrotask(() => jump(0));
  });

  const filteredSections = computed(() => {
    const sheet = activeSheet();
    if (!sheet) return [];
    return filterSheetSections(sheet.sections, filter(), search(), (lt) => resolveLocalized(lt));
  });

  const toggleCollapse = (sectionId: string) => {
    const next = new Set(collapsedSections());
    if (next.has(sectionId)) next.delete(sectionId);
    else next.add(sectionId);
    collapsedSections.set(next);
  };

  const openExternal = (url: string | null | undefined) => {
    if (!url) return;
    const res = Preview.openExternalUrl(url);
    if (!res.ok && res.error) showToast({ tone: "issues", text: res.error });
  };

  const toggleAc = (item: ProblemSheetItemState) => {
    if (item.solved_by_oj || props.readOnly) return;
    props.onToggleItemAc({
      platform: item.platform ?? null,
      problem_key: item.problem_key ?? null,
      problem_id: item.problem_id ?? null,
      title: item.title,
      url: item.url ?? null,
      rating: item.rating ?? null,
      solved: !item.solved,
    });
  };

  /** Skill chips only when they add information: a differently named node, or several nodes. */
  const sectionNodeChips = (sec: ProblemSheetSectionState): string[] => {
    if (sec.skill_nodes.length !== 1) return sec.skill_nodes;
    const node = nodeById().get(sec.skill_nodes[0]);
    const nodeName = node ? resolveLocalized(node.name) : sec.skill_nodes[0];
    return nodeName === resolveLocalized(sec.name) ? [] : sec.skill_nodes;
  };

  const sheetMenuEntries = computed<MenuEntry[]>(() => {
    const entries: MenuEntry[] = sheets().map((sh) => ({
      id: sh.id,
      label: resolveLocalized(sh.name) || sh.id,
      note: sourceBadgeLabel(sh.source),
      checked: sh.id === activeSheet()?.id,
    }));
    if (!props.readOnly) {
      entries.push({ separator: true, id: "sep" });
      entries.push({ id: NEW_SHEET_MENU_ID, label: t("training.sheets.newSheet"), icon: "plus" });
    }
    return entries;
  });

  const submitNewSheet = async () => {
    const id = newSheetId().trim();
    const name = newSheetName().trim();
    if (!isValidSheetSlug(id)) {
      newSheetError.set(t("training.sheets.modalErrorInvalidId"));
      return;
    }
    if (!name) {
      newSheetError.set(t("training.sheets.modalErrorRequired"));
      return;
    }
    newSheetError.set("");
    const ok = await props.onCreateSheet({
      id,
      name,
      description: newSheetDesc().trim() || null,
    });
    if (ok) {
      newSheetOpen.set(false);
      newSheetId.set("");
      newSheetName.set("");
      newSheetDesc.set("");
      props.onSelectSheet(id);
    }
  };

  const submitAddSection = async () => {
    const sheet = activeSheet();
    if (!sheet) return;
    const id = secId().trim();
    const name = secName().trim();
    if (!isValidSheetSlug(id)) {
      secError.set(t("training.sheets.modalErrorInvalidId"));
      return;
    }
    if (!name) {
      secError.set(t("training.sheets.modalErrorRequired"));
      return;
    }
    const skill_nodes = secNodes()
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    secError.set("");
    const ok = await props.onAddSection(sheet.id, { id, name, skill_nodes });
    if (ok) {
      addSectionOpen.set(false);
      secId.set("");
      secName.set("");
      secNodes.set("");
      props.onFocusSection(id);
    }
  };

  const submitAddItem = async () => {
    const sheet = activeSheet();
    if (!sheet) return;
    const targetSec = itemTargetSecId().trim() || sheet.sections[0]?.id || "";
    if (!targetSec) {
      itemError.set(t("training.sheets.modalErrorRequired"));
      return;
    }
    const mode = itemMode();
    if (mode === "external") {
      if (!itemPlatform().trim() || !itemKey().trim()) {
        itemError.set(t("training.sheets.modalErrorRequired"));
        return;
      }
    } else if (!itemLibraryId().trim()) {
      itemError.set(t("training.sheets.modalErrorRequired"));
      return;
    }
    itemError.set("");
    const payload: AddSheetItemPayload =
      mode === "external"
        ? {
            platform: itemPlatform().trim(),
            problem_key: itemKey().trim(),
            title: itemTitle().trim() || null,
            url: itemUrl().trim() || null,
            required: itemRequired(),
            note: itemNote().trim() || null,
          }
        : {
            problem_id: itemLibraryId().trim(),
            title: itemTitle().trim() || null,
            required: itemRequired(),
            note: itemNote().trim() || null,
          };
    const ok = await props.onAddItem(sheet.id, targetSec, payload);
    if (ok) {
      addItemOpen.set(false);
      itemKey.set("");
      itemLibraryId.set("");
      itemTitle.set("");
      itemUrl.set("");
      itemNote.set("");
    }
  };

  const filterItems = computed(() => {
    const items: Array<{ value: SheetItemFilter; label: string; testID: string }> = [
      { value: "all" as const, label: t("training.sheets.filterAll"), testID: "sheets-filter-all" },
      { value: "unsolved" as const, label: t("training.sheets.filterUnsolved"), testID: "sheets-filter-unsolved" },
    ];
    // "Required only" means nothing when every problem is required.
    if (hasOptional()) {
      items.push({ value: "required", label: t("training.sheets.filterRequired"), testID: "sheets-filter-required" });
    }
    return items;
  });

  effect(() => {
    if (!hasOptional() && filter() === "required") filter.set("all");
  });

  const itemModeOptions = computed(() => [
    { value: "external" as const, label: t("training.sheets.modalItemModeExternal"), testID: "sheet-item-mode-external" },
    { value: "library" as const, label: t("training.sheets.modalItemModeLibrary"), testID: "sheet-item-mode-library" },
  ]);

  return (
    <If when={props.progression !== undefined} else={<PageLoading active />}>
      <View
        testID="training-sheets-pane"
        class="bg-card"
        style={{ flex: 1, minHeight: 0, flexDirection: "row", overflow: "hidden" }}
      >
        {/* Left 188px rail: sheet switcher + domain-grouped section directory */}
        <View
          testID="sheets-left-rail"
          class="bg-card border-r border-border"
          style={{ width: SHEETS_RAIL_W, flexShrink: 0, minHeight: 0, flexDirection: "column" }}
        >
          <View style={{ padding: SPACE[8], paddingBottom: SPACE[4] }}>
            <AppMenu
              entries={sheetMenuEntries()}
              minWidth={240}
              onSelect={(id) => {
                if (id === NEW_SHEET_MENU_ID) {
                  newSheetError.set("");
                  newSheetOpen.set(true);
                  return;
                }
                props.onSelectSheet(id);
                props.onFocusSection(null);
                openGroups.set(new Set());
              }}
              trigger={
                <View
                  testID="sheets-switcher"
                  class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.md,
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
                    style={[TYPE.body, { fontWeight: FONT_WEIGHT.semibold, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                    class="text-foreground"
                  >
                    {activeSheet() ? resolveLocalized(activeSheet()!.name) || activeSheet()!.id : t("training.sheets.emptyTitle")}
                  </TruncText>
                  <Chevron />
                </View>
              }
            />
          </View>

          <Scroll smoothWheel style={{ flex: 1, minHeight: 0 }} contentStyle={{ padding: SPACE[8], paddingTop: SPACE[4], gap: SPACE[4] }}>
            <Each of={directoryGroups()} key={(g) => g.id}>
              {(group) => {
                const flat = () => directoryGroups().length === 1 && group().id === "";
                const open = () => flat() || groupExpanded(group().id);
                return (
                  <View style={{ gap: SPACE[2] }}>
                    <If when={!flat()}>
                      <View
                        testID={`sheet-dir-group-${group().id}`}
                        onPress={() => toggleGroup(group().id)}
                        class={`hover:bg-muted ${FOCUS_RING}`}
                        style={{
                          height: CONTROL.lg,
                          paddingLeft: SPACE[4],
                          paddingRight: SPACE[8],
                          borderRadius: RADIUS.sm,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[4],
                          ...colorTransition(),
                        }}
                      >
                        <Icon name={open() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
                        <TruncText
                          style={[TYPE.body, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                          class="text-foreground"
                        >
                          {group().name}
                        </TruncText>
                        <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class="text-muted-foreground">
                          {`${group().solvedItems}/${group().totalItems}`}
                        </Text>
                      </View>
                    </If>
                    <If when={open()}>
                      <Each of={group().sections} key={(sec) => sec.id}>
                        {(sec) => {
                          const isFocused = () => props.focusedSectionId === sec().id;
                          return (
                            <View
                              testID={`sheet-dir-section-${sec().id}`}
                              onPress={() => props.onFocusSection(sec().id)}
                              class={isFocused() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                              style={{
                                height: CONTROL.md,
                                paddingLeft: flat() ? SPACE[8] : SPACE[24],
                                paddingRight: SPACE[8],
                                borderRadius: RADIUS.sm,
                                flexDirection: "row",
                                alignItems: "center",
                                gap: SPACE[6],
                                ...colorTransition(),
                              }}
                            >
                              <TruncText
                                style={[TYPE.caption, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                                class={isFocused() ? "text-foreground" : "text-secondary-foreground"}
                              >
                                {resolveLocalized(sec().name) || sec().id}
                              </TruncText>
                              <Text
                                style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]}
                                class="text-muted-foreground"
                              >
                                {`${sec().solved_items}/${sec().total_items}`}
                              </Text>
                            </View>
                          );
                        }}
                      </Each>
                    </If>
                  </View>
                );
              }}
            </Each>
          </Scroll>
        </View>

        {/* Right main area */}
        <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "column" }}>
          <If when={activeSheet()} else={<FilterEmpty message={t("training.sheets.emptyTitle")} />}>
            {(sheet) => {
              const totalPct = () =>
                sheet().total_items > 0
                  ? Math.min(100, Math.round((sheet().solved_items / sheet().total_items) * 100))
                  : 0;
              return (
                <Scroll
                  smoothWheel
                  testID="sheets-main-scroll"
                  ref={(r) => (mainScroll = r)}
                  style={{ flex: 1, minHeight: 0 }}
                  contentStyle={{ padding: SPACE[20], paddingBottom: SPACE[32] }}
                >
                  <View style={{ width: "100%", maxWidth: 880, alignSelf: "center", gap: SPACE[24] }}>
                  {/* Sheet header */}
                  <View style={{ gap: SPACE[16] }}>
                    <View style={{ flexDirection: "row", alignItems: "flex-start", justifyContent: "space-between", flexWrap: "wrap", gap: SPACE[12] }}>
                      <View style={{ flex: 1, minWidth: 220, gap: SPACE[4] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <Text style={TYPE.title} class="text-foreground">
                            {resolveLocalized(sheet().name) || sheet().id}
                          </Text>
                          <Chip label={sourceBadgeLabel(sheet().source)} />
                        </View>
                        <If when={resolveLocalized(sheet().description)}>
                          <Text style={TYPE.caption} class="text-secondary-foreground">
                            {resolveLocalized(sheet().description)}
                          </Text>
                        </If>
                      </View>

                      <If when={sheet().editable && !props.readOnly}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <Btn
                            testID="sheets-add-section-btn"
                            label={t("training.sheets.addSection")}
                            icon="plus"
                            size="sm"
                            variant="outline"
                            onPress={() => {
                              secError.set("");
                              addSectionOpen.set(true);
                            }}
                          />
                          <If when={sheet().sections.length > 0}>
                            <Btn
                              testID="sheets-add-item-btn"
                              label={t("training.sheets.addItem")}
                              icon="plus"
                              size="sm"
                              variant="primary"
                              onPress={() => {
                                itemError.set("");
                                itemTargetSecId.set(props.focusedSectionId ?? sheet().sections[0]?.id ?? "");
                                addItemOpen.set(true);
                              }}
                            />
                          </If>
                        </View>
                      </If>
                    </View>

                    {/* Unified problem-count progress (Phase 8E A-6) */}
                    <View testID="sheets-progress" style={{ gap: SPACE[6] }}>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
                        <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]} class="text-foreground">
                          {`${sheet().solved_items} / ${sheet().total_items}`}
                        </Text>
                      </View>
                      <View class="bg-muted" style={{ height: 4, borderRadius: RADIUS.full, overflow: "hidden" }}>
                        <View class="bg-primary" style={{ width: `${totalPct()}%`, height: "100%", borderRadius: RADIUS.full }} />
                      </View>
                    </View>

                    {/* Filter + search */}
                    <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: SPACE[8] }}>
                      <Segmented
                        items={filterItems()}
                        value={filter()}
                        onChange={(next) => filter.set(next)}
                        autoWidth
                      />
                      <View
                        class="bg-muted border border-border"
                        style={{
                          height: CONTROL.md,
                          width: 240,
                          borderRadius: RADIUS.sm,
                          paddingLeft: SPACE[8],
                          paddingRight: SPACE[8],
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[6],
                        }}
                      >
                        <Icon name="search" size="sm" tone="muted-foreground" />
                        <Input
                          testID="sheets-search-input"
                          value={search()}
                          placeholder={t("training.sheets.searchPlaceholder")}
                          onChange={(e) => search.set(e.value)}
                          style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.caption, backgroundColor: "transparent", borderWidth: 0 }}
                          class="text-foreground"
                        />
                      </View>
                    </View>
                  </View>

                  {/* Sections: whitespace-separated, no divider lines */}
                  <If
                    when={filteredSections().length > 0}
                    else={
                      <FilterEmpty
                        message={t("training.sheets.emptyFilter")}
                        onClear={() => {
                          filter.set("all");
                          search.set("");
                        }}
                        clearLabel={t("training.submissions.clearFilters")}
                      />
                    }
                  >
                    <View
                      style={{ gap: SECTION_GAP }}
                      onLayout={(e) => {
                        sectionListY = e.bounds.origin.y;
                      }}
                    >
                      <Each of={filteredSections()} key={(entry) => entry.section.id}>
                        {(entry) => {
                          const sec = () => entry().section;
                          const items = () => entry().items;
                          const collapsed = () => collapsedSections().has(sec().id);
                          const chips = () => sectionNodeChips(sec());
                          const jumpNode = () => (sec().skill_nodes.length === 1 ? sec().skill_nodes[0] : undefined);
                          return (
                            <View
                              testID={`sheet-section-${sec().id}`}
                              onLayout={(e) => measuredY.set(sec().id, e.bounds.origin.y)}
                              style={{ gap: SECTION_INNER_GAP }}
                            >
                              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], height: SECTION_HEADER_H }}>
                                <IconToggle collapsed={collapsed()} onPress={() => toggleCollapse(sec().id)} testID={`sheet-section-toggle-${sec().id}`} />
                                <View
                                  testID={`sheet-section-title-${sec().id}`}
                                  onPress={jumpNode() && chips().length === 0 ? () => props.onJumpToSkillNode(jumpNode()!) : () => toggleCollapse(sec().id)}
                                  class={`hover:bg-muted ${FOCUS_RING}`}
                                  style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], borderRadius: RADIUS.xs, flexShrink: 1, minWidth: 0, ...colorTransition() }}
                                >
                                  <TruncText
                                    style={[TYPE.body, { fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }]}
                                    class={props.focusedSectionId === sec().id ? "text-ring" : "text-foreground"}
                                  >
                                    {resolveLocalized(sec().name) || sec().id}
                                  </TruncText>
                                </View>
                                <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[6], flex: 1, minWidth: 0 }}>
                                  <Each of={chips()} key={(nid) => nid}>
                                    {(nid) => {
                                      const node = () => nodeById().get(nid());
                                      return (
                                        <Chip
                                          testID={`sheet-section-node-${sec().id}-${nid()}`}
                                          label={node() ? resolveLocalized(node()!.name) || nid() : nid()}
                                          onPress={() => props.onJumpToSkillNode(nid())}
                                        />
                                      );
                                    }}
                                  </Each>
                                </View>
                                <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class="text-muted-foreground">
                                  {`${sec().solved_items} / ${sec().total_items}`}
                                </Text>
                              </View>

                              <If when={!collapsed()}>
                                <View>
                                  <Each of={items()} key={(it) => sheetItemKey(it)}>
                                    {(item) => (
                                      <ProblemRow
                                        testID={`sheet-item-row-${sheetItemKey(item())}`}
                                        item={item()}
                                        readOnly={props.readOnly}
                                        onToggleAc={() => toggleAc(item())}
                                        onOpenExternal={openExternal}
                                        onOpenLibrary={props.onOpenProblem}
                                        onIngest={props.onIngestItem ? () => props.onIngestItem?.(item()) : undefined}
                                      />
                                    )}
                                  </Each>
                                </View>
                              </If>
                            </View>
                          );
                        }}
                      </Each>
                    </View>
                  </If>

                  {/* Attribution & license (Phase 8C §4.1) */}
                  <If when={sheet().attribution}>
                    {(attr) => (
                      <View testID="sheet-attribution-footer" style={{ paddingTop: SPACE[8], gap: SPACE[6] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[12] }}>
                          <Text style={[TYPE.caption, { fontWeight: FONT_WEIGHT.semibold }]} class="text-secondary-foreground">
                            {t("training.sheets.attributionCredit", { author: attr().author })}
                          </Text>
                          <If when={attr().license}>
                            <Chip label={attr().license!} />
                          </If>
                          <If when={attr().source_url}>
                            <Btn
                              label={t("training.sheets.attributionSource")}
                              icon="link"
                              size="sm"
                              variant="ghost"
                              onPress={() => openExternal(attr().source_url)}
                            />
                          </If>
                          <If when={attr().homepage_url}>
                            <Btn
                              label={t("training.sheets.attributionHomepage")}
                              icon="link"
                              size="sm"
                              variant="ghost"
                              onPress={() => openExternal(attr().homepage_url)}
                            />
                          </If>
                        </View>
                        <If when={resolveLocalized(attr().notice)}>
                          <Text style={TYPE.caption} class="text-muted-foreground">
                            {resolveLocalized(attr().notice)}
                          </Text>
                        </If>
                      </View>
                    )}
                  </If>
                  </View>
                </Scroll>
              );
            }}
          </If>
        </View>
      </View>

      {/* Modal 1: New Workspace Sheet */}
      <Modal
        open={newSheetOpen()}
        onClose={() => newSheetOpen.set(false)}
        width={420}
        testID="new-sheet-modal"
      >
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader icon="listPlus" title={t("training.sheets.modalNewTitle")} />
          <View style={{ gap: SPACE[12] }}>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalIdLabel")} />
              <Input
                testID="new-sheet-id-input"
                value={newSheetId()}
                placeholder={t("training.sheets.modalIdPlaceholder")}
                onChange={(e) => newSheetId.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalNameLabel")} />
              <Input
                testID="new-sheet-name-input"
                value={newSheetName()}
                placeholder={t("training.sheets.modalNamePlaceholder")}
                onChange={(e) => newSheetName.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalDescLabel")} />
              <Input
                testID="new-sheet-desc-input"
                value={newSheetDesc()}
                placeholder={t("training.sheets.modalDescPlaceholder")}
                onChange={(e) => newSheetDesc.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <If when={newSheetError()}>
              <Text style={TYPE.caption} class="text-destructive">
                {newSheetError()}
              </Text>
            </If>
          </View>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn label={t("common.cancel")} variant="ghost" onPress={() => newSheetOpen.set(false)} />
            <Btn
              testID="new-sheet-submit"
              label={t("training.sheets.modalCreate")}
              variant="primary"
              onPress={() => void submitNewSheet()}
            />
          </View>
        </View>
      </Modal>

      {/* Modal 2: Add Section */}
      <Modal
        open={addSectionOpen()}
        onClose={() => addSectionOpen.set(false)}
        width={420}
        testID="add-section-modal"
      >
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader icon="folderPlus" title={t("training.sheets.modalAddSectionTitle")} />
          <View style={{ gap: SPACE[12] }}>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalSectionIdLabel")} />
              <Input
                testID="add-section-id-input"
                value={secId()}
                placeholder={t("training.sheets.modalSectionIdPlaceholder")}
                onChange={(e) => secId.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalNameLabel")} />
              <Input
                testID="add-section-name-input"
                value={secName()}
                placeholder={t("training.sheets.modalNamePlaceholder")}
                onChange={(e) => secName.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalSectionNodesLabel")} />
              <Input
                testID="add-section-nodes-input"
                value={secNodes()}
                placeholder={t("training.sheets.modalSectionNodesPlaceholder")}
                onChange={(e) => secNodes.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <If when={secError()}>
              <Text style={TYPE.caption} class="text-destructive">
                {secError()}
              </Text>
            </If>
          </View>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn label={t("common.cancel")} variant="ghost" onPress={() => addSectionOpen.set(false)} />
            <Btn
              testID="add-section-submit"
              label={t("training.sheets.addSection")}
              variant="primary"
              onPress={() => void submitAddSection()}
            />
          </View>
        </View>
      </Modal>

      {/* Modal 3: Add Problem Item */}
      <Modal
        open={addItemOpen()}
        onClose={() => addItemOpen.set(false)}
        width={440}
        testID="add-sheet-item-modal"
      >
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader icon="plus" title={t("training.sheets.modalAddItemTitle")} />
          <View style={{ gap: SPACE[12] }}>
            <Segmented
              items={itemModeOptions()}
              value={itemMode()}
              onChange={(m) => itemMode.set(m)}
              itemWidth={140}
            />
            <If
              when={itemMode() === "external"}
              else={
                <View style={{ gap: SPACE[4] }}>
                  <FieldLabel label={t("training.sheets.modalLibraryIdLabel")} />
                  <Input
                    testID="add-item-library-id-input"
                    value={itemLibraryId()}
                    placeholder={t("training.sheets.modalLibraryIdPlaceholder")}
                    onChange={(e) => itemLibraryId.set(e.value)}
                    class="bg-muted border border-border text-foreground"
                    style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
                  />
                </View>
              }
            >
              <View style={{ flexDirection: "row", gap: SPACE[8] }}>
                <View style={{ flex: 1, gap: SPACE[4] }}>
                  <FieldLabel label={t("training.sheets.modalPlatformLabel")} />
                  <Input
                    testID="add-item-platform-input"
                    value={itemPlatform()}
                    placeholder={t("training.sheets.modalPlatformPlaceholder")}
                    onChange={(e) => itemPlatform.set(e.value)}
                    class="bg-muted border border-border text-foreground"
                    style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
                  />
                </View>
                <View style={{ flex: 1, gap: SPACE[4] }}>
                  <FieldLabel label={t("training.sheets.modalProblemKeyLabel")} />
                  <Input
                    testID="add-item-key-input"
                    value={itemKey()}
                    placeholder={t("training.sheets.modalProblemKeyPlaceholder")}
                    onChange={(e) => itemKey.set(e.value)}
                    class="bg-muted border border-border text-foreground"
                    style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
                  />
                </View>
              </View>
            </If>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalItemTitleLabel")} />
              <Input
                testID="add-item-title-input"
                value={itemTitle()}
                onChange={(e) => itemTitle.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <If when={itemMode() === "external"}>
              <View style={{ gap: SPACE[4] }}>
                <FieldLabel label={t("training.sheets.modalItemUrlLabel")} />
                <Input
                  testID="add-item-url-input"
                  value={itemUrl()}
                  onChange={(e) => itemUrl.set(e.value)}
                  class="bg-muted border border-border text-foreground"
                  style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
                />
              </View>
            </If>
            <View style={{ gap: SPACE[4] }}>
              <FieldLabel label={t("training.sheets.modalItemNoteLabel")} />
              <Input
                testID="add-item-note-input"
                value={itemNote()}
                onChange={(e) => itemNote.set(e.value)}
                class="bg-muted border border-border text-foreground"
                style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <Chip
                label={itemRequired() ? t("training.sheets.requiredTag") : t("training.sheets.optionalTag")}
                active={itemRequired()}
                onPress={() => itemRequired.set(!itemRequired())}
              />
            </View>
            <If when={itemError()}>
              <Text style={TYPE.caption} class="text-destructive">
                {itemError()}
              </Text>
            </If>
          </View>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn label={t("common.cancel")} variant="ghost" onPress={() => addItemOpen.set(false)} />
            <Btn
              testID="add-item-submit"
              label={t("training.sheets.addItem")}
              variant="primary"
              onPress={() => void submitAddItem()}
            />
          </View>
        </View>
      </Modal>
    </If>
  );
}

function IconToggle(props: { collapsed: boolean; onPress: () => void; testID: string }) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{ width: CONTROL.sm, height: CONTROL.sm, borderRadius: RADIUS.xs, alignItems: "center", justifyContent: "center", flexShrink: 0, ...colorTransition() }}
    >
      <Icon name={props.collapsed ? "chevronRight" : "chevronDown"} size="sm" tone="muted-foreground" />
    </View>
  );
}
