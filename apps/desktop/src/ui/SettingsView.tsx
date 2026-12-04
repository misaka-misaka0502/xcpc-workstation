// Grouped settings view: left category rail (workspace, layout, toolchain, accounts, extensions, …)
// paired with rounded cards on the right.

import {
  cleanup,
  Clipboard,
  computed,
  effect,
  Scroll,
  signal,
  Text,
  View,
} from "nsh";
import { Input, Switch } from "nsh/base";
import { promptForUpdate, shellInfo } from "nsh/updater";
import { Preview, type AboutInfoJs, type PluginsOverviewJs, type ToolchainStatusJs } from "xcpc-workstation/native";
import { BrandIcon } from "./BrandIcon";
import { ErrorDisplay } from "./ErrorDisplay";
import { ExtensionsPane } from "./ExtensionsPane";
import { languagePref, locale, resolveLocalized, t, type LanguagePref, type MessageKey } from "./i18n";
import { Icon, type IconName } from "./Icon";
import { Btn, createTransientFlag, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "./kit";
import { Collapsible, DetailHeader, GUTTER, Section, SectionRow } from "./layout";
import { abbreviateHome, pathBase } from "./logic";
import { AppMenu, MoreTrigger, type MenuEntry } from "./Menu";
import { DialogHeader, Modal } from "./Modal";
import {
  isOverridesBuiltin,
  OjAccountsCard,
  presentSyncReportToast,
  type ExtendedPluginSummary,
} from "./OjAccountsCard";
import { syncOjWithWebSession } from "./ojWebSession";
import { PluginTrustModal } from "./PluginTrustModal";
import { chevronTransition, colorTransition, indicatorTransition } from "./tokens";
import { ShortcutsList } from "./ShortcutsModal";
import {
  activeRevision,
  brandReplayOpen,
  cachedPluginsOverview,
  ensureToolchainLoaded,
  errorOf,
  globalLastSyncedAt,
  info,
  notifyPluginsChanged,
  openError,
  openGetMore,
  openRecent,
  pickWorkspace,
  pluginsRevision,
  preview,
  refresh,
  refreshPluginsOverview,
  refreshToolchain,
  requestNewWorkspace,
  resetEditorTypography,
  selectThemePreset,
  setGlobalLastSyncedAt,
  settingsSection,
  syncPrefsCache,
  toolchainAdvancedOpen,
  toolchainState,
  updateAppearanceMode,
  updateEditorFontSize,
  updateEditorLigatures,
  updateEditorLineHeight,
  updateEditorVimMode,
  updateLanguagePref,
  workspaceVersion,
  type SettingsSection,
  type UiError,
} from "./store";
import { showToast } from "./Toast";
import { formatPluginError } from "./tools/pluginErrors";
import { zhEn } from "./training/locale";
import {
  editorialTemplates,
  encodeSingleOptionPatch,
  loadTemplatesCatalog,
  parsePluginTemplateRef,
  statementTemplates,
  type TemplateOptionMap,
} from "./templates";
import { ForkTemplateModal, InstallPresetModal, TemplateOptionsEditor, TemplatePicker } from "./TemplateOptionsEditor";
import {
  activeThemePreset,
  appearanceMode,
  DEFAULT_EDITOR_FONT_SIZE,
  DEFAULT_EDITOR_LIGATURES,
  DEFAULT_EDITOR_LINE_HEIGHT,
  editorFontSize,
  editorLigatures,
  editorLineHeight,
  editorVimMode,
  hasCustomColorOverrides,
  MONO,
  THEME_PRESETS,
  token,
  uiFontSource,
  type AppearanceMode,
  type ThemePresetId,
} from "./theme";
import {
  customOverrideInputValue,
  dedupDetectedCompilers,
  hasInvalidCxxOverride,
  middleTruncatePath,
  normalizeCxxOverrideInput,
} from "./studio/buildLogic";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, ICON_SIZE, LINE_HEIGHT, RADIUS, ROW, SPACE } from "./tokens";
const NAV_ITEMS: readonly { id: SettingsSection; labelKey: MessageKey; icon: IconName }[] = [
  { id: "workspace", labelKey: "settings.nav.workspace", icon: "folder" },
  { id: "layout", labelKey: "settings.nav.layout", icon: "fileText" },
  { id: "toolchain", labelKey: "settings.nav.toolchain", icon: "terminal" },
  { id: "accounts", labelKey: "settings.nav.accounts", icon: "circleUser" },
  { id: "extensions", labelKey: "settings.nav.extensions", icon: "package" },
  { id: "appearance", labelKey: "settings.nav.appearance", icon: "palette" },
  { id: "editor", labelKey: "settings.nav.editor", icon: "squareCode" },
  { id: "shortcuts", labelKey: "settings.nav.shortcuts", icon: "keyboard" },
  { id: "about", labelKey: "settings.nav.about", icon: "info" },
];

const NAV_ITEM_HEIGHT = 34;
const NAV_ITEM_GAP = 4;
const PRESET_SWATCH_SIZE = 18;

// 「跟随系统」 always comes first (P-5).
const APPEARANCE_OPTIONS: readonly { value: AppearanceMode; labelKey: MessageKey }[] = [
  { value: "system", labelKey: "settings.appearance.system" },
  { value: "light", labelKey: "settings.appearance.light" },
  { value: "dark", labelKey: "settings.appearance.dark" },
];

const LANGUAGE_OPTIONS: readonly { value: LanguagePref; label: () => string }[] = [
  { value: "system", label: () => t("settings.appearance.system") },
  { value: "zh-CN", label: () => "简体中文" },
  { value: "en", label: () => "English" },
];

const MIN_FONT_SIZE = 12;
const MAX_FONT_SIZE = 18;
const FONT_SIZE_STEP = 0.5;
const MIN_LINE_HEIGHT = 1.4;
const MAX_LINE_HEIGHT = 1.8;
const LINE_HEIGHT_STEP = 0.05;

export function readAboutInfo(): AboutInfoJs {
  try {
    return Preview.aboutInfo();
  } catch {
    return {
      version: "0.1.0",
      commit: "unknown",
      buildDate: "unknown",
      isDev: true,
      os: "unknown",
      arch: "unknown",
      fontSource: "unknown",
    };
  }
}

function formatVersion(version: string): string {
  return version.startsWith("v") ? version : `v${version}`;
}

function shortCommitOf(commit: string): string {
  const trimmed = commit.trim();
  if (!trimmed || trimmed.toLowerCase() === "unknown") return "";
  return trimmed.slice(0, 7);
}

/** Unified app version formatter shared by About page and Brand page footer (§2.7). */
export function formatAppVersion(about: Pick<AboutInfoJs, "version" | "commit" | "isDev">): string {
  const base = formatVersion(about.version);
  if (!about.isDev) return base;
  const shortCommit = shortCommitOf(about.commit);
  return shortCommit && shortCommit.toLowerCase() !== "dev"
    ? `${base}-dev (${shortCommit})`
    : `${base}-dev`;
}

function formatDiagnostics(about: AboutInfoJs): string {
  const commit = shortCommitOf(about.commit) || "unknown";
  return [
    `XCPC Workstation ${formatAppVersion(about)}`,
    `Commit: ${commit}`,
    `Build Date: ${about.buildDate}`,
    `Platform: ${about.os} (${about.arch})`,
    `Fonts: UI=${uiFontSource()}; Typesetting=${about.fontSource}`,
  ].join("\n");
}

function isDevShell(): boolean {
  try {
    return shellInfo().version == null;
  } catch {
    return true;
  }
}

/** A folder: its name over its path, with the full path on hover when it is cut off. */
function Folder(props: { path: string; note?: string }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
      <Icon name="folder" size="lg" />
      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <TruncText
            style={{ numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }}
            class="text-foreground"
          >
            {pathBase(props.path)}
          </TruncText>
          {props.note && (
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
              {props.note}
            </Text>
          )}
        </View>
        <TruncText
          label={props.path}
          style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
          class="text-muted-foreground"
        >
          {abbreviateHome(props.path)}
        </TruncText>
      </View>
    </View>
  );
}

/** Numeric stepper for editor font size and line height. */
function Stepper(props: {
  valueLabel: string;
  canDec: boolean;
  canInc: boolean;
  onDec: () => void;
  onInc: () => void;
  testIDPrefix?: string;
}) {
  return (
    <View
      style={{
        height: CONTROL.md,
        borderRadius: RADIUS.sm,
        borderWidth: 1,
        flexDirection: "row",
        alignItems: "center",
        paddingLeft: SPACE[2],
        paddingRight: SPACE[2],
        gap: SPACE[2],
      }}
      class="border-border bg-muted/50"
    >
      <IconBtn
        testID={props.testIDPrefix ? `${props.testIDPrefix}-dec` : undefined}
        icon="minus"
        size="sm"
        disabled={!props.canDec}
        onPress={props.onDec}
      />
      <Text
        style={{
          minWidth: 54,
          textAlign: "center",
          fontSize: FONT_SIZE.caption,
          lineHeight: LINE_HEIGHT.caption,
          fontVariant: ["tabular-nums"],
        }}
        class="text-foreground"
      >
        {props.valueLabel}
      </Text>
      <IconBtn
        testID={props.testIDPrefix ? `${props.testIDPrefix}-inc` : undefined}
        icon="plus"
        size="sm"
        disabled={!props.canInc}
        onPress={props.onInc}
      />
    </View>
  );
}

function WorkspacePane(props: { active: boolean }) {
  const copied = signal(false);
  const showJson = signal(false);
  const revealError = signal<UiError | undefined>(undefined);
  const rev = activeRevision(() => props.active);
  const root = computed(() => info().root);

  const snippet = computed(() => {
    void rev();
    return root() ? preview.mcpConfigSnippet() : "";
  });
  const recent = computed(() => {
    void workspaceVersion();
    const cur = root();
    return preview.recentWorkspaces().filter((p) => p !== cur).slice(0, 5);
  });

  let copyTimer: number | undefined;
  cleanup(() => clearTimeout(copyTimer));

  effect(() => {
    void workspaceVersion();
    revealError.set(undefined);
  });

  const copy = () => {
    void Clipboard.writeText(snippet()).then(() => {
      copied.set(true);
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => copied.set(false), 1500);
    });
  };
  const reveal = async () => {
    const res = await preview.revealInFolder(info().root);
    revealError.set(res.ok ? undefined : errorOf(res));
  };

  const sectionError = () => openError() ?? revealError();
  const clearErrors = () => {
    openError.set(undefined);
    revealError.set(undefined);
  };

  return (
    <View style={{ gap: SPACE[32] }}>
      <Section title={t("settings.workspace.title")} description={t("settings.workspace.desc")}>
        <SectionRow first trailing={<Btn label={t("common.revealInFolder")} icon="folderOpen" onPress={() => void reveal()} />}>
          <Folder path={info().root} note={info().readOnly ? t("common.readOnly") : undefined} />
        </SectionRow>
        <If when={recent().length > 0}>
          <View style={{ gap: SPACE[6] }}>
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
              {t("settings.workspace.recent")}
            </Text>
            <View style={{ gap: SPACE[4] }}>
              <Each of={recent()} key={(p) => p}>
                {(path) => (
                  <View
                    onPress={() => openRecent(path())}
                    class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      height: 48,
                      paddingLeft: SPACE[8],
                      paddingRight: SPACE[8],
                      borderRadius: RADIUS.md,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[8],
                      ...colorTransition(),
                    }}
                  >
                    <View style={{ flex: 1, minWidth: 0 }}>
                      <Folder path={path()} />
                    </View>
                    <Icon name="arrowRight" size="md" tone="muted-foreground" />
                  </View>
                )}
              </Each>
            </View>
          </View>
        </If>
        <If when={sectionError()}>
          <ErrorDisplay error={sectionError()} onDismiss={clearErrors} />
        </If>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[8] }}>
          <Btn label={t("settings.workspace.openExisting")} icon="folderOpen" onPress={() => void pickWorkspace()} />
          <Btn label={t("settings.workspace.newWorkspace")} icon="folderPlus" onPress={() => requestNewWorkspace()} />
        </View>
      </Section>

      <Section
        title={t("settings.mcp.title")}
        description={
          info().readOnly
            ? t("settings.mcp.descReadOnly")
            : t("settings.mcp.desc")
        }
      >
        <SectionRow
          first
          trailing={
            <Btn
              label={copied() ? t("common.copied") : t("settings.mcp.copyConfig")}
              icon={copied() ? "check" : "copy"}
              variant="outline"
              onPress={copy}
              style={{ minWidth: 104 }}
            />
          }
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Icon name="bot" size="lg" />
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
              {t("settings.mcp.hint")}
            </Text>
          </View>
        </SectionRow>
        <View style={{ gap: SPACE[8] }}>
          <View
            onPress={() => showJson.set(!showJson())}
            class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
            style={{
              height: ROW.menu,
              alignSelf: "flex-start",
              paddingLeft: SPACE[6],
              paddingRight: SPACE[8],
              borderRadius: RADIUS.sm,
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[6],
              ...colorTransition(),
            }}
          >
            <Icon
              name="chevronDown"
              size="sm"
              tone="muted-foreground"
              style={{
                transform: showJson() ? "rotate(0deg)" : "rotate(-90deg)",
                ...chevronTransition(),
              }}
            />
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
              {showJson() ? t("settings.mcp.hideConfig") : t("settings.mcp.showConfig")}
            </Text>
          </View>
          <Collapsible open={showJson()}>
            <View style={{ borderRadius: RADIUS.md }} class="bg-muted/50">
              <Scroll horizontal style={{ maxWidth: "100%" }}>
                <View style={{ padding: SPACE[12] }}>
                  <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                    {snippet()}
                  </Text>
                </View>
              </Scroll>
            </View>
          </Collapsible>
        </View>
      </Section>
    </View>
  );
}

function LayoutPane(props: { active: boolean }) {
  const err = signal<UiError | undefined>(undefined);
  const forkOpen = signal(false);
  const presetOpen = signal(false);
  const rev = activeRevision(() => props.active);

  const catalog = computed(() => {
    void rev();
    void workspaceVersion();
    return loadTemplatesCatalog();
  });

  const wsReadOnly = () => info().readOnly;
  const stmtTemplates = computed(() => statementTemplates(catalog()));
  const edTemplates = computed(() => editorialTemplates(catalog()));
  const tplId = () => catalog().default || "olymp-classic";
  const tplInfo = computed(() => catalog().templates.find((t) => t.id === tplId()));
  const stmtDefaultName = () => (tplInfo() ? resolveLocalized(tplInfo()!.name) || tplId() : tplId());
  const pluginRef = computed(() => parsePluginTemplateRef(tplId()));
  const isPluginTemplate = computed(() => tplInfo()?.source?.kind === "plugin");
  const canInstallMissingPreset = () => !tplInfo() && !pluginRef() && catalog().presets.some((p) => p.id === tplId());
  const wsOpts = computed<TemplateOptionMap>(() => catalog().workspaceOptions[tplId()] ?? {});
  const hasBookFields = computed(() => (tplInfo()?.schema.fields ?? []).some((f) => f.scope === "book"));
  const hasCustomOpts = computed(() => Object.keys(wsOpts()).length > 0);

  // Editorial template (optional; null = follow statement template)
  const edTplExplicit = () => catalog().defaultEditorial;
  const edTplId = () => edTplExplicit() || tplId();
  const edTplInfo = computed(() => catalog().templates.find((t) => t.id === edTplId()));
  const edPluginRef = computed(() => (edTplExplicit() ? parsePluginTemplateRef(edTplExplicit()!) : null));
  const isEdPluginTemplate = computed(() => !!edTplExplicit() && edTplInfo()?.source?.kind === "plugin");
  const hasDistinctEditorial = () => !!edTplExplicit() && edTplExplicit() !== tplId();
  const edWsOpts = computed<TemplateOptionMap>(() => (hasDistinctEditorial() ? (catalog().workspaceOptions[edTplId()] ?? {}) : {}));
  const hasEdBookFields = computed(() => hasDistinctEditorial() && (edTplInfo()?.schema.fields ?? []).some((f) => f.scope === "book"));
  const hasEdCustomOpts = computed(() => Object.keys(edWsOpts()).length > 0);

  const apply = (res: { ok: boolean; code?: string | null; error?: string | null }, ctx: string) => {
    err.set(errorOf(res, ctx));
    if (res.ok) refresh();
  };

  const ejectEditorialPluginTemplate = () => {
    const src = edTplInfo()?.source;
    if (src?.kind !== "plugin" || typeof preview.ejectPluginTemplate !== "function") return;
    const res = preview.ejectPluginTemplate(src.plugin_id, src.template_id, null);
    if (!res.ok) {
      err.set(errorOf(res, t("ctx.ejectPluginTemplate")));
      return;
    }
    try {
      const parsed = res.reportJson ? (JSON.parse(res.reportJson) as { name?: string }) : {};
      if (parsed.name) {
        apply(preview.updateWorkspaceEditorialTemplate(parsed.name, false, null), t("ctx.switchDefaultTemplate"));
      } else {
        refresh();
      }
    } catch {
      refresh();
    }
  };

  const resetAllEdOpts = () => {
    const keys = Object.keys(edWsOpts());
    if (keys.length === 0) return;
    const clearMap: Record<string, null> = {};
    for (const k of keys) clearMap[k] = null;
    apply(
      preview.updateWorkspaceEditorialTemplate(null, false, JSON.stringify({ [edTplId()]: clearMap })),
      t("ctx.restoreDefaultLayout"),
    );
  };

  const ejectCurrentPluginTemplate = () => {
    const src = tplInfo()?.source;
    if (src?.kind !== "plugin" || typeof preview.ejectPluginTemplate !== "function") return;
    const res = preview.ejectPluginTemplate(src.plugin_id, src.template_id, null);
    if (!res.ok) {
      err.set(errorOf(res, t("ctx.ejectPluginTemplate")));
      return;
    }
    try {
      const parsed = res.reportJson ? (JSON.parse(res.reportJson) as { name?: string }) : {};
      if (parsed.name) {
        apply(preview.updateWorkspaceTemplate(parsed.name, false, null), t("ctx.switchDefaultTemplate"));
      } else {
        refresh();
      }
    } catch {
      refresh();
    }
  };

  const resetAllOpts = () => {
    const keys = Object.keys(wsOpts());
    if (keys.length === 0) return;
    const clearMap: Record<string, null> = {};
    for (const k of keys) clearMap[k] = null;
    apply(
      preview.updateWorkspaceTemplate(null, false, JSON.stringify({ [tplId()]: clearMap })),
      t("ctx.restoreDefaultLayout"),
    );
  };

  const stmtMoreEntries = (): MenuEntry[] => {
    const items: MenuEntry[] = [
      { id: "preset", label: t("settings.layout.addFromPreset"), icon: "plus" },
    ];
    if (tplInfo() && !isPluginTemplate()) {
      items.push(
        { id: "edit", label: t("settings.layout.editTemplate"), icon: "filePenLine" },
        { id: "fork", label: t("settings.layout.forkTemplate"), icon: "copy" },
      );
    } else if (isPluginTemplate()) {
      items.push({ id: "eject", label: t("template.ejectToWorkspace"), icon: "copy" });
    }
    items.push(
      { separator: true, id: "sep-preamble" },
      { id: "preamble", label: t("settings.layout.preamble"), icon: "code" },
    );
    return items;
  };

  const editorialMoreEntries = (): MenuEntry[] => {
    if (!hasDistinctEditorial() || !edTplInfo()) return [];
    if (isEdPluginTemplate()) {
      return [{ id: "eject", label: t("template.ejectToWorkspace"), icon: "copy" }];
    }
    return [{ id: "edit", label: t("settings.layout.editTemplate"), icon: "filePenLine" }];
  };

  return (
    <View style={{ gap: SPACE[32] }}>
      <Section
        title={t("settings.layout.defaultTemplateTitle")}
        description={t("settings.layout.defaultTemplateDesc")}
      >
        <View style={{ paddingTop: SPACE[8], gap: SPACE[12] }}>
          <TemplatePicker
            templates={stmtTemplates()}
            value={tplId()}
            width={240}
            hideLabel
            readOnly={wsReadOnly()}
            onChange={(nextId) => apply(preview.updateWorkspaceTemplate(nextId, false, null), t("ctx.switchDefaultTemplate"))}
            onAddFromPreset={!wsReadOnly() ? () => presetOpen.set(true) : undefined}
            trailing={
              !wsReadOnly() ? (
                <AppMenu
                  align="start"
                  entries={stmtMoreEntries()}
                  onSelect={(id) => {
                    if (id === "preset") presetOpen.set(true);
                    else if (id === "edit") void preview.openTemplateFile(tplId()).then((res) => !res.ok && err.set(errorOf(res, t("ctx.openTemplateFile"))));
                    else if (id === "fork") forkOpen.set(true);
                    else if (id === "eject") ejectCurrentPluginTemplate();
                    else if (id === "preamble") void preview.openPreambleFile().then((res) => !res.ok && err.set(errorOf(res, t("ctx.openPreambleFile"))));
                  }}
                  trigger={<MoreTrigger testID="layout-template-more" />}
                />
              ) : undefined
            }
          />
          <If when={!tplInfo()}>
            <View class="border border-border bg-muted/40" style={{ borderRadius: RADIUS.md, padding: SPACE[12], gap: SPACE[6] }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Icon name="triangleAlert" size="sm" tone="destructive" />
                <Text style={{ flex: 1, fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {pluginRef()
                    ? t("template.missingPluginTitle", { pluginId: pluginRef()!.pluginId })
                    : t("settings.layout.missingTemplateTitle", { id: tplId() })}
                </Text>
              </View>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {pluginRef()
                  ? t("template.missingPluginDesc", { pluginId: pluginRef()!.pluginId })
                  : t("settings.layout.missingTemplateDesc")}
              </Text>
              <If when={!wsReadOnly()}>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6], paddingTop: SPACE[2] }}>
                  <If
                    when={!!pluginRef()}
                    else={
                      <If
                        when={canInstallMissingPreset()}
                        else={
                          <Btn
                            variant="outline"
                            label={t("settings.layout.addFromPreset")}
                            icon="plus"
                            onPress={() => presetOpen.set(true)}
                          />
                        }
                      >
                        <Btn
                          variant="outline"
                          label={t("settings.layout.installFromPreset")}
                          icon="plus"
                          onPress={() => apply(preview.installPresetTemplate(tplId(), tplId()), t("ctx.installPresetTemplate"))}
                        />
                      </If>
                    }
                  >
                    <Btn
                      variant="outline"
                      label={t("getMore.title.template")}
                      icon="download"
                      onPress={() => openGetMore("template")}
                    />
                  </If>
                </View>
              </If>
            </View>
          </If>
        </View>
      </Section>

      <If when={hasBookFields()}>
        <Section
          title={t("settings.layout.defaultParamsTitle")}
          description={t("settings.layout.defaultParamsDesc")}
          trailing={
            <If when={!wsReadOnly() && hasCustomOpts()}>
              <Btn label={t("common.restoreDefault")} icon="rotateCcw" variant="ghost" onPress={resetAllOpts} />
            </If>
          }
        >
          <View style={{ paddingTop: SPACE[8] }}>
            <TemplateOptionsEditor
              ownerKey={`workspace:${info().root}:${tplId()}`}
              template={tplInfo()}
              scope="book"
              baseValues={{}}
              overrideValues={wsOpts()}
              fonts={catalog().fonts}
              readOnly={wsReadOnly()}
              restoreTooltip={t("common.restoreTemplateDefault")}
              onChange={(key, value) =>
                apply(
                  preview.updateWorkspaceTemplate(null, false, encodeSingleOptionPatch(tplId(), key, value)),
                  t("ctx.updateDefaultLayout"),
                )
              }
            />
          </View>
        </Section>
      </If>

      <Section
        title={t("settings.layout.editorialTemplateTitle")}
        description={t("settings.layout.editorialTemplateDesc")}
      >
        <View style={{ paddingTop: SPACE[8], gap: SPACE[12] }}>
          <TemplatePicker
            templates={edTemplates()}
            value={edTplId()}
            width={240}
            hideLabel
            testId="editorial-template-picker"
            followLabel={t("template.followStatementNamed", { name: stmtDefaultName() })}
            following={!edTplExplicit()}
            onFollow={() => apply(preview.updateWorkspaceEditorialTemplate(null, true, null), t("ctx.switchDefaultTemplate"))}
            readOnly={wsReadOnly()}
            onChange={(nextId) => apply(preview.updateWorkspaceEditorialTemplate(nextId, false, null), t("ctx.switchDefaultTemplate"))}
            trailing={
              !wsReadOnly() && editorialMoreEntries().length > 0 ? (
                <AppMenu
                  align="start"
                  entries={editorialMoreEntries()}
                  onSelect={(id) => {
                    if (id === "edit") void preview.openTemplateFile(edTplId()).then((res) => !res.ok && err.set(errorOf(res, t("ctx.openTemplateFile"))));
                    else if (id === "eject") ejectEditorialPluginTemplate();
                  }}
                  trigger={<MoreTrigger testID="layout-editorial-more" />}
                />
              ) : undefined
            }
          />
          <If when={!!edTplExplicit() && !edTplInfo()}>
            <View class="border border-border bg-muted/40" style={{ borderRadius: RADIUS.md, padding: SPACE[12], gap: SPACE[6] }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Icon name="triangleAlert" size="sm" tone="destructive" />
                <Text style={{ flex: 1, fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {edPluginRef()
                    ? t("template.missingPluginTitle", { pluginId: edPluginRef()!.pluginId })
                    : t("settings.layout.missingTemplateTitle", { id: edTplId() })}
                </Text>
              </View>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {edPluginRef()
                  ? t("template.missingPluginDesc", { pluginId: edPluginRef()!.pluginId })
                  : t("settings.layout.missingTemplateDesc")}
              </Text>
              <If when={!wsReadOnly() && !!edPluginRef()}>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6], paddingTop: SPACE[2] }}>
                  <Btn
                    variant="outline"
                    label={t("getMore.title.template")}
                    icon="download"
                    onPress={() => openGetMore("template")}
                  />
                </View>
              </If>
            </View>
          </If>
        </View>
      </Section>

      <If when={hasEdBookFields()}>
        <Section
          title={t("settings.layout.editorialParamsTitle")}
          description={t("settings.layout.editorialParamsDesc")}
          trailing={
            <If when={!wsReadOnly() && hasEdCustomOpts()}>
              <Btn label={t("common.restoreDefault")} icon="rotateCcw" variant="ghost" onPress={resetAllEdOpts} />
            </If>
          }
        >
          <View style={{ paddingTop: SPACE[8] }}>
            <TemplateOptionsEditor
              ownerKey={`workspace-editorial:${info().root}:${edTplId()}`}
              template={edTplInfo()}
              scope="book"
              baseValues={{}}
              overrideValues={edWsOpts()}
              fonts={catalog().fonts}
              readOnly={wsReadOnly()}
              restoreTooltip={t("common.restoreTemplateDefault")}
              onChange={(key, value) =>
                apply(
                  preview.updateWorkspaceEditorialTemplate(null, false, encodeSingleOptionPatch(edTplId(), key, value)),
                  t("ctx.updateDefaultLayout"),
                )
              }
            />
          </View>
        </Section>
      </If>

      <ErrorDisplay error={err()} slot onDismiss={() => err.set(undefined)} />

      <ForkTemplateModal
        open={forkOpen()}
        sourceId={tplId()}
        sourceName={tplInfo() ? resolveLocalized(tplInfo()!.name) || tplId() : tplId()}
        existingIds={catalog().templates.map((t) => t.id)}
        onCreated={(newId) => apply(preview.updateWorkspaceTemplate(newId, false, null), t("ctx.switchDefaultTemplate"))}
        onClose={() => forkOpen.set(false)}
      />

      <InstallPresetModal
        open={presetOpen()}
        presets={catalog().presets}
        existingIds={catalog().templates.map((t) => t.id)}
        initialTargetName={!tplInfo() ? tplId() : undefined}
        onInstalled={(installedId) => apply(preview.updateWorkspaceTemplate(installedId, false, null), t("ctx.switchDefaultTemplate"))}
        onClose={() => presetOpen.set(false)}
      />
    </View>
  );
}

const EMPTY_TOOLCHAIN: ToolchainStatusJs = {
  active: null,
  overridePath: null,
  compilers: [],
  installGuide: "",
  installCommands: [],
};

function ToolchainPane() {
  const status = signal<ToolchainStatusJs>(toolchainState() ?? EMPTY_TOOLCHAIN);
  const compilers = computed(() => dedupDetectedCompilers(status().compilers, status().active));
  const draft = signal(customOverrideInputValue(status().overridePath, compilers()));
  const redetected = createTransientFlag(1400);
  const overrideApplied = createTransientFlag(1500);

  ensureToolchainLoaded();
  effect(() => {
    const next = toolchainState();
    if (!next) return;
    status.set(next);
    const deduped = dedupDetectedCompilers(next.compilers, next.active);
    draft.set(customOverrideInputValue(next.overridePath, deduped));
  });

  const initPrefs = preview.loadPrefs();
  const savedLcMirror = signal(initPrefs.libraryCheckerMirrorUrl ?? "");
  const savedLcRepo = signal(initPrefs.libraryCheckerLocalRepoPath ?? "");
  const lcMirror = signal(initPrefs.libraryCheckerMirrorUrl ?? "");
  const lcLocalRepo = signal(initPrefs.libraryCheckerLocalRepoPath ?? "");
  const lcSaved = createTransientFlag(1600);
  const lcDirty = () =>
    lcMirror().trim() !== savedLcMirror().trim() || lcLocalRepo().trim() !== savedLcRepo().trim();

  const saveLcConfig = () => {
    const mirror = lcMirror().trim();
    const repo = lcLocalRepo().trim();
    const res = preview.setLibraryCheckerConfig(mirror || null, repo || null);
    if (res.ok) {
      savedLcMirror.set(mirror);
      savedLcRepo.set(repo);
      syncPrefsCache({
        libraryCheckerMirrorUrl: mirror || null,
        libraryCheckerLocalRepoPath: repo || null,
      });
      lcSaved.trigger();
    }
  };

  const pickLcDir = async () => {
    const picked = await preview.pickFolder({
      title: t("settings.lc.localRepoLabel"),
    });
    if (!picked.cancelled && picked.path) {
      lcLocalRepo.set(picked.path);
    }
  };

  const syncFromStatus = (next: ToolchainStatusJs) => {
    status.set(next);
    toolchainState.set(next);
    syncPrefsCache({ cxxOverride: next.overridePath ?? null });
    const deduped = dedupDetectedCompilers(next.compilers, next.active);
    draft.set(customOverrideInputValue(next.overridePath, deduped));
  };

  const redetect = () => {
    syncFromStatus(refreshToolchain());
    redetected.trigger();
  };

  const applyOverride = () => {
    const normalized = normalizeCxxOverrideInput(draft());
    const next = preview.setCxxOverride(normalized);
    syncFromStatus(next);
    if (!next.error) overrideApplied.trigger();
  };

  const clearOverride = () => {
    syncFromStatus(preview.setCxxOverride(null));
  };

  const selectCompiler = (path: string) => {
    syncFromStatus(preview.setCxxOverride(path));
  };

  const invalidOverride = () => hasInvalidCxxOverride(status());
  const currentCustomVal = () => customOverrideInputValue(status().overridePath, compilers());
  const dirtyDraft = () => (normalizeCxxOverrideInput(draft()) ?? "") !== currentCustomVal();

  return (
    <View testID="settings-toolchain-pane" style={{ gap: SPACE[32] }}>
      <Section
        title={t("settings.toolchain.title")}
        description={t("settings.toolchain.desc")}
        trailing={
          <Btn
            testID="toolchain-redetect-btn"
            label={redetected.active() ? t("settings.toolchain.refreshed") : t("settings.toolchain.redetect")}
            icon={redetected.active() ? "check" : "refreshCw"}
            style={{ minWidth: 96 }}
            onPress={redetect}
          />
        }
      >
        <If
          when={compilers().length > 0}
          else={
            <SectionRow first>
              <View style={{ gap: SPACE[2] }}>
                <Text testID="toolchain-not-found" style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {t("settings.toolchain.notFound")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                  {t("settings.toolchain.noDetected")}
                </Text>
              </View>
            </SectionRow>
          }
        >
          <Each of={compilers()} key={(c) => c.path}>
            {(compiler, idx) => {
              const isActive = () => status().active?.path === compiler().path;
              return (
                <SectionRow
                  first={idx() === 0}
                  trailing={
                    isActive() ? (
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                        <Icon name="check" size="sm" tone="secondary-foreground" />
                        <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                          {t("settings.toolchain.active")}
                        </Text>
                        <If when={Boolean(status().overridePath) && idx() > 0}>
                          <Btn label={t("settings.toolchain.clearOverride")} variant="ghost" onPress={clearOverride} />
                        </If>
                      </View>
                    ) : (
                      <Btn
                        testID={`toolchain-use-${compiler().name}`}
                        label={t("settings.toolchain.useCompiler")}
                        onPress={() => selectCompiler(compiler().path)}
                      />
                    )
                  }
                >
                  <View style={{ minWidth: 0, gap: SPACE[2] }}>
                    <Text
                      testID={isActive() ? "toolchain-active-name" : undefined}
                      style={{ fontSize: FONT_SIZE.strong, fontWeight: isActive() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular }}
                      class="text-foreground"
                    >
                      {compiler().name}
                    </Text>
                    <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                      {compiler().version}
                    </Text>
                    <TruncText
                      tooltip={tip(compiler().path)}
                      style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                      class="text-muted-foreground"
                    >
                      {middleTruncatePath(compiler().path, 42)}
                    </TruncText>
                  </View>
                </SectionRow>
              );
            }}
          </Each>
        </If>

        <SectionRow>
          <View style={{ gap: SPACE[8] }}>
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.toolchain.customPathLabel")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
                {t("settings.toolchain.overrideDesc")}
              </Text>
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <Input
                testID="toolchain-override-input"
                value={draft()}
                placeholder={t("settings.toolchain.overridePlaceholder")}
                autoCapitalize="none"
                autoCorrect={false}
                onChange={(e) => draft.set(e.value)}
                onSubmit={applyOverride}
                class="flex-1 h-8 px-2.5 rounded-md border border-border bg-card text-[13px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors"
                style={{ fontFamily: MONO }}
              />
              <Btn
                testID="toolchain-override-save"
                label={overrideApplied.active() ? t("settings.toolchain.applied") : t("settings.toolchain.saveOverride")}
                icon={overrideApplied.active() ? "check" : undefined}
                variant={dirtyDraft() && !overrideApplied.active() ? "primary" : "outline"}
                disabled={!dirtyDraft() && !overrideApplied.active()}
                style={{ minWidth: 72 }}
                onPress={applyOverride}
              />
              <If when={Boolean(currentCustomVal())}>
                <Btn testID="toolchain-override-clear" label={t("settings.toolchain.clearOverride")} onPress={clearOverride} />
              </If>
            </View>
            <If when={Boolean(status().error) || invalidOverride()}>
              <Text testID="toolchain-override-invalid" style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-destructive">
                {status().error ?? t("settings.toolchain.overrideInvalid", { path: status().overridePath ?? "" })}
              </Text>
            </If>
          </View>
        </SectionRow>
      </Section>

      <If when={!status().active}>
        <Section title={t("settings.toolchain.installTitle")} description={t("settings.toolchain.installDesc")}>
          <Each of={status().installCommands} key={(c) => c.label}>
            {(c, idx) => (
              <SectionRow first={idx() === 0}>
                <View style={{ gap: SPACE[6] }}>
                  <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                    {c().label}
                  </Text>
                  <CopyableCommand command={c().command} />
                </View>
              </SectionRow>
            )}
          </Each>
        </Section>
      </If>

      <View style={{ gap: SPACE[8] }}>
        <View
          testID="toolchain-advanced-toggle"
          onPress={() => toolchainAdvancedOpen.set(!toolchainAdvancedOpen())}
          class={FOCUS_RING}
          style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], alignSelf: "flex-start", borderRadius: RADIUS.xs }}
        >
          <Icon name={toolchainAdvancedOpen() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
          <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground hover:text-foreground">
            {t("settings.toolchain.advanced")}
          </Text>
        </View>
        <Collapsible open={toolchainAdvancedOpen()}>
          <View testID="toolchain-advanced" style={{ gap: SPACE[12] }}>
            <Section separated title={t("settings.lc.title")} description={t("settings.lc.desc")}>
              <SectionRow first>
                <View style={{ gap: SPACE[6] }}>
                  <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.lc.mirrorLabel")}
                  </Text>
                  <Input
                    testID="lc-mirror-input"
                    value={lcMirror()}
                    placeholder={t("settings.lc.mirrorPlaceholder")}
                    onChange={(e) => lcMirror.set(e.value)}
                    class="bg-muted border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                    style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                  />
                </View>
              </SectionRow>
              <SectionRow>
                <View style={{ gap: SPACE[6] }}>
                  <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.lc.localRepoLabel")}
                  </Text>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                    <Input
                      testID="lc-repo-input"
                      value={lcLocalRepo()}
                      placeholder={t("settings.lc.localRepoPlaceholder")}
                      onChange={(e) => lcLocalRepo.set(e.value)}
                      class="bg-muted border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                      style={{ flex: 1, height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                    />
                    <Btn variant="outline" icon="folderOpen" label={t("settings.lc.pickDir")} onPress={() => void pickLcDir()} />
                  </View>
                </View>
              </SectionRow>
              <SectionRow>
                <View style={{ flexDirection: "row", justifyContent: "flex-end" }}>
                  <Btn
                    testID="lc-save-btn"
                    variant={lcDirty() && !lcSaved.active() ? "primary" : "outline"}
                    icon={lcSaved.active() ? "check" : undefined}
                    label={lcSaved.active() ? t("settings.toolchain.applied") : t("settings.toolchain.saveOverride")}
                    disabled={!lcDirty() && !lcSaved.active()}
                    onPress={saveLcConfig}
                    style={{ minWidth: 78 }}
                  />
                </View>
              </SectionRow>
            </Section>

            <View style={{ paddingLeft: SPACE[16], gap: SPACE[6] }}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
                {t("settings.toolchain.advancedPath")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
                {t("settings.toolchain.advancedEnv")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
                {t("settings.toolchain.advancedFlags")}
              </Text>
              <If when={Boolean(status().envOverride)}>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body, fontFamily: MONO }} class="text-secondary-foreground">
                  {t("settings.toolchain.envNotice", { path: status().envOverride ?? "" })}
                </Text>
              </If>
            </View>
          </View>
        </Collapsible>
      </View>
    </View>
  );
}

/** A shell command in a code block with a copy button (Settings → Toolchain). */
function CopyableCommand(props: { command: string }) {
  const copied = createTransientFlag(1200);
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        paddingLeft: SPACE[12],
        paddingRight: SPACE[4],
        paddingTop: SPACE[6],
        paddingBottom: SPACE[6],
        borderRadius: RADIUS.sm,
      }}
      class="bg-muted"
    >
      <Text style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.strong, fontFamily: MONO }} class="text-foreground">
        {props.command}
      </Text>
      <IconBtn
        icon={copied.active() ? "check" : "copy"}
        size="sm"
        tone="secondary-foreground"
        tooltip={tip(copied.active() ? t("common.copied") : t("settings.toolchain.copyCommand"))}
        onPress={() => {
          void Clipboard.writeText(props.command).then(() => copied.trigger());
        }}
      />
    </View>
  );
}

function formatSyncTime(iso?: string | null): string {
  if (!iso) return t("settings.plugins.neverSynced");
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function AccountsPane() {
  const initial = cachedPluginsOverview() ?? refreshPluginsOverview(false);
  if (globalLastSyncedAt() === null && initial.lastSyncedAt) {
    setGlobalLastSyncedAt(initial.lastSyncedAt);
  }
  const overview = signal<PluginsOverviewJs>(initial);
  const syncing = signal(false);
  const pendingTrustPlugin = signal<ExtendedPluginSummary | undefined>(undefined);
  const pendingUninstall = signal<ExtendedPluginSummary | undefined>(undefined);

  const syncOverviewFromStore = (reload = false) => {
    const next = refreshPluginsOverview(reload);
    overview.set(next);
    setGlobalLastSyncedAt(next.lastSyncedAt ?? null);
    if (reload) notifyPluginsChanged();
  };

  let lastPluginsRev = pluginsRevision();
  effect(() => {
    const rev = pluginsRevision();
    if (rev === lastPluginsRev) return;
    lastPluginsRev = rev;
    const next = cachedPluginsOverview() ?? refreshPluginsOverview(false);
    overview.set(next);
    setGlobalLastSyncedAt(next.lastSyncedAt ?? null);
  });

  const ojPlugins = computed(() =>
    overview().plugins.filter((p) => p.capabilities.includes("oj_source")) as ExtendedPluginSummary[],
  );

  const hasConfiguredAccount = computed(() =>
    ojPlugins().some((p) => p.enabled && (p.handle ?? "").trim().length > 0),
  );

  const effectiveLastSyncedAt = () => globalLastSyncedAt() ?? overview().lastSyncedAt ?? null;

  const runManualSync = async (full = false) => {
    if (syncing() || !hasConfiguredAccount()) return;
    syncing.set(true);
    showToast({
      tone: "info",
      text: full ? t("settings.plugins.fullSyncingToast") : t("settings.plugins.syncingToast"),
      durationMs: 60000,
    });
    try {
      const report = await syncOjWithWebSession(null, full);
      syncOverviewFromStore(false);
      refresh();
      if (!report.ok && report.error) {
        showToast({ tone: "issues", text: report.error });
        return;
      }
      presentSyncReportToast(
        report.platforms ?? [],
        ojPlugins(),
        () => syncOverviewFromStore(false),
      );
    } catch (err) {
      showToast({
        tone: "issues",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      syncing.set(false);
    }
  };

  const toggleAutoSync = (enabled: boolean) => {
    const res = preview.setAutoSyncOnStartup(enabled);
    if (res.ok) {
      syncOverviewFromStore(false);
    } else if (res.error) {
      showToast({ tone: "issues", text: res.error });
    }
  };

  const confirmTrustPlugin = () => {
    const plugin = pendingTrustPlugin();
    if (!plugin) return;
    const res = preview.trustPlugin(plugin.id);
    pendingTrustPlugin.set(undefined);
    syncOverviewFromStore(false);
    notifyPluginsChanged([plugin.id]);
    if (res.ok) {
      showToast({
        tone: "success",
        text: zhEn(`已信任并启用「${plugin.name}」`, `Trusted and enabled "${plugin.name}"`),
      });
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const cancelTrustPlugin = () => {
    if (!pendingTrustPlugin()) return;
    pendingTrustPlugin.set(undefined);
    showToast({
      tone: "info",
      text: zhEn("插件已安装，待确认信任后可用", "Plugin installed; awaiting trust confirmation"),
    });
  };

  const executeUninstall = (plugin: ExtendedPluginSummary) => {
    const res = preview.uninstallPlugin(plugin.id);
    if (res.ok) {
      if (plugin.isLinked) {
        showToast({
          tone: "info",
          text: zhEn(`已取消开发链接「${plugin.name}」`, `Unlinked "${plugin.name}"`),
        });
      } else if (isOverridesBuiltin(plugin)) {
        showToast({
          tone: "success",
          text: zhEn(`已恢复内置版本「${plugin.name}」`, `Restored built-in "${plugin.name}"`),
        });
      } else {
        showToast({
          tone: "info",
          text: zhEn(`已卸载「${plugin.name}」`, `Uninstalled "${plugin.name}"`),
        });
      }
      syncOverviewFromStore(true);
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const syncMoreEntries = (): MenuEntry[] => [
    {
      id: "fullSync",
      label: t("settings.plugins.fullResync"),
      icon: "refreshCw",
      disabled: syncing() || !hasConfiguredAccount(),
    },
  ];

  return (
    <View testID="settings-accounts-pane" style={{ gap: SPACE[32] }}>
      <Section title={t("settings.plugins.ojAccountsSection")}>
        <OjAccountsCard
          mode="settings"
          plugins={ojPlugins()}
          onReload={() => syncOverviewFromStore(false)}
          onRequestTrust={(p) => pendingTrustPlugin.set(p)}
          onUnlinkOrRevert={executeUninstall}
          onRequestUninstall={(p) => pendingUninstall.set(p)}
        >
          {/* Chapter divider between OJ account rows and sync controls */}
          <View class="border-t border-border" style={{ paddingTop: SPACE[20], gap: SPACE[16] }}>
          {/* Sync trigger & status row */}
          <SectionRow
            trailing={
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Btn
                  testID="plugins-sync-now"
                  label={t("settings.plugins.syncNow")}
                  variant="outline"
                  size="sm"
                  icon="refreshCw"
                  disabled={syncing() || !hasConfiguredAccount()}
                  tooltip={!hasConfiguredAccount() ? tip(t("settings.plugins.fillAccountFirst")) : undefined}
                  onPress={() => void runManualSync(false)}
                />
                <AppMenu
                  align="end"
                  entries={syncMoreEntries()}
                  onSelect={(id) => {
                    if (id === "fullSync") void runManualSync(true);
                  }}
                  trigger={<MoreTrigger testID="plugins-sync-more" />}
                />
              </View>
            }
          >
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.plugins.syncNowLabel")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                {hasConfiguredAccount()
                  ? t("settings.plugins.lastSyncedAt", { time: formatSyncTime(effectiveLastSyncedAt()) })
                  : t("settings.plugins.fillAccountFirst")}
              </Text>
            </View>
          </SectionRow>

          {/* Auto-sync toggle */}
          <SectionRow
            trailing={
              <Switch
                checked={overview().autoSyncOnStartup}
                onChange={(e) => toggleAutoSync(e.checked)}
                trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
              />
            }
          >
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.plugins.autoSyncLabel")}
            </Text>
          </SectionRow>
          </View>
        </OjAccountsCard>
      </Section>

      <PluginTrustModal
        plugin={pendingTrustPlugin()}
        onConfirm={confirmTrustPlugin}
        onCancel={cancelTrustPlugin}
      />

      <Modal
        open={pendingUninstall() !== undefined}
        onClose={() => pendingUninstall.set(undefined)}
        width={420}
        testID="plugin-uninstall-modal"
      >
        <If when={pendingUninstall()}>
          {(plugin) => (
            <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
              <DialogHeader
                icon="trash"
                tone="destructive"
                title={zhEn(`卸载「${plugin().name}」？`, `Uninstall "${plugin().name}"?`)}
                description={zhEn(
                  "将从本地扩展目录中移除此 OJ 插件。你随时可以通过「添加 OJ…」重新安装。",
                  "This removes the OJ plugin from your local directory. You can reinstall it anytime via Add OJ.",
                )}
              />
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
                <Btn
                  testID="plugin-uninstall-cancel"
                  label={zhEn("取消", "Cancel")}
                  variant="outline"
                  onPress={() => pendingUninstall.set(undefined)}
                />
                <Btn
                  testID="plugin-uninstall-confirm"
                  label={zhEn("卸载", "Uninstall")}
                  variant="danger"
                  onPress={() => {
                    const target = plugin();
                    pendingUninstall.set(undefined);
                    executeUninstall(target);
                  }}
                />
              </View>
            </View>
          )}
        </If>
      </Modal>
    </View>
  );
}

export function AppearancePane(props: {
  onSelectPreset?: (id: ThemePresetId) => { ok: boolean; code?: string | null; error?: string | null };
} = {}) {
  const presetError = signal<UiError | undefined>(undefined);
  const appearanceItems = computed(() =>
    APPEARANCE_OPTIONS.map((o) => ({ value: o.value, label: t(o.labelKey) })),
  );
  const languageItems = computed(() =>
    LANGUAGE_OPTIONS.map((o) => ({ value: o.value, label: o.label() })),
  );

  const handleSelectPreset = (id: ThemePresetId) => {
    const res = (props.onSelectPreset ?? selectThemePreset)(id);
    presetError.set(res.ok ? undefined : errorOf(res, t("settings.appearance.colorPreset")));
  };

  return (
    <View style={{ gap: SPACE[16] }}>
      <SectionRow
        first
        trailing={
          <Segmented
            items={appearanceItems()}
            value={appearanceMode()}
            onChange={(mode) => updateAppearanceMode(mode)}
            itemWidth={76}
          />
        }
      >
        <View style={{ gap: SPACE[2] }}>
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("settings.appearance.themeMode")}
          </Text>
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
            {t("settings.appearance.themeModeDesc")}
          </Text>
        </View>
      </SectionRow>
      <SectionRow
        trailing={
          <Segmented
            items={languageItems()}
            value={languagePref()}
            onChange={(pref) => updateLanguagePref(pref)}
            itemWidth={76}
          />
        }
      >
        <View style={{ gap: SPACE[2] }}>
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("settings.appearance.language")}
          </Text>
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
            {t("settings.appearance.languageDesc")}
          </Text>
        </View>
      </SectionRow>
      <View style={{ gap: SPACE[12], paddingTop: SPACE[2], paddingBottom: SPACE[2] }}>
        <View style={{ gap: SPACE[2] }}>
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("settings.appearance.colorPreset")}
          </Text>
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
            {t("settings.appearance.colorPresetDesc")}
          </Text>
        </View>
        <View
          testID="theme-preset-grid"
          role="radiogroup"
          accessibilityLabel={t("settings.appearance.colorPreset")}
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
            gap: SPACE[8],
          }}
        >
          <Each of={THEME_PRESETS} key={(p) => p.id}>
            {(preset) => {
              const selected = () => activeThemePreset() === preset().id;
              const label = () => t(preset().nameKey as MessageKey);
              return (
                <View
                  testID={`theme-preset-${preset().id}`}
                  role="radio"
                  accessibilityLabel={label()}
                  accessibilityState={{ checked: selected(), pressed: selected() }}
                  onPress={() => handleSelectPreset(preset().id)}
                  class={`${selected() ? "bg-accent border-ring" : "bg-muted/45 border-border/70 hover:bg-muted"} ${FOCUS_RING}`}
                  style={{
                    height: ROW.list,
                    borderWidth: 1,
                    borderRadius: RADIUS.md,
                    paddingLeft: SPACE[12],
                    paddingRight: SPACE[12],
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[8],
                    ...colorTransition(),
                  }}
                >
                  <View
                    style={{
                      width: PRESET_SWATCH_SIZE,
                      height: PRESET_SWATCH_SIZE,
                      borderRadius: RADIUS.full,
                      borderWidth: 1,
                      overflow: "hidden",
                      flexDirection: "row",
                      flexShrink: 0,
                    }}
                    class="border-border"
                  >
                    <View style={{ flex: 1, height: "100%", backgroundColor: preset().swatchBg }} />
                    <View style={{ flex: 1, height: "100%", backgroundColor: preset().swatchAccent }} />
                  </View>
                  <TruncText
                    style={{
                      flex: 1,
                      minWidth: 0,
                      numberOfLines: 1,
                      textOverflow: "ellipsis",
                      fontSize: FONT_SIZE.body,
                      lineHeight: LINE_HEIGHT.body,
                    }}
                    class={selected() ? "text-foreground" : "text-secondary-foreground"}
                  >
                    {label()}
                  </TruncText>
                  <View
                    style={{
                      width: ICON_SIZE.sm,
                      height: ICON_SIZE.sm,
                      alignItems: "center",
                      justifyContent: "center",
                      flexShrink: 0,
                    }}
                  >
                    <If when={selected()}>
                      <Icon name="check" size="sm" color={token("ring")} />
                    </If>
                  </View>
                </View>
              );
            }}
          </Each>
        </View>
        <If when={presetError()}>
          <ErrorDisplay error={presetError()} onDismiss={() => presetError.set(undefined)} />
        </If>
      </View>
      <SectionRow
        trailing={
          <Btn
            label={t("settings.appearance.openThemeFile")}
            icon="palette"
            onPress={() => void preview.openThemeFile()}
            testID="open-theme-file"
          />
        }
      >
        <View style={{ gap: SPACE[2] }}>
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("settings.appearance.themeCustom")}
          </Text>
          <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[8] }}>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.appearance.themeCustomDesc")}
            </Text>
            <If when={hasCustomColorOverrides()}>
              <Text
                testID="theme-custom-overrides-active"
                style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                class="text-ring"
              >
                {t("settings.appearance.customOverridesActive")}
              </Text>
            </If>
          </View>
        </View>
      </SectionRow>
    </View>
  );
}

/** Settings → 编辑器 (P-5): font size, line height ratio, ligatures, Vim mode. */
function EditorPane() {
  const isDefaultTypography = () =>
    editorFontSize() === DEFAULT_EDITOR_FONT_SIZE &&
    editorLineHeight() === DEFAULT_EDITOR_LINE_HEIGHT &&
    editorLigatures() === DEFAULT_EDITOR_LIGATURES;

  const decFontSize = () => updateEditorFontSize(Math.max(MIN_FONT_SIZE, editorFontSize() - FONT_SIZE_STEP));
  const incFontSize = () => updateEditorFontSize(Math.min(MAX_FONT_SIZE, editorFontSize() + FONT_SIZE_STEP));
  const decLineHeight = () => updateEditorLineHeight(Math.max(MIN_LINE_HEIGHT, Number((editorLineHeight() - LINE_HEIGHT_STEP).toFixed(2))));
  const incLineHeight = () => updateEditorLineHeight(Math.min(MAX_LINE_HEIGHT, Number((editorLineHeight() + LINE_HEIGHT_STEP).toFixed(2))));

  return (
    <View style={{ gap: SPACE[16] }}>
      <View style={{ gap: SPACE[16] }}>
        <SectionRow
          first
          trailing={
            <Stepper
              testIDPrefix="editor-font-size"
              valueLabel={`${editorFontSize().toFixed(1).replace(/\.0$/, "")}px`}
              canDec={editorFontSize() > MIN_FONT_SIZE}
              canInc={editorFontSize() < MAX_FONT_SIZE}
              onDec={decFontSize}
              onInc={incFontSize}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.fontSize")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.editor.fontSizeDesc")}
            </Text>
          </View>
        </SectionRow>

        <SectionRow
          trailing={
            <Stepper
              testIDPrefix="editor-line-height"
              valueLabel={editorLineHeight().toFixed(2)}
              canDec={editorLineHeight() > MIN_LINE_HEIGHT}
              canInc={editorLineHeight() < MAX_LINE_HEIGHT}
              onDec={decLineHeight}
              onInc={incLineHeight}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.lineHeight")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.editor.lineHeightDesc")}
            </Text>
          </View>
        </SectionRow>

        <SectionRow
          trailing={
            <Switch
              testID="editor-ligatures"
              checked={editorLigatures()}
              onChange={(e) => updateEditorLigatures(e.checked)}
              trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
              thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.ligatures")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.editor.ligaturesDesc")}
            </Text>
          </View>
        </SectionRow>

        <SectionRow
          trailing={
            <Switch
              testID="editor-vim-mode"
              checked={editorVimMode()}
              onChange={(e) => updateEditorVimMode(e.checked)}
              trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
              thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.vimMode")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.editor.vimModeDesc")}
            </Text>
          </View>
        </SectionRow>
      </View>
      <If when={!isDefaultTypography()}>
        <View style={{ flexDirection: "row", justifyContent: "flex-end" }}>
          <Btn label={t("common.restoreDefault")} icon="rotateCcw" variant="ghost" onPress={resetEditorTypography} />
        </View>
      </If>
    </View>
  );
}

export function AboutPane() {
  const about = readAboutInfo();
  const devShell = isDevShell();
  const copiedDiag = signal(false);
  const checkingUpdate = signal(false);

  let diagTimer: number | undefined;
  cleanup(() => clearTimeout(diagTimer));

  const copyDiagnostics = () => {
    void Clipboard.writeText(formatDiagnostics(about)).then(() => {
      copiedDiag.set(true);
      clearTimeout(diagTimer);
      diagTimer = setTimeout(() => copiedDiag.set(false), 1800);
    });
  };

  const handleCheckUpdate = async () => {
    if (devShell || checkingUpdate()) return;
    checkingUpdate.set(true);
    try {
      await promptForUpdate({ quiet: false, locale: locale() });
    } finally {
      checkingUpdate.set(false);
    }
  };

  return (
    <View style={{ gap: SPACE[32] }}>
      {/* Centered brand mark, wordmark, and version subtitle */}
      <View style={{ alignItems: "center", paddingTop: SPACE[12], paddingBottom: SPACE[4], gap: SPACE[12] }}>
        <BrandIcon testID="about-brand-icon" size={88} replayOnPress />
        <View style={{ alignItems: "center", gap: SPACE[4] }}>
          <View style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[6] }}>
            <Text style={{ fontSize: FONT_SIZE.display, lineHeight: LINE_HEIGHT.display, fontWeight: FONT_WEIGHT.semibold, letterSpacing: -0.35 }} class="text-foreground">
              XCPC
            </Text>
            <Text style={{ fontSize: FONT_SIZE.display, lineHeight: LINE_HEIGHT.display, fontWeight: FONT_WEIGHT.regular, letterSpacing: -0.25 }} class="text-secondary-foreground">
              Workstation
            </Text>
          </View>
          <Text
            testID="about-version"
            style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }}
            class="text-muted-foreground"
          >
            {formatAppVersion(about)}
          </Text>
        </View>
      </View>

      {/* Software update, first-launch replay, and diagnostics */}
      <View style={{ gap: SPACE[16] }}>
        <SectionRow
          first
          trailing={
            devShell ? undefined : (
              <Btn
                testID="check-update-btn"
                label={checkingUpdate() ? t("settings.about.checking") : t("settings.about.checkNow")}
                disabled={checkingUpdate()}
                onPress={() => void handleCheckUpdate()}
              />
            )
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.checkUpdate")}
            </Text>
            <If when={devShell}>
              <Text
                testID="update-summary"
                style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                class="text-secondary-foreground"
              >
                {t("update.devBuild")}
              </Text>
            </If>
          </View>
        </SectionRow>

        <SectionRow
          trailing={
            <Btn
              testID="replay-brand-btn"
              label={t("settings.about.play")}
              onPress={() => brandReplayOpen.set(true)}
            />
          }
        >
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("settings.about.replayIntro")}
          </Text>
        </SectionRow>

        <SectionRow
          trailing={
            <Btn
              testID="about-copy-diagnostics"
              label={copiedDiag() ? t("common.copied") : t("settings.about.copyDiagnostics")}
              icon={copiedDiag() ? "check" : "copy"}
              onPress={copyDiagnostics}
              style={{ minWidth: 124 }}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.diagnostics")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.about.diagnosticsDesc")}
            </Text>
          </View>
        </SectionRow>
      </View>

      {/* Credits & licenses */}
      <Section separated title={t("settings.about.creditsTitle")}>
        <SectionRow first>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.openSource")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
              olymp.sty (GassaFM/olymp.sty), fuzzy-cnoi-statement (Wallbreaker5th), Typst, NSH, MiTeX, CeTZ (LGPL-3.0), oxifmt, Pinit, Mannot, Tiptoe
            </Text>
          </View>
        </SectionRow>
        <SectionRow>
          <View style={{ gap: SPACE[6] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.fontLicense")}
            </Text>
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                Inter (SIL Open Font License, OFL)
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                Latin Modern (GUST Font License)
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                JetBrains Mono — UI &amp; Typesetting (SIL Open Font License, OFL)
              </Text>
            </View>
          </View>
        </SectionRow>
        <SectionRow>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.license")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
              Apache-2.0 License
            </Text>
          </View>
        </SectionRow>
      </Section>

      {/* Quiet dedication footer */}
      <View style={{ alignItems: "center", paddingTop: SPACE[4], paddingBottom: SPACE[12] }}>
        <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
          {t("settings.about.dedication")}
        </Text>
      </View>
    </View>
  );
}

export function SettingsView(props: { active?: boolean } = {}) {
  const isActive = () => props.active ?? true;
  const active = () => settingsSection();
  const activeIndex = () => Math.max(0, NAV_ITEMS.findIndex((it) => it.id === active()));
  const activeNavItem = () => NAV_ITEMS[activeIndex()] ?? NAV_ITEMS[0];

  return (
    <View style={{ flex: 1, flexDirection: "row" }} class="bg-card">
      {/* Left section rail (no redundant "设置" header per D-6 & D-8) */}
      {/* token-exempt: the settings section rail is a fixed narrow nav list, not a collapsible Sidebar */}
      <View
        style={{
          width: 196,
          borderRightWidth: 1,
          flexDirection: "column",
          flexShrink: 0,
        }}
        class="border-border bg-card"
      >
        <View style={{ flex: 1, paddingTop: SPACE[12], paddingLeft: SPACE[8], paddingRight: SPACE[8], paddingBottom: SPACE[8] }}>
          <View style={{ gap: NAV_ITEM_GAP }}>
            <View
              class="bg-accent"
              style={{
                position: "absolute",
                left: 0,
                right: 0,
                top: 0,
                height: NAV_ITEM_HEIGHT,
                borderRadius: RADIUS.sm,
                transform: `translateY(${activeIndex() * (NAV_ITEM_HEIGHT + NAV_ITEM_GAP)}px)`,
                ...indicatorTransition(),
              }}
            />
            <Each of={NAV_ITEMS} key={(it) => it.id}>
              {(item) => {
                const selected = () => active() === item().id;
                return (
                  <View
                    testID={`settings-nav-${item().id}`}
                    onPress={() => settingsSection.set(item().id)}
                    class={selected() ? FOCUS_RING : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      height: NAV_ITEM_HEIGHT,
                      paddingLeft: SPACE[12],
                      paddingRight: SPACE[12],
                      borderRadius: RADIUS.sm,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[8],
                      ...colorTransition(),
                    }}
                  >
                    <Icon
                      name={item().icon}
                      size="md"
                      tone={selected() ? "foreground" : "muted-foreground"}
                    />
                    <Text
                      style={{
                        fontSize: FONT_SIZE.body,
                        lineHeight: LINE_HEIGHT.body,
                        fontWeight: selected() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                      }}
                      class={selected() ? "text-foreground" : "text-secondary-foreground"}
                    >
                      {t(item().labelKey)}
                    </Text>
                  </View>
                );
              }}
            </Each>
          </View>
        </View>
      </View>

      {/* Right detail pane: full-width Scroll (scrollbar flush right) with centered 680px reading column */}
      <View style={{ flex: 1, minWidth: 0, flexDirection: "column" }} class="bg-card">
        <DetailHeader bordered title={t(activeNavItem().labelKey)} />
        <Scroll smoothWheel style={{ flex: 1 }} contentStyle={{ alignItems: "center" }}>
          <View
            style={{
              width: "100%",
              maxWidth: 680 + GUTTER * 2,
              paddingTop: SPACE[24],
              paddingBottom: SPACE[32],
              paddingLeft: GUTTER,
              paddingRight: GUTTER,
            }}
          >
            <If when={active() === "workspace"}>
              <WorkspacePane active={isActive()} />
            </If>
            <If when={active() === "layout"}>
              <LayoutPane active={isActive()} />
            </If>
            <If when={active() === "toolchain"}>
              <ToolchainPane />
            </If>
            <If when={active() === "accounts"}>
              <AccountsPane />
            </If>
            <If when={active() === "extensions"}>
              <ExtensionsPane />
            </If>
            <If when={active() === "appearance"}>
              <AppearancePane />
            </If>
            <If when={active() === "editor"}>
              <EditorPane />
            </If>
            <If when={active() === "shortcuts"}>
              <ShortcutsList />
            </If>
            <If when={active() === "about"}>
              <AboutPane />
            </If>
          </View>
        </Scroll>
      </View>
    </View>
  );
}
