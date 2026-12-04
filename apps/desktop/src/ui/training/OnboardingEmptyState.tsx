// Inline onboarding empty state for Training Overview (Phase 8E-UI C-2):
// Single "绑定 OJ 账号" card sharing `OjAccountsCard` with Settings → Accounts
// (listing installed OJs + "添加 OJ…" + auto-sync on verify + needsLogin guidance),
// plus a subtle text link below for manual logging ("不用 OJ？手动记一题"). The whole form sits at
// the panel anchor and keeps one left alignment axis (Phase 9D G-3).

import { Text, View } from "nsh";
import { FOCUS_RING } from "../kit";
import { OjAccountsCard } from "../OjAccountsCard";
import { info } from "../store";
import { colorTransition, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";
import { zhEn } from "./locale";

export interface OnboardingOjSource {
  id: string;
  name: string;
  handle: string;
  handlePlaceholder?: string | null;
  handlePlaceholderEn?: string | null;
}

export function OnboardingEmptyState(props: {
  sources: readonly OnboardingOjSource[];
  onAccountConfigured: (platform: string) => void;
  onOpenManualLog?: () => void;
  verifyPlugin?: (
    pluginId: string,
    handle: string,
  ) => Promise<{
    ok: boolean;
    message?: string | null;
    handle?: string | null;
    displayName?: string | null;
    uid?: string | null;
    error?: string | null;
  }>;
  setSyncHandle?: (pluginId: string, handle: string) => { ok: boolean; error?: string | null };
}) {
  const manualDisabled = () => info().readOnly || !props.onOpenManualLog;

  return (
    <View
      testID="training-overview-empty"
      style={{
        maxWidth: 600,
        width: "100%",
        alignSelf: "center",
        gap: SPACE[16],
      }}
    >
      <View
        testID="training-onboarding-oj-card"
        style={{
          gap: SPACE[12],
        }}
      >
        <View style={{ gap: SPACE[4] }}>
          <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {zhEn("绑定 OJ 账号", "Connect OJ Accounts")}
          </Text>
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
            {zhEn(
              "输入账号后按回车。洛谷账号保存后，请手动刷新提交记录。",
              "Enter your handle and press Enter. For Luogu, refresh manually after saving.",
            )}
          </Text>
        </View>

        <OjAccountsCard
          mode="onboarding"
          sourcesOverride={props.sources.length > 0 ? props.sources : undefined}
          onAccountConfigured={props.onAccountConfigured}
          verifyPlugin={props.verifyPlugin}
          setSyncHandle={props.setSyncHandle}
        />
      </View>

      {/* One alignment axis (Phase 9D G-3): the link's text lines up with the form's left edge. */}
      <View style={{ flexDirection: "row", alignItems: "center", marginLeft: -SPACE[8] }}>
        <View
          testID="training-onboarding-manual-log-btn"
          onPress={() => {
            if (!manualDisabled()) props.onOpenManualLog?.();
          }}
          class={manualDisabled() ? "" : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
          style={{
            paddingLeft: SPACE[8],
            paddingRight: SPACE[8],
            paddingTop: SPACE[4],
            paddingBottom: SPACE[4],
            borderRadius: RADIUS.sm,
            opacity: manualDisabled() ? 0.5 : 1,
            ...colorTransition(),
          }}
        >
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
            {zhEn("不用 OJ？手动记一题", "Not using an OJ? Log a problem manually")}
          </Text>
        </View>
      </View>
    </View>
  );
}
