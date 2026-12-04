// Shared OJ accounts management card used by both Settings → Accounts ("OJ 账号")
// and Training Overview empty state ("绑定 OJ 账号").
// Supports handle verification with resolved identity display, automatic per-platform
// sync with single-slot Toast feedback (including needsLogin action), web_login status
// hints, and「添加 OJ…」opening the shared「获取更多」dialog for oj_source plugins.

import { computed, effect, signal, Text, View, type InputRef, type JSX } from "nsh";
import { Input, Switch } from "nsh/base";
import type {
  PlatformSyncReportJs,
  PluginSummaryJs,
  VerifyPluginResultJs,
} from "xcpc-workstation/native";
import { t, type MessageKey } from "./i18n";
import { Icon } from "./Icon";
import { Btn, DelayedSpinner, FOCUS_RING, tip, TruncText } from "./kit";
import { AppMenu, MoreTrigger, type MenuEntry } from "./Menu";
import { openOjWebLoginWindow, syncOjWithWebSession } from "./ojWebSession";
import { PluginTrustModal } from "./PluginTrustModal";
import {
  cachedPluginsOverview,
  notifyPluginsChanged,
  openGetMore,
  pluginsRevision,
  preview,
  refresh,
  refreshPluginsOverview,
  setGlobalLastSyncedAt,
} from "./store";
import { showToast } from "./Toast";
import { formatPluginError } from "./tools/pluginErrors";
import {
  parseJsonOpt,
  resolveHandlePlaceholder,
  type OjMetaSpec,
} from "./training/difficulty";
import { ojPlatformsMetadataMap } from "./training/difficultyState";
import { isEn, zhEn } from "./training/locale";
import { isManualOnlyOj, platformDisplayName } from "./training/types";
import {
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  LINE_HEIGHT,
  RADIUS,
  SPACE,
} from "./tokens";

export type ExtendedPluginSummary = PluginSummaryJs & {
  pendingTrust?: boolean;
  overridesBuiltin?: boolean;
  hasNetwork?: boolean;
};

export interface OnboardingOjSourceLike {
  id: string;
  name: string;
  handle: string;
  handlePlaceholder?: string | null;
  handlePlaceholderEn?: string | null;
}

export function isOverridesBuiltin(p: ExtendedPluginSummary): boolean {
  return Boolean(p.overridesBuiltin || p.origin === "local_override");
}

export function hasNetworkAccess(p: ExtendedPluginSummary): boolean {
  return Boolean(p.hasNetwork || (p.domains && p.domains.length > 0));
}

export function isPendingTrust(p: ExtendedPluginSummary): boolean {
  return Boolean(p.pendingTrust);
}

const BUILTIN_DESC_KEYS: Record<string, MessageKey> = {
  codeforces: "settings.plugins.desc.codeforces",
  atcoder: "settings.plugins.desc.atcoder",
};

export function pluginDescription(plugin: PluginSummaryJs): string {
  const key = BUILTIN_DESC_KEYS[plugin.id];
  if (key && plugin.origin === "builtin") return t(key);
  return plugin.description.trim();
}

export function PluginBadges(props: { plugin: ExtendedPluginSummary; hideBuiltinNetwork?: boolean }) {
  const p = () => props.plugin;
  const showNetworkBadge = () =>
    hasNetworkAccess(p()) && !(props.hideBuiltinNetwork && p().origin === "builtin");
  return (
    <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[4] }}>
      <If when={Boolean(p().isLinked)}>
        <View
          testID={`plugin-badge-linked-${p().id}`}
          class="bg-muted border border-border"
          style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], paddingTop: SPACE[2], paddingBottom: SPACE[2], borderRadius: RADIUS.xs }}
          tooltip={p().linkTarget ? tip(p().linkTarget!) : undefined}
        >
          <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
            {t("tools.devLink")}
          </Text>
        </View>
      </If>
      <If when={isOverridesBuiltin(p())}>
        <View
          testID={`plugin-badge-override-${p().id}`}
          class="bg-muted border border-border"
          style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], paddingTop: SPACE[2], paddingBottom: SPACE[2], borderRadius: RADIUS.xs }}
        >
          <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
            {zhEn("覆写内置", "Overrides built-in")}
          </Text>
        </View>
      </If>
      <If when={showNetworkBadge()}>
        <View
          testID={`plugin-badge-network-${p().id}`}
          class="bg-muted border border-border"
          style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], paddingTop: SPACE[2], paddingBottom: SPACE[2], borderRadius: RADIUS.xs }}
          tooltip={p().domains.length > 0 ? tip(p().domains.join(", ")) : undefined}
        >
          <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
            {zhEn("联网", "Network")}
          </Text>
        </View>
      </If>
      <If when={Boolean(p().workspaceWrite)}>
        <View
          testID={`plugin-badge-ws-write-${p().id}`}
          class="bg-muted border border-border"
          style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], paddingTop: SPACE[2], paddingBottom: SPACE[2], borderRadius: RADIUS.xs }}
        >
          <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
            {zhEn("工作区写入", "Workspace write")}
          </Text>
        </View>
      </If>
      <If when={isPendingTrust(p())}>
        <View
          testID={`plugin-badge-untrusted-${p().id}`}
          class="bg-muted border border-destructive/40"
          style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], paddingTop: SPACE[2], paddingBottom: SPACE[2], borderRadius: RADIUS.xs }}
        >
          <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-destructive">
            {zhEn("待信任", "Untrusted")}
          </Text>
        </View>
      </If>
    </View>
  );
}

const INPUT_CLASS =
  "h-8 px-2.5 rounded-md border border-border bg-card text-[12.5px] text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring transition-colors";

export function CredentialRows(props: { plugin: PluginSummaryJs; onReload: () => void }) {
  const p = () => props.plugin;
  const credDrafts = signal<Record<string, string>>({});
  const credSavedKey = signal<string | undefined>(undefined);

  const saveCredential = (key: string) => {
    const val = credDrafts()[key] ?? "";
    const res = preview.setPluginCredential(p().id, key, val);
    if (res.ok) {
      credDrafts.set({ ...credDrafts(), [key]: "" });
      credSavedKey.set(key);
      setTimeout(() => {
        if (credSavedKey() === key) credSavedKey.set(undefined);
      }, 1600);
      props.onReload();
    } else if (res.error) {
      showToast({ tone: "issues", text: res.error });
    }
  };

  return (
    <If when={p().credentials.length > 0}>
      <View style={{ gap: SPACE[6] }}>
        <Each of={p().credentials} key={(c) => c.name}>
          {(cred) => {
            const key = cred().name;
            const val = () => credDrafts()[key] ?? "";
            return (
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                <TruncText
                  style={{ fontSize: FONT_SIZE.caption, width: 72, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                  class="text-secondary-foreground"
                >
                  {cred().label}
                </TruncText>
                <Input
                  class={INPUT_CLASS}
                  style={{ flex: 1 }}
                  masked={cred().secret}
                  value={val()}
                  placeholder={
                    cred().hasValue
                      ? t("settings.plugins.credentialSetPlaceholder")
                      : cred().placeholder || t("settings.plugins.credentialEmptyPlaceholder")
                  }
                  autoCapitalize="none"
                  autoCorrect={false}
                  submitBehavior="blurAndSubmit"
                  onChange={(e) => credDrafts.set({ ...credDrafts(), [key]: e.value })}
                  onSubmit={() => saveCredential(key)}
                  onBlur={() => {
                    if (val().length > 0) saveCredential(key);
                  }}
                />
                <View
                  style={{
                    width: 22,
                    height: 22, // token-exempt: compact inline icon box
                    alignItems: "center",
                    justifyContent: "center",
                    flexShrink: 0,
                  }}
                >
                  <If when={credSavedKey() === key}>
                    <Icon name="check" size="sm" tone="chart-2" />
                  </If>
                </View>
              </View>
            );
          }}
        </Each>
      </View>
    </If>
  );
}

/** Formats the resolved OJ identity returned by `verifyPlugin` (e.g. `kkksc03（UID 1）`). */
export function formatResolvedIdentity(
  res: Pick<VerifyPluginResultJs, "displayName" | "uid" | "handle">,
  fallbackHandle = "",
): string | undefined {
  const dn = res.displayName?.trim() || "";
  const uid = res.uid?.trim() || "";
  const h = res.handle?.trim() || fallbackHandle.trim();
  if (dn && uid) {
    if (dn !== uid) {
      return zhEn(`${dn}（UID ${uid}）`, `${dn} (UID ${uid})`);
    }
    return dn;
  }
  if (dn) {
    if (h && dn.toLowerCase() !== h.toLowerCase()) {
      return `${dn} (${h})`;
    }
    return dn;
  }
  if (uid && uid !== h) {
    return zhEn(`${h}（UID ${uid}）`, `${h} (UID ${uid})`);
  }
  return undefined;
}

export function isPlatformNeedsLogin(report: PlatformSyncReportJs): boolean {
  return Boolean(
    report.needsLogin ||
      report.status === "partial_needs_login" ||
      report.reason === "login_required",
  );
}

export function launchOjWebLogin(
  plugin: ExtendedPluginSummary,
  opts: {
    currentHandle?: string;
    onComplete?: (extractedHandle: string | null) => void;
    onReload?: () => void;
  } = {},
): void {
  const wl = parseJsonOpt<OjMetaSpec>(plugin.ojJson)?.web_login;
  if (!wl) return;
  const opened = openOjWebLoginWindow({
    pluginId: plugin.id,
    pluginName: plugin.name,
    webLogin: wl,
    currentHandle: (opts.currentHandle ?? plugin.handle ?? "").trim(),
    onComplete: ({ extractedHandle }) => {
      if (extractedHandle && !(opts.currentHandle ?? plugin.handle ?? "").trim()) {
        preview.setSyncHandle(plugin.id, extractedHandle);
      }
      refreshPluginsOverview(false);
      notifyPluginsChanged([plugin.id]);
      opts.onReload?.();
      if (opts.onComplete) {
        opts.onComplete(extractedHandle);
      } else {
        showToast({ tone: "success", text: zhEn("网页登录已就绪", "Web sign-in ready") });
        const effectiveHandle = (extractedHandle || opts.currentHandle || plugin.handle || "").trim();
        if (effectiveHandle.length > 0 && !isManualOnlyOj(plugin.id)) {
          void syncSinglePlatformWithToast(plugin, { onReload: opts.onReload });
        }
      }
    },
  });
  if (!opened) {
    showToast({
      tone: "issues",
      text: zhEn(
        "当前环境不支持内置网页登录，请展开手动 Cookie 填写。",
        "Built-in web sign-in is unavailable here; use manual Cookie instead.",
      ),
    });
  }
}

/** Reports per-platform sync outcomes via the single-slot bottom-right Toast (C-3 / C-4). */
export function presentSyncReportToast(
  platforms: readonly PlatformSyncReportJs[],
  allPlugins: readonly ExtendedPluginSummary[],
  onReload?: () => void,
): void {
  if (platforms.length === 0) {
    showToast({ tone: "info", text: t("settings.plugins.fillAccountFirst") });
    return;
  }

  const needsLoginPlat = platforms.find(isPlatformNeedsLogin);
  if (needsLoginPlat) {
    const platPlugin = allPlugins.find(
      (p) => p.id.trim().toLowerCase() === needsLoginPlat.platform.trim().toLowerCase(),
    );
    const displayName =
      platformDisplayName(needsLoginPlat.platform, isEn()) ||
      platPlugin?.name ||
      needsLoginPlat.platform;
    const hasWebLogin = Boolean(
      platPlugin && parseJsonOpt<OjMetaSpec>(platPlugin.ojJson)?.web_login,
    );
    showToast({
      tone: "issues",
      text: zhEn(
        `${displayName}需要登录才能同步提交记录`,
        `${displayName} requires sign-in to sync submissions`,
      ),
      action:
        hasWebLogin && platPlugin
          ? {
              label: zhEn("登录", "Sign in"),
              run: () => launchOjWebLogin(platPlugin, { onReload }),
            }
          : undefined,
      durationMs: 6000,
    });
    return;
  }

  const failed = platforms.filter((p) => !p.ok);
  if (failed.length > 0) {
    if (failed.length === 1 && failed[0]!.error) {
      showToast({ tone: "issues", text: failed[0]!.error });
    } else {
      showToast({
        tone: "issues",
        text: t("settings.plugins.syncPartialFailure", {
          failed: failed.map((f) => platformDisplayName(f.platform, isEn()) || f.platform).join(", "),
        }),
      });
    }
    return;
  }

  const subs = platforms.reduce((acc, p) => acc + p.submissionsSynced, 0);
  if (subs > 0) {
    showToast({
      tone: "success",
      text: zhEn(`已同步 ${subs} 条提交`, `Synced ${subs} submissions`),
    });
  } else {
    showToast({ tone: "success", text: t("settings.plugins.syncUpToDate") });
  }
}

/** Synchronizes a single OJ platform and drives the bottom-right single-slot Toast (C-3 / C-4). */
export async function syncSinglePlatformWithToast(
  plugin: ExtendedPluginSummary,
  opts: { onReload?: () => void } = {},
): Promise<void> {
  const displayName = platformDisplayName(plugin.id, isEn()) || plugin.name;
  showToast({
    tone: "info",
    text: zhEn(`正在同步 ${displayName}…`, `Syncing ${displayName}…`),
    durationMs: 60_000,
  });
  try {
    const report = await syncOjWithWebSession(plugin.id, false);
    const nextOverview = refreshPluginsOverview(false);
    setGlobalLastSyncedAt(nextOverview.lastSyncedAt ?? null);
    opts.onReload?.();
    refresh();
    notifyPluginsChanged([plugin.id]);
    if (!report.ok && report.error) {
      showToast({ tone: "issues", text: report.error });
      return;
    }
    const allPlugins = (nextOverview.plugins ?? []) as ExtendedPluginSummary[];
    presentSyncReportToast(report.platforms ?? [], allPlugins, opts.onReload);
  } catch (err) {
    showToast({
      tone: "issues",
      text: err instanceof Error ? err.message : String(err),
    });
  }
}

const OJ_LABEL_COL_WIDTH_SETTINGS = 210;
const OJ_LABEL_COL_WIDTH_ONBOARDING = 104;

function OjAccountRow(props: {
  plugin: ExtendedPluginSummary;
  mode: "settings" | "onboarding";
  first?: boolean;
  autoFocus?: boolean;
  onFocused?: () => void;
  onReload: () => void;
  onRequestTrust?: (plugin: ExtendedPluginSummary) => void;
  onUnlinkOrRevert?: (plugin: ExtendedPluginSummary) => void;
  onRequestUninstall?: (plugin: ExtendedPluginSummary) => void;
  customVerify?: (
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
  customSetHandle?: (pluginId: string, handle: string) => { ok: boolean; error?: string | null };
  onCustomConfigured?: (platform: string) => void;
}) {
  const p = () => props.plugin;
  const isSettings = () => props.mode === "settings";
  const handleDraft = signal(p().handle ?? "");
  const verifying = signal(false);
  const verifyStatus = signal<{ ok: boolean; text: string; identity?: string } | undefined>(undefined);
  let lastCommitted = (p().handle ?? "").trim();
  let lastFailedDraft: string | undefined;
  let inputRef: InputRef | undefined;

  // Keep unedited handleDraft in sync when an account is updated externally.
  effect(() => {
    const incomingRaw = p().handle ?? "";
    const incoming = incomingRaw.trim();
    if (incoming !== lastCommitted) {
      if (handleDraft().trim() === lastCommitted) {
        handleDraft.set(incomingRaw);
        verifyStatus.set(undefined);
        lastFailedDraft = undefined;
      }
      lastCommitted = incoming;
    }
  });

  // Auto-focus the handle input when this OJ was just trusted.
  effect(() => {
    if (props.autoFocus && inputRef) {
      const ref = inputRef;
      queueMicrotask(() => {
        ref.focus();
        props.onFocused?.();
      });
    }
  });

  const toggleEnabled = (next: boolean) => {
    const res = preview.setPluginEnabled(p().id, next);
    if (res.ok) {
      props.onReload();
    } else if (res.error) {
      showToast({ tone: "issues", text: res.error });
    }
  };

  const exportBuiltin = () => {
    const res = preview.exportBuiltinPlugin(p().id);
    if (res.ok) {
      showToast({ tone: "success", text: t("settings.plugins.exported") });
      props.onReload();
    } else if (res.error) {
      showToast({ tone: "issues", text: res.error });
    }
  };

  const commitAndVerify = async (force = false) => {
    if (verifying()) return;
    const trimmed = handleDraft().trim();
    if (!force && (trimmed === lastCommitted || trimmed === lastFailedDraft)) return;

    const manualOnly = isManualOnlyOj(p().id);
    if (trimmed.length === 0 || manualOnly) {
      if (trimmed === lastCommitted) return;
      const saveRes = props.customSetHandle
        ? props.customSetHandle(p().id, trimmed)
        : preview.setSyncHandle(p().id, trimmed);
      if (!saveRes.ok) {
        if (saveRes.error) showToast({ tone: "issues", text: saveRes.error });
        return;
      }
      lastCommitted = trimmed;
      lastFailedDraft = undefined;
      verifyStatus.set(trimmed ? { ok: true, text: t("settings.plugins.handleSaved") } : undefined);
      props.onReload();
      if (manualOnly && trimmed) {
        notifyPluginsChanged([p().id]);
        props.onCustomConfigured?.(p().id);
      }
      return;
    }

    verifying.set(true);
    try {
      const res = props.customVerify
        ? await props.customVerify(p().id, trimmed)
        : await preview.verifyPlugin(p().id, trimmed);
      if (res.ok) {
        const normalized = res.handle?.trim() || trimmed;
        const saveRes = props.customSetHandle
          ? props.customSetHandle(p().id, normalized)
          : preview.setSyncHandle(p().id, normalized);
        if (!saveRes.ok) {
          if (saveRes.error) showToast({ tone: "issues", text: saveRes.error });
          return;
        }
        handleDraft.set(normalized);
        lastCommitted = normalized;
        lastFailedDraft = undefined;
        const identity = formatResolvedIdentity(res, normalized);
        verifyStatus.set({
          ok: true,
          text: res.message || t("settings.plugins.verifyOk"),
          identity,
        });
        props.onReload();
        if (props.customVerify || props.customSetHandle) {
          notifyPluginsChanged([p().id]);
          props.onCustomConfigured?.(p().id);
        } else {
          // C-3: Automatically sync this platform immediately upon verification.
          void syncSinglePlatformWithToast(p(), { onReload: props.onReload });
        }
      } else {
        lastFailedDraft = trimmed;
        verifyStatus.set({
          ok: false,
          text: res.error || res.message || t("settings.plugins.verifyFailed"),
        });
      }
    } catch (err) {
      lastFailedDraft = trimmed;
      verifyStatus.set({
        ok: false,
        text: err instanceof Error ? err.message : t("settings.plugins.verifyFailed"),
      });
    } finally {
      verifying.set(false);
    }
  };

  const errorText = () => {
    const st = verifyStatus();
    if (st && !st.ok) return st.text;
    if (st && st.ok) return undefined;
    return p().lastError || undefined;
  };

  const moreEntries = (): MenuEntry[] => {
    const items: MenuEntry[] = [];
    if (isManualOnlyOj(p().id)) {
      if (p().enabled && !isPendingTrust(p()) && p().handle?.trim()) {
        items.push({ id: "sync", label: t("settings.plugins.syncNow"), icon: "refreshCw" });
      }
    } else if (handleDraft().trim().length > 0) {
      items.push({
        id: "verify",
        label: t("settings.plugins.reverify"),
        icon: "refreshCw",
        disabled: verifying(),
      });
    }
    if (Boolean(webLogin()) && p().credentials.length > 0) {
      items.push({
        id: "manualCookie",
        label: hasManualCred()
          ? zhEn("手动 Cookie（已设置）", "Manual Cookie (set)")
          : zhEn("手动 Cookie", "Manual Cookie"),
        icon: "lock",
      });
    }
    if (p().origin === "builtin") {
      items.push({
        id: "export",
        label: t("settings.plugins.exportLocalCopy"),
        icon: "copy",
      });
    }
    if (p().isLinked) {
      items.push({
        id: "unlink",
        label: zhEn("取消开发链接", "Unlink dev plugin"),
        icon: "x",
      });
    } else if (isOverridesBuiltin(p())) {
      items.push({
        id: "revert",
        label: zhEn("恢复内置版本", "Restore built-in"),
        icon: "rotateCcw",
      });
    } else if (p().origin === "local") {
      items.push({
        id: "uninstall",
        label: zhEn("卸载", "Uninstall"),
        icon: "trash",
        destructive: true,
      });
    }
    return items;
  };

  const desc = () => pluginDescription(p());
  const ojMeta = () => parseJsonOpt<OjMetaSpec>(p().ojJson);
  const webLogin = () => ojMeta()?.web_login ?? null;
  const manualCredsOpen = signal(false);
  const hasManualCred = () => p().credentials.some((c) => c.hasValue);
  const showWebLoginSubBar = () => isSettings() && Boolean(webLogin()) && !isPendingTrust(p());
  const showUnloggedHint = () =>
    !showWebLoginSubBar() && Boolean(webLogin()) && !p().webLoggedIn && !isPendingTrust(p()) && !hasManualCred();
  const handlePlaceholder = () => {
    const fromOj = resolveHandlePlaceholder(ojMeta(), isEn(), "");
    if (fromOj) return fromOj;
    const fromMeta = ojPlatformsMetadataMap().get(p().id.trim().toLowerCase())?.oj;
    return resolveHandlePlaceholder(fromMeta, isEn(), t("settings.plugins.handlePlaceholder"));
  };

  const startWebLogin = () => {
    launchOjWebLogin(p(), {
      currentHandle: handleDraft().trim(),
      onReload: props.onReload,
      onComplete: (extractedHandle) => {
        const nextHandle = extractedHandle?.trim() || "";
        if (nextHandle && handleDraft().trim().length === 0) {
          handleDraft.set(nextHandle);
        }
        props.onReload();
        showToast({ tone: "success", text: zhEn("网页登录已就绪", "Web sign-in ready") });
        const effective = handleDraft().trim() || nextHandle;
        if (effective.length > 0 && !isManualOnlyOj(p().id)) {
          if (handleDraft().trim() !== effective) handleDraft.set(effective);
          void commitAndVerify(true);
        }
      },
    });
  };

  const signOutWebLogin = () => {
    const res = preview.setPluginWebLoggedIn(p().id, false);
    if (res.ok) {
      props.onReload();
      showToast({ tone: "info", text: zhEn("已退出网页登录", "Signed out of web session") });
    } else if (res.error) {
      showToast({ tone: "issues", text: res.error });
    }
  };

  const labelColWidth = () =>
    isSettings() ? OJ_LABEL_COL_WIDTH_SETTINGS : OJ_LABEL_COL_WIDTH_ONBOARDING;

  const inputTestId = () =>
    isSettings() ? `oj-handle-${p().id}` : `training-onboarding-input-${p().id}`;
  const statusTestId = () =>
    isSettings() ? `oj-status-${p().id}` : `training-onboarding-status-${p().id}`;
  const errorTestId = () =>
    isSettings() ? `oj-error-${p().id}` : `training-onboarding-error-${p().id}`;

  return (
    <View
      style={{
        gap: SPACE[8],
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[12] }}>
        <View
          style={{
            width: labelColWidth(),
            minHeight: CONTROL.lg,
            justifyContent: "center",
            flexShrink: 0,
            gap: SPACE[2],
          }}
        >
          <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[6] }}>
            <Text
              style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }}
              class="text-foreground"
            >
              {isSettings() ? p().name : platformDisplayName(p().id, isEn()) || p().name}
            </Text>
            <If when={isSettings()}>
              <PluginBadges plugin={p()} hideBuiltinNetwork />
            </If>
          </View>
          <If when={isSettings() && desc().length > 0}>
            <TruncText
              style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
              class="text-muted-foreground"
            >
              {desc()}
            </TruncText>
          </If>
        </View>

        {/* Handle input + resolved identity + fixed-height status/error/unlogged hint slot */}
        <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
          <View
            style={{
              height: CONTROL.lg,
              borderRadius: RADIUS.sm,
              borderWidth: 1,
              flexDirection: "row",
              alignItems: "center",
              paddingLeft: SPACE[12],
              paddingRight: SPACE[4],
              gap: SPACE[6],
            }}
            class="border-border bg-card focus-within:border-primary focus-within:ring-1 focus-within:ring-inset focus-within:ring-ring transition-colors"
          >
            <Input
              testID={inputTestId()}
              ref={(node) => {
                inputRef = node ?? undefined;
                if (props.autoFocus && node) {
                  queueMicrotask(() => {
                    node.focus();
                    props.onFocused?.();
                  });
                }
              }}
              class="bg-transparent text-foreground placeholder:text-muted-foreground"
              style={{ flex: 1, minWidth: 0, height: CONTROL.md, fontSize: FONT_SIZE.caption }}
              value={handleDraft()}
              placeholder={handlePlaceholder()}
              autoCapitalize="none"
              autoCorrect={false}
              submitBehavior="blurAndSubmit"
              onChange={(e) => {
                handleDraft.set(e.value);
                lastFailedDraft = undefined;
                if (verifyStatus() !== undefined) verifyStatus.set(undefined);
              }}
              onSubmit={() => void commitAndVerify(true)}
              onBlur={() => void commitAndVerify(false)}
            />
            <If when={!verifying() && verifyStatus()?.ok && Boolean(verifyStatus()?.identity)}>
              <TruncText
                testID={`oj-identity-${p().id}`}
                style={{
                  maxWidth: 160,
                  flexShrink: 1,
                  fontSize: FONT_SIZE.caption,
                  lineHeight: LINE_HEIGHT.caption,
                  fontVariant: ["tabular-nums"],
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
                class="text-secondary-foreground"
                tooltip={tip(verifyStatus()!.identity!)}
              >
                {verifyStatus()!.identity}
              </TruncText>
            </If>
            <View
              testID={statusTestId()}
              tooltip={verifyStatus() ? tip(verifyStatus()!.text) : undefined}
              style={{
                width: 22,
                height: 22, // token-exempt: compact inline icon box
                alignItems: "center",
                justifyContent: "center",
                flexShrink: 0,
              }}
            >
              <If when={verifying()}>
                <DelayedSpinner active={true} size={13} />
              </If>
              <If when={!verifying() && verifyStatus() !== undefined}>
                <Icon
                  name={verifyStatus()?.ok ? "check" : "circleAlert"}
                  size="sm"
                  tone={verifyStatus()?.ok ? "chart-2" : "destructive"}
                />
              </If>
            </View>
          </View>
          <If when={Boolean(errorText()) || showUnloggedHint()}>
            <View style={{ minHeight: 16, justifyContent: "center" }}>
              <If
                when={Boolean(errorText())}
                else={
                  <If when={showUnloggedHint()}>
                    <TruncText
                      testID={`oj-unlogged-hint-${p().id}`}
                      style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                      class="text-muted-foreground"
                    >
                      {zhEn("未登录，只能同步公开信息", "Not signed in; only public profile info can be synced")}
                    </TruncText>
                  </If>
                }
              >
                <TruncText
                  testID={errorTestId()}
                  style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                  class="text-destructive"
                  tooltip={tip(errorText()!)}
                >
                  {errorText()}
                </TruncText>
              </If>
            </View>
          </If>
        </View>

        <If when={isSettings()}>
          <View style={{ height: CONTROL.lg, flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 0 }}>
            <If
              when={isPendingTrust(p())}
              else={
                <Switch
                  checked={p().enabled}
                  onChange={(e) => toggleEnabled(e.checked)}
                  trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                  thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
                />
              }
            >
              <Btn
                testID={`plugin-trust-btn-${p().id}`}
                variant="outline"
                size="sm"
                label={zhEn("确认信任", "Trust")}
                onPress={() => props.onRequestTrust?.(p())}
              />
            </If>
            <If when={moreEntries().length > 0}>
              <AppMenu
                align="end"
                entries={moreEntries()}
                onSelect={(id) => {
                  if (id === "verify") void commitAndVerify(true);
                  else if (id === "sync") void syncSinglePlatformWithToast(p(), { onReload: props.onReload });
                  else if (id === "manualCookie") manualCredsOpen.set(!manualCredsOpen());
                  else if (id === "export") exportBuiltin();
                  else if (id === "unlink" || id === "revert") props.onUnlinkOrRevert?.(p());
                  else if (id === "uninstall") props.onRequestUninstall?.(p());
                }}
                trigger={<MoreTrigger testID={`oj-more-${p().id}`} />}
              />
            </If>
          </View>
        </If>

        <If when={!isSettings() && isPendingTrust(p())}>
          <View style={{ height: CONTROL.lg, justifyContent: "center", flexShrink: 0 }}>
            <Btn
              testID={`plugin-trust-btn-${p().id}`}
              variant="outline"
              size="sm"
              label={zhEn("确认信任", "Trust")}
              onPress={() => props.onRequestTrust?.(p())}
            />
          </View>
        </If>

        <If when={!isSettings() && !isPendingTrust(p()) && Boolean(webLogin()) && !p().webLoggedIn}>
          <View style={{ height: CONTROL.lg, justifyContent: "center", flexShrink: 0 }}>
            <Btn
              testID={`oj-weblogin-${p().id}`}
              variant="outline"
              size="sm"
              label={zhEn("登录", "Sign in")}
              onPress={startWebLogin}
            />
          </View>
        </If>
      </View>

      <If
        when={showWebLoginSubBar()}
        else={
          <If when={isSettings()}>
            <CredentialRows plugin={p()} onReload={props.onReload} />
          </If>
        }
      >
        <View style={{ gap: SPACE[8] }}>
          <View
            testID={`oj-weblogin-bar-${p().id}`}
            class="bg-muted/50"
            style={{
              borderRadius: RADIUS.sm,
              paddingLeft: SPACE[12],
              paddingRight: SPACE[8],
              paddingTop: SPACE[6],
              paddingBottom: SPACE[6],
              flexDirection: "row",
              alignItems: "center",
              justifyContent: "space-between",
              gap: SPACE[8],
            }}
          >
            <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
              <If
                when={p().webLoggedIn}
                else={
                  <TruncText
                    testID={`oj-unlogged-hint-${p().id}`}
                    style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                    class="text-muted-foreground"
                  >
                    {hasManualCred()
                      ? zhEn("已使用手动 Cookie", "Using manual Cookie")
                      : zhEn("未登录，只能同步公开信息", "Not signed in; only public profile info can be synced")}
                  </TruncText>
                }
              >
                <Icon name="check" size="sm" tone="chart-2" />
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {zhEn("网页已登录", "Signed in")}
                </Text>
              </If>
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
              <If
                when={p().webLoggedIn}
                else={
                  <Btn
                    testID={`oj-weblogin-${p().id}`}
                    variant="outline"
                    size="sm"
                    label={zhEn("网页登录", "Web Sign-in")}
                    onPress={startWebLogin}
                  />
                }
              >
                <Btn
                  testID={`oj-weblogin-relogin-${p().id}`}
                  variant="outline"
                  size="sm"
                  label={zhEn("重新登录", "Re-sign in")}
                  onPress={startWebLogin}
                />
                <Btn
                  testID={`oj-weblogin-signout-${p().id}`}
                  variant="ghost"
                  size="sm"
                  label={zhEn("退出", "Sign out")}
                  onPress={signOutWebLogin}
                />
              </If>
            </View>
          </View>
          <If when={manualCredsOpen()}>
            <CredentialRows plugin={p()} onReload={props.onReload} />
          </If>
        </View>
      </If>
    </View>
  );
}

function sourceToStubPlugin(src: OnboardingOjSourceLike): ExtendedPluginSummary {
  const ojSpec: OjMetaSpec = {};
  if (src.handlePlaceholder) ojSpec.handle_placeholder = src.handlePlaceholder;
  if (src.handlePlaceholderEn) ojSpec.handle_placeholder_en = src.handlePlaceholderEn;
  return {
    id: src.id,
    name: src.name,
    version: "",
    description: "",
    origin: "builtin",
    enabled: true,
    capabilities: ["oj_source"],
    domains: [],
    workspaceRead: false,
    credentials: [],
    handle: src.handle,
    ojJson: Object.keys(ojSpec).length > 0 ? JSON.stringify(ojSpec) : null,
    webLoggedIn: false,
  };
}

export interface OjAccountsCardProps {
  mode: "settings" | "onboarding";
  /** Optional explicit plugin list (Settings passes its reactive `ojPlugins()`). */
  plugins?: readonly ExtendedPluginSummary[];
  /** Optional test-only source list override (used when `verifyPlugin`/`setSyncHandle` are mocked in tests). */
  sourcesOverride?: readonly OnboardingOjSourceLike[];
  onReload?: () => void;
  onRequestTrust?: (plugin: ExtendedPluginSummary) => void;
  onUnlinkOrRevert?: (plugin: ExtendedPluginSummary) => void;
  onRequestUninstall?: (plugin: ExtendedPluginSummary) => void;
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
  onAccountConfigured?: (platform: string) => void;
  /** Optional trailing rows inside the same container (e.g. Sync & Auto-sync rows in Settings). */
  children?: JSX.Element;
}

export function OjAccountsCard(props: OjAccountsCardProps) {
  const autoFocusId = signal<string | undefined>(undefined);
  const localPendingTrust = signal<ExtendedPluginSummary | undefined>(undefined);
  const localOverview = signal<ExtendedPluginSummary[]>([]);

  const loadLocalOjPlugins = () => {
    try {
      const ov = cachedPluginsOverview() ?? refreshPluginsOverview(false);
      localOverview.set(
        ((ov.plugins ?? []) as ExtendedPluginSummary[]).filter((p) =>
          p.capabilities.includes("oj_source"),
        ),
      );
    } catch {
      // Ignore in headless tests without a native plugin manager.
    }
  };

  if (!props.plugins && !props.sourcesOverride) {
    loadLocalOjPlugins();
  }

  let lastRev = pluginsRevision();
  effect(() => {
    const rev = pluginsRevision();
    if (rev === lastRev) return;
    lastRev = rev;
    if (!props.plugins && !props.sourcesOverride) {
      loadLocalOjPlugins();
    }
  });

  const resolvedPlugins = computed<ExtendedPluginSummary[]>(() => {
    if (props.plugins) return [...props.plugins];
    if (props.sourcesOverride) {
      // If running with real native plugins (not mocked tests), prefer full PluginSummaryJs
      // so webLoggedIn, ojJson, and pendingTrust are available.
      if (!props.verifyPlugin && !props.setSyncHandle) {
        const native = localOverview();
        if (native.length > 0) return native;
      }
      return props.sourcesOverride.map(sourceToStubPlugin);
    }
    return localOverview();
  });

  const handleReload = () => {
    if (props.onReload) {
      props.onReload();
    } else {
      const next = refreshPluginsOverview(false);
      setGlobalLastSyncedAt(next.lastSyncedAt ?? null);
      loadLocalOjPlugins();
      notifyPluginsChanged();
    }
  };

  const confirmLocalTrust = (plugin: PluginSummaryJs) => {
    const res = preview.trustPlugin(plugin.id);
    localPendingTrust.set(undefined);
    handleReload();
    notifyPluginsChanged([plugin.id]);
    if (res.ok) {
      autoFocusId.set(plugin.id);
      showToast({
        tone: "success",
        text: zhEn(`已信任并启用「${plugin.name}」`, `Trusted and enabled "${plugin.name}"`),
      });
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const cancelLocalTrust = () => {
    if (!localPendingTrust()) return;
    localPendingTrust.set(undefined);
    showToast({
      tone: "info",
      text: zhEn("插件已安装，待确认信任后可用", "Plugin installed; awaiting trust confirmation"),
    });
  };

  const isSettings = () => props.mode === "settings";

  return (
    <View style={{ gap: isSettings() ? SPACE[20] : SPACE[16] }}>
      <Each
        of={resolvedPlugins()}
        key={(p) => `${p.id}:${p.origin}:${Boolean(p.pendingTrust)}`}
      >
        {(plugin) => (
          <OjAccountRow
            plugin={plugin()}
            mode={props.mode}
            first={plugin().id === resolvedPlugins()[0]?.id}
            autoFocus={autoFocusId() === plugin().id}
            onFocused={() => {
              if (autoFocusId() === plugin().id) autoFocusId.set(undefined);
            }}
            onReload={handleReload}
            onRequestTrust={(p) => {
              if (props.onRequestTrust) props.onRequestTrust(p);
              else localPendingTrust.set(p);
            }}
            onUnlinkOrRevert={props.onUnlinkOrRevert}
            onRequestUninstall={props.onRequestUninstall}
            customVerify={props.verifyPlugin}
            customSetHandle={props.setSyncHandle}
            onCustomConfigured={props.onAccountConfigured}
          />
        )}
      </Each>

      {/* C-1: "添加 OJ…" picker row at the bottom of the OJ list */}
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
        }}
      >
        <Btn
          testID="oj-add-btn"
          variant="ghost"
          size="sm"
          icon="plus"
          label={zhEn("添加 OJ…", "Add OJ…")}
          onPress={() => openGetMore("oj")}
        />
      </View>

      {props.children}

      <PluginTrustModal
        plugin={localPendingTrust()}
        onConfirm={confirmLocalTrust}
        onCancel={cancelLocalTrust}
      />
    </View>
  );
}
