import { cleanup, computed, effect, Scroll, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Preview, type ProblemSummaryJs } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FieldLabel, FOCUS_RING, IconBtn, RatingBadge, tip, TruncText } from "../kit";
import { EmptyState } from "../layout";
import { DialogHeader, Modal } from "../Modal";
import { info, preview, revision, workspaceVersion } from "../store";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, GUTTER, RADIUS, SPACE, TOOLBAR, TYPE } from "../tokens";
import { isEn } from "./locale";
import { formatIsoDateShort, formatTagLabel, platformDisplayName } from "./types";

type TodoStatus = "ac" | "attempted" | "failed" | "pending";

interface TodoItem {
  id: string;
  title: string;
  added_at: string;
  library_problem_id?: string | null;
  platform?: string | null;
  problem_key?: string | null;
  url?: string | null;
  rating?: number | null;
  difficulty_label?: string | null;
  difficulty_label_en?: string | null;
  difficulty_color?: string | null;
  tags: string[];
  status: TodoStatus;
}

type TodoChange =
  | { action: "add"; problem_id?: string; title?: string; url?: string }
  | { action: "remove"; id: string };

const statusLabel = {
  ac: "training.todo.ac",
  attempted: "training.todo.attempted",
  failed: "training.todo.failed",
  pending: "training.todo.pending",
} as const;

const inputStyle = {
  height: CONTROL.lg,
  paddingHorizontal: SPACE[12],
  borderRadius: RADIUS.sm,
  fontSize: FONT_SIZE.body,
};
const inputClass = "bg-background border border-border text-foreground placeholder:text-muted-foreground";
const isUrl = (text: string) => /^https?:\/\//i.test(text.trim());

export function TodoTab(props: {
  active: boolean;
  reloadKey: number;
  onOpenProblem: (id: string) => void;
}) {
  const items = signal<TodoItem[]>([]);
  const error = signal("");
  const dialogOpen = signal(false);
  const formError = signal("");
  const primaryInput = signal("");
  const searchText = signal("");
  const urlInput = signal("");
  const selected = signal<ProblemSummaryJs | undefined>(undefined);

  const hasWorkspace = () => info().root !== "";
  const readOnly = () => info().readOnly;
  const solved = computed(() => items().filter((item) => item.status === "ac").length);
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  cleanup(() => clearTimeout(searchTimer));
  effect(() => {
    const q = primaryInput().trim();
    clearTimeout(searchTimer);
    if (!dialogOpen() || !q || isUrl(q) || selected()) {
      searchText.set("");
      return;
    }
    searchTimer = setTimeout(() => searchText.set(q), 120);
  });

  const suggestions = computed(() => {
    const q = searchText();
    if (!q || !dialogOpen() || selected()) return [];
    try {
      return preview.searchProblems({
        text: q,
        tags: [],
        ratingMin: null,
        ratingMax: null,
        platform: null,
        group: null,
        ungroupedOnly: false,
      }).slice(0, 4);
    } catch {
      return [];
    }
  });

  const load = () => {
    if (!hasWorkspace()) {
      items.set([]);
      error.set("");
      return;
    }
    try {
      const result = preview.trainingTodo();
      if (!result.ok || !result.reportJson) {
        error.set(result.error || t("training.todo.loadFailed"));
        return;
      }
      items.set(JSON.parse(result.reportJson) as TodoItem[]);
      error.set("");
    } catch {
      error.set(t("training.todo.loadFailed"));
    }
  };

  effect(() => {
    revision();
    props.reloadKey;
    if (props.active) load();
  });

  effect(() => {
    workspaceVersion();
    dialogOpen.set(false);
    formError.set("");
  });

  const startAdd = () => {
    primaryInput.set("");
    urlInput.set("");
    selected.set(undefined);
    formError.set("");
    dialogOpen.set(true);
  };

  const applyChange = (change: TodoChange): string => {
    try {
      const result = preview.trainingTodoUpdate(JSON.stringify(change));
      if (!result.ok) return result.error || t("training.todo.updateFailed");
      load();
      return "";
    } catch {
      return t("training.todo.updateFailed");
    }
  };

  const submit = () => {
    if (readOnly() || !hasWorkspace()) return;
    const value = primaryInput().trim();
    const url = urlInput().trim() || (isUrl(value) ? value : undefined);
    const title = value && !isUrl(value) && !selected() ? value : undefined;
    if (!selected() && !title && !url) return;
    const failure = applyChange({ action: "add", problem_id: selected()?.id, title, url });
    if (failure) {
      formError.set(failure);
    } else {
      dialogOpen.set(false);
      showToast({ tone: "success", text: t("training.todo.added") });
    }
  };

  const remove = (id: string) => {
    const failure = applyChange({ action: "remove", id });
    showToast({
      tone: failure ? "issues" : "success",
      text: failure || t("training.todo.removed"),
    });
  };

  const open = (item: TodoItem) => {
    if (item.url) {
      const result = Preview.openExternalUrl(item.url);
      if (!result.ok && result.error) showToast({ tone: "issues", text: result.error });
    } else if (item.library_problem_id) {
      props.onOpenProblem(item.library_problem_id);
    }
  };

  const addButton = () => (
    <Btn
      testID="training-todo-add"
      icon="plus"
      label={t("training.todo.add")}
      variant="primary"
      onPress={startAdd}
    />
  );

  return (
    <View testID="training-todo" style={{ flex: 1, minHeight: 0 }}>
      <If when={hasWorkspace()} else={
        <EmptyState
          icon="list"
          title={t("training.todo.noWorkspace")}
          hint={t("training.todo.noWorkspaceHint")}
          inset={TOOLBAR}
        />
      }>
        <If when={!error()} else={
          <EmptyState
            icon="circleAlert"
            title={t("training.todo.loadFailed")}
            hint={error()}
            action={<Btn label={t("common.retry")} icon="refreshCw" onPress={load} />}
            inset={TOOLBAR}
          />
        }>
          <If when={items().length > 0} else={
            <EmptyState
              icon="list"
              title={t("training.todo.empty")}
              hint={readOnly() ? undefined : t("training.todo.emptyHint")}
              action={readOnly() ? undefined : addButton()}
              inset={TOOLBAR}
            />
          }>
            <Scroll smoothWheel style={{ flex: 1, minHeight: 0 }} contentStyle={{ alignItems: "center" }}>
              <View style={{ width: "100%", maxWidth: 1120, padding: GUTTER, gap: SPACE[16] }}>
                <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12] }}>
                  <Text style={[TYPE.body, { fontVariant: ["tabular-nums"], flex: 1 }]} class="text-secondary-foreground">
                    {t("training.todo.progress", { solved: solved(), total: items().length })}
                  </Text>
                  <If when={!readOnly()}>{addButton()}</If>
                </View>
                <View class="bg-card border border-border" style={{ borderRadius: RADIUS.lg, overflow: "hidden" }}>
                  <Each of={items()} key={(item) => item.id}>
                    {(item, index) => {
                      const clickable = () => Boolean(item().url || item().library_problem_id);
                      const tags = () => item().tags.slice(0, 2);
                      return (
                        <View
                          testID={`training-todo-item-${item().id}`}
                          class={index() === 0 ? "" : "border-t border-border"}
                          style={{ flexDirection: "row", alignItems: "center", paddingHorizontal: SPACE[16], paddingVertical: SPACE[12], gap: SPACE[12] }}
                        >
                          <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
                            <TruncText
                              testID={`training-todo-title-${item().id}`}
                              class={clickable() ? `text-ring ${FOCUS_RING}` : "text-foreground"}
                              onPress={clickable() ? () => open(item()) : undefined}
                              style={[TYPE.strong, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                            >
                              {item().title}
                            </TruncText>
                            <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[8] }}>
                              <If when={item().platform}>
                                {(platform) => (
                                  <Text style={TYPE.caption} class="text-muted-foreground">
                                    {platformDisplayName(platform(), isEn())}
                                  </Text>
                                )}
                              </If>
                              <If when={item().problem_key}>
                                {(key) => (
                                  <TruncText style={[TYPE.caption, { maxWidth: 180, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-muted-foreground">
                                    {key()}
                                  </TruncText>
                                )}
                              </If>
                              <RatingBadge
                                tone={item().platform ? "oj" : "neutral"}
                                platform={item().platform}
                                rating={item().rating}
                                label={item().difficulty_label}
                                labelEn={item().difficulty_label_en}
                                color={item().difficulty_color}
                              />
                              <Each of={tags()} key={(tag) => tag}>
                                {(tag) => (
                                  <TruncText style={[TYPE.caption, { maxWidth: 90, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-muted-foreground">
                                    {formatTagLabel(tag(), isEn())}
                                  </TruncText>
                                )}
                              </Each>
                              <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]} class="text-muted-foreground">
                                {formatIsoDateShort(item().added_at)}
                              </Text>
                            </View>
                          </View>
                          <View class="bg-muted" style={{ borderRadius: RADIUS.full, flexShrink: 0, flexDirection: "row", alignItems: "center", gap: SPACE[4], paddingHorizontal: SPACE[8], paddingVertical: SPACE[4] }}>
                            <Icon
                              name={item().status === "ac" ? "circleCheck" : item().status === "failed" ? "circleAlert" : "circle"}
                              tone={item().status === "ac" ? "chart-2" : item().status === "failed" ? "destructive" : "muted-foreground"}
                              size="sm"
                            />
                            <Text style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-secondary-foreground">
                              {t(statusLabel[item().status])}
                            </Text>
                          </View>
                          <If when={!readOnly()}>
                            <IconBtn
                              testID={`training-todo-remove-${item().id}`}
                              icon="trash"
                              size="sm"
                              tone="muted-foreground"
                              tooltip={tip(t("training.todo.remove"))}
                              onPress={() => remove(item().id)}
                            />
                          </If>
                        </View>
                      );
                    }}
                  </Each>
                </View>
              </View>
            </Scroll>
          </If>
        </If>
      </If>

      <Modal open={dialogOpen()} onClose={() => dialogOpen.set(false)} width={460} testID="training-todo-dialog">
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader icon="listPlus" title={t("training.todo.add")} />
          <View style={{ gap: SPACE[4] }}>
            <FieldLabel label={t("training.todo.problem")} />
            <Input
              testID="training-todo-problem"
              class={inputClass}
              style={inputStyle}
              placeholder={t("training.manualLog.problemPlaceholder")}
              value={primaryInput()}
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(event) => {
                primaryInput.set(event.value);
                selected.set(undefined);
                formError.set("");
              }}
            />
            <If when={suggestions().length > 0}>
              <View class="border border-border bg-background" style={{ borderRadius: RADIUS.sm, overflow: "hidden" }}>
                <Each of={suggestions()} key={(problem) => problem.id}>
                  {(problem) => (
                    <View
                      testID={`training-todo-pick-${problem().id}`}
                      onPress={() => {
                        selected.set(problem());
                        primaryInput.set(problem().title || problem().id);
                      }}
                      class={`hover:bg-muted ${FOCUS_RING}`}
                      style={{ paddingHorizontal: SPACE[8], height: CONTROL.lg, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
                    >
                      <TruncText style={[TYPE.body, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-foreground">
                        {problem().title || problem().id}
                      </TruncText>
                      <TruncText style={[TYPE.caption, { maxWidth: 115, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-muted-foreground">
                        {problem().id}
                      </TruncText>
                    </View>
                  )}
                </Each>
              </View>
            </If>
          </View>
          <View style={{ gap: SPACE[4] }}>
            <FieldLabel label={t("training.manualLog.urlLabel")} />
            <Input
              testID="training-todo-url"
              class={inputClass}
              style={inputStyle}
              placeholder={t("training.manualLog.urlPlaceholder")}
              value={urlInput()}
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(event) => {
                urlInput.set(event.value);
                formError.set("");
              }}
            />
          </View>
          <If when={formError()}>
            <Text style={TYPE.caption} class="text-destructive">{formError()}</Text>
          </If>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn label={t("common.cancel")} variant="ghost" onPress={() => dialogOpen.set(false)} />
            <Btn
              testID="training-todo-save"
              label={t("common.add")}
              variant="primary"
              disabled={readOnly() || (!primaryInput().trim() && !urlInput().trim())}
              onPress={submit}
            />
          </View>
        </View>
      </Modal>
    </View>
  );
}
