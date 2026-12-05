// The title opens the problem. The adjacent plus is the only import action.

import { signal, Text, View } from "nsh";
import { Icon } from "../Icon";
import { resolveLocalized, t, type LocalizedText } from "../i18n";
import { FOCUS_RING, IconBtn, RatingBadge, tip, TruncText } from "../kit";
import { colorTransition, CONTROL, RADIUS, SPACE, TYPE } from "../tokens";

export interface ProblemRowItem {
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
  solved_by_oj?: boolean;
  library_problem_id?: string | null;
  has_editorial?: boolean;
}

/** Row heights (8D §5.1): 36 in lists, a compact 32 in the narrow inspector. */
export const PROBLEM_ROW_H = CONTROL.lg + SPACE[4];
export const PROBLEM_ROW_DENSE_H = CONTROL.lg;

export function ProblemRow(props: {
  item: ProblemRowItem;
  testID: string;
  /** Narrow contexts (inspector): caption type, no note. */
  dense?: boolean;
  readOnly?: boolean;
  onToggleAc?: () => void;
  onOpenExternal?: (url: string) => void;
  onOpenLibrary?: (problemId: string) => void;
  onIngest?: () => void;
}) {
  const focusWithin = signal(false);
  const item = () => props.item;
  const keyLabel = () => item().problem_key ?? item().problem_id ?? "";
  const synced = () => item().solved && item().solved_by_oj === true;
  const canToggle = () => !props.readOnly && !synced() && !!props.onToggleAc;
  const noteText = () => (props.dense ? "" : resolveLocalized(item().note));
  const canIngest = () =>
    !props.readOnly && !!props.onIngest && !item().library_problem_id && !item().problem_id
    && (!!item().url || (!!item().platform && !!item().problem_key));
  const titleAction = (): (() => void) | undefined => {
    const { url, library_problem_id, problem_id } = item();
    if (url && props.onOpenExternal) return () => props.onOpenExternal?.(url);
    const localId = library_problem_id ?? problem_id;
    return localId && props.onOpenLibrary ? () => props.onOpenLibrary?.(localId) : undefined;
  };

  return (
    <View
      testID={props.testID}
      onFocusIn={() => focusWithin.set(true)}
      onFocusOut={() => focusWithin.set(false)}
      class="group hover:bg-muted"
      style={{
        height: props.dense ? PROBLEM_ROW_DENSE_H : PROBLEM_ROW_H,
        paddingLeft: SPACE[4],
        paddingRight: SPACE[4],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        ...colorTransition(),
      }}
    >
      {/* Problem key (flush left, no invisible 24px indent, D-11) */}
      <If when={keyLabel()}>
        <Text
          style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]}
          class="text-muted-foreground"
        >
          {keyLabel()}
        </Text>
      </If>

      {/* Keep the title and import button as separate targets. */}
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 1, minWidth: 0 }}>
        <TruncText
          testID={`${props.testID}-title`}
          onPress={titleAction()}
          style={[
            props.dense ? TYPE.caption : TYPE.body,
            {
              flexShrink: 1,
              minWidth: 0,
              numberOfLines: 1,
              textOverflow: "ellipsis",
              cursor: titleAction() ? "pointer" : undefined,
            },
          ]}
          class={titleAction()
            ? `text-ring hover:underline ${FOCUS_RING}`
            : item().solved ? "text-muted-foreground" : "text-foreground"}
        >
          {item().title || keyLabel()}
        </TruncText>
        <If when={canIngest()}>
          <View style={{ flexShrink: 0 }}>
            <IconBtn
              testID={`${props.testID}-ingest`}
              icon="plus"
              size="sm"
              tone="muted-foreground"
              tooltip={tip(t("training.submissions.ingest"))}
              onPress={() => props.onIngest?.()}
            />
          </View>
        </If>
      </View>

      <View style={{ flex: 1, minWidth: 0 }}>
        <If when={noteText()}>
          <TruncText
            style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]}
            class="text-muted-foreground"
          >
            {noteText()}
          </TruncText>
        </If>
      </View>

      {/* Solved check on right, right next to difficulty (D-11) */}
      <If when={item().solved || canToggle()}>
        <View
          testID={`${props.testID}-ac`}
          disabled={!canToggle()}
          onPress={canToggle() ? () => props.onToggleAc?.() : undefined}
          tooltip={
            canToggle() || synced()
              ? tip(
                  synced()
                    ? t("training.sheets.syncedAc")
                    : item().solved
                      ? t("training.sheets.undoAc")
                      : t("training.sheets.markAc"),
                )
              : undefined
          }
          class={
            item().solved
              ? canToggle()
                ? `hover:bg-accent ${FOCUS_RING}`
                : ""
              : focusWithin()
                ? `hover:bg-accent ${FOCUS_RING}`
                : `opacity-0 group-hover:opacity-100 hover:bg-accent ${FOCUS_RING}`
          }
          style={{
            width: CONTROL.sm,
            height: CONTROL.sm,
            borderRadius: RADIUS.xs,
            alignItems: "center",
            justifyContent: "center",
            flexShrink: 0,
            ...colorTransition(),
          }}
        >
          <Icon name="check" size="sm" tone={item().solved ? "chart-2" : "muted-foreground"} />
        </View>
      </If>

      <If when={item().rating != null || item().difficulty_label}>
        <RatingBadge
          tone="oj"
          rating={item().rating}
          platform={item().platform}
          label={item().difficulty_label}
          labelEn={item().difficulty_label_en}
          color={item().difficulty_color}
        />
      </If>

      <If when={!item().required}>
        <Text style={[TYPE.micro, { flexShrink: 0 }]} class="text-muted-foreground">
          {t("training.sheets.optionalTag")}
        </Text>
      </If>
    </View>
  );
}
