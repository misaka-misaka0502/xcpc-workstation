//! Phase 8 domain model: Personal training progression — algorithm skill tree
//! DAGs, 5-level mastery derivation, declarative milestone achievements, and
//! unified TOML configuration (`training/progression.toml`, `training/skill-states.toml`,
//! and declarative `training_pack` plugins).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::LocalizedText;

/// Built-in default XCPC 110-node skill tree preset identifier.
pub const BUILTIN_DEFAULT_PRESET_ID: &str = "builtin:xcpc-default";

/// Built-in default SFOI Luogu problem sheet identifier (CC BY-SA 4.0 + SATA).
pub const BUILTIN_SFOI_SHEET_ID: &str = "builtin:sfoi-luogu";

/// Workspace-relative path of the optional progression customization file.
pub const PROGRESSION_CONFIG_REL_PATH: &str = "training/progression.toml";

/// Workspace-relative path of the optional manual skill node state override file.
pub const SKILL_STATES_REL_PATH: &str = "training/skill-states.toml";

/// Workspace-relative directory for custom workspace problem sheets (`training/sheets/*.toml`).
pub const SHEETS_REL_DIR: &str = "training/sheets";

/// Maximum number of skill domains allowed in a single skill tree (Spec §5.1).
pub const MAX_SKILL_TREE_DOMAINS: usize = 16;

/// Maximum number of skill nodes allowed in a single skill tree (Spec §5.1).
pub const MAX_SKILL_TREE_NODES: usize = 256;

/// Maximum number of achievements allowed in a single pack or resolved set (Spec §5.1).
pub const MAX_ACHIEVEMENTS: usize = 128;

/// Maximum number of sections allowed in a single problem sheet (Phase 8C §2.3).
pub const MAX_SHEET_SECTIONS: usize = 256;

/// Maximum total number of items allowed in a single problem sheet (Phase 8C §2.3).
pub const MAX_SHEET_ITEMS: usize = 2_000;

/// Default proficiency threshold for [`MasteryLevel::Familiar`] (0–100 scale).
pub const DEFAULT_FAMILIAR_PROFICIENCY: u8 = 50;

/// Default proficiency threshold for [`MasteryLevel::Proficient`] (0–100 scale).
pub const DEFAULT_PROFICIENT_PROFICIENCY: u8 = 85;

/// Maximum total byte size for a declarative `training_pack` plugin (Spec §5.1: 2 MiB).
pub const MAX_TRAINING_PACK_BYTES: usize = 2 * 1024 * 1024;

/// Allowed linear icon identifiers for achievements (host icon whitelist, Spec §4.2).
pub const ACHIEVEMENT_ICON_WHITELIST: &[&str] = &[
    "activity",
    "award",
    "book-open",
    "calendar",
    "check-circle",
    "clock",
    "code",
    "compass",
    "cpu",
    "crown",
    "flag",
    "flame",
    "gem",
    "git-branch",
    "globe",
    "hexagon",
    "layers",
    "map",
    "medal",
    "moon",
    "mountain",
    "pen-tool",
    "rocket",
    "rotate-ccw",
    "shield",
    "shield-check",
    "sparkles",
    "star",
    "swords",
    "target",
    "terminal",
    "trending-up",
    "trophy",
    "zap",
];

/// Returns `true` if `icon` is in the host linear icon whitelist.
pub fn is_valid_achievement_icon(icon: &str) -> bool {
    ACHIEVEMENT_ICON_WHITELIST.contains(&icon.trim())
}

/// Normalizes a tag for skill-tree and achievement matching (Spec §3.2):
/// trim, lowercase, replace whitespace and `_` with `-`, collapse consecutive `-`.
pub fn normalize_progression_tag(raw: &str) -> String {
    let trimmed = raw.trim().to_lowercase();
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_dash = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() || ch == '_' || ch == '-' {
            if !out.is_empty() && !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        } else {
            out.push(ch);
            prev_dash = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

// ---- Validation Error ------------------------------------------------------------------

/// Structured validation error for skill trees, achievements, and progression configs.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProgressionValidationError {
    #[error("skill tree has {count} domains (maximum is {max})")]
    TooManyDomains { count: usize, max: usize },
    #[error("skill tree has {count} nodes (maximum is {max})")]
    TooManyNodes { count: usize, max: usize },
    #[error("achievement list has {count} entries (maximum is {max})")]
    TooManyAchievements { count: usize, max: usize },
    #[error("{kind} has an empty id")]
    EmptyId { kind: &'static str },
    #[error("duplicate {kind} id {id:?}")]
    DuplicateId { kind: &'static str, id: String },
    #[error("skill node {node_id:?} references unknown domain {domain:?}")]
    UnknownDomain { node_id: String, domain: String },
    #[error("skill node {node_id:?} references unknown prerequisite {prereq:?}")]
    UnknownPrereq { node_id: String, prereq: String },
    #[error("skill node {node_id:?} cannot depend on itself")]
    SelfPrereq { node_id: String },
    #[error("cycle detected in skill tree prerequisites involving: {}", nodes.join(", "))]
    CycleDetected { nodes: Vec<String> },
    #[error("achievement {achievement_id:?} uses unsupported icon {icon:?}")]
    InvalidIcon {
        achievement_id: String,
        icon: String,
    },
    #[error("achievement {achievement_id:?} has invalid tiers: {message}")]
    InvalidTiers {
        achievement_id: String,
        message: String,
    },
    #[error("achievement {achievement_id:?} has invalid rule: {message}")]
    InvalidRule {
        achievement_id: String,
        message: String,
    },
    #[error("problem sheet id {id:?} is invalid (must match ^[a-z0-9][a-z0-9:_-]{{0,63}}$)")]
    InvalidSheetId { id: String },
    #[error("problem sheet {sheet_id:?} has {count} sections (maximum is {max})")]
    TooManySheetSections {
        sheet_id: String,
        count: usize,
        max: usize,
    },
    #[error("problem sheet {sheet_id:?} has {count} items (maximum is {max})")]
    TooManySheetItems {
        sheet_id: String,
        count: usize,
        max: usize,
    },
    #[error("problem sheet {sheet_id:?} section {section_id:?} item #{index}: {message}")]
    InvalidSheetItem {
        sheet_id: String,
        section_id: String,
        index: usize,
        message: String,
    },
    #[error(
        "problem sheet {sheet_id:?} has invalid URL {url:?} (only http:// and https:// are allowed)"
    )]
    InvalidSheetUrl { sheet_id: String, url: String },
}

// ---- Problem Sheet Schema (Phase 8C §2) ------------------------------------------------

/// Where a problem sheet was loaded from (3-tier priority: Builtin < Plugin < Workspace).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetSourceKind {
    #[default]
    Builtin,
    Plugin,
    Workspace,
}

/// Optional attribution and license metadata for a problem sheet (Phase 8C §2.2, §4.1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetAttribution {
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<LocalizedText>,
}

fn default_true() -> bool {
    true
}

/// One problem entry inside a problem sheet section (Phase 8C §2.2).
///
/// Must specify at least `(platform + problem_key)` or `problem_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSheetItemDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<LocalizedText>,
}

/// One topical section inside a problem sheet (Phase 8C §2.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSheetSectionDef {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<LocalizedText>,
    /// Skill tree node IDs bound to this section (primary binding direction).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skill_nodes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ProblemSheetItemDef>,
}

/// Complete declarative problem sheet definition (built-in, plugin, or workspace).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSheetDef {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<SheetAttribution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<ProblemSheetSectionDef>,
}

/// Dominant source of a skill node's 0–100 proficiency score (Phase 8C §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProficiencySource {
    #[default]
    None,
    Sheet,
    Tags,
    Snippet,
}

/// Returns `true` if `id` matches `^[a-z0-9][a-z0-9:_-]{0,63}$` (Phase 8C §2.3).
pub fn is_valid_sheet_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b':' | b'_' | b'-'))
}

/// Returns `true` if `url` uses an allowed `http://` or `https://` scheme.
pub fn is_valid_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("http://") || trimmed.starts_with("https://")
}

/// A non-fatal problem found while validating a problem sheet (shown by `xcpc plugin check`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemSheetWarning {
    /// Stable machine code: `UNKNOWN_SKILL_NODE` or `TITLE_REPEATS_KEY`.
    pub code: &'static str,
    pub message: String,
}

/// Validates a [`ProblemSheetDef`] against Phase 8C §2.3 constraints.
///
/// When `tree` is `Some`, also checks `skill_nodes` references and returns warning strings
/// for any unknown node IDs (tolerated so switching presets never breaks sheet loading).
pub fn validate_problem_sheet(
    sheet: &ProblemSheetDef,
    tree: Option<&SkillTreeDef>,
) -> Result<Vec<ProblemSheetWarning>, ProgressionValidationError> {
    if !is_valid_sheet_id(&sheet.id) {
        return Err(ProgressionValidationError::InvalidSheetId {
            id: sheet.id.clone(),
        });
    }
    if sheet.sections.len() > MAX_SHEET_SECTIONS {
        return Err(ProgressionValidationError::TooManySheetSections {
            sheet_id: sheet.id.clone(),
            count: sheet.sections.len(),
            max: MAX_SHEET_SECTIONS,
        });
    }
    if let Some(ref attr) = sheet.attribution {
        if let Some(ref u) = attr.source_url
            && !u.trim().is_empty()
            && !is_valid_http_url(u)
        {
            return Err(ProgressionValidationError::InvalidSheetUrl {
                sheet_id: sheet.id.clone(),
                url: u.clone(),
            });
        }
        if let Some(ref u) = attr.homepage_url
            && !u.trim().is_empty()
            && !is_valid_http_url(u)
        {
            return Err(ProgressionValidationError::InvalidSheetUrl {
                sheet_id: sheet.id.clone(),
                url: u.clone(),
            });
        }
    }

    let valid_nodes: Option<HashSet<&str>> =
        tree.map(|t| t.nodes.iter().map(|n| n.id.as_str()).collect());
    let mut warnings = Vec::new();
    let mut section_ids = HashSet::with_capacity(sheet.sections.len());
    let mut total_items = 0usize;

    for sec in &sheet.sections {
        if sec.id.trim().is_empty() {
            return Err(ProgressionValidationError::EmptyId {
                kind: "sheet section",
            });
        }
        if !section_ids.insert(sec.id.as_str()) {
            return Err(ProgressionValidationError::DuplicateId {
                kind: "sheet section",
                id: sec.id.clone(),
            });
        }
        if let Some(ref known) = valid_nodes {
            for nid in &sec.skill_nodes {
                if !known.contains(nid.as_str()) {
                    warnings.push(ProblemSheetWarning {
                        code: "UNKNOWN_SKILL_NODE",
                        message: format!(
                            "sheet {:?} section {:?} references unknown skill node {:?}",
                            sheet.id, sec.id, nid
                        ),
                    });
                }
            }
        }
        total_items += sec.items.len();
        if total_items > MAX_SHEET_ITEMS {
            return Err(ProgressionValidationError::TooManySheetItems {
                sheet_id: sheet.id.clone(),
                count: total_items,
                max: MAX_SHEET_ITEMS,
            });
        }
        for (idx, item) in sec.items.iter().enumerate() {
            let has_external = item
                .platform
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                && item
                    .problem_key
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            let has_local = item
                .problem_id
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty());
            if !has_external && !has_local {
                return Err(ProgressionValidationError::InvalidSheetItem {
                    sheet_id: sheet.id.clone(),
                    section_id: sec.id.clone(),
                    index: idx,
                    message: "item must specify either (platform + problem_key) or problem_id"
                        .to_owned(),
                });
            }
            if let Some(ref u) = item.url
                && !u.trim().is_empty()
                && !is_valid_http_url(u)
            {
                return Err(ProgressionValidationError::InvalidSheetUrl {
                    sheet_id: sheet.id.clone(),
                    url: u.clone(),
                });
            }
            // The UI already shows `problem_key` next to the title; a duplicated prefix
            // renders as `P1000  P1000 Title`.
            if let (Some(key), Some(title)) = (item.problem_key.as_deref(), item.title.as_deref()) {
                let key = key.trim();
                if !key.is_empty() && title.trim_start().starts_with(key) {
                    warnings.push(ProblemSheetWarning {
                        code: "TITLE_REPEATS_KEY",
                        message: format!(
                            "sheet {:?} section {:?} item {idx}: title {:?} repeats problem_key {:?}; keep only the problem name",
                            sheet.id, sec.id, title, key
                        ),
                    });
                }
            }
        }
    }

    Ok(warnings)
}

// ---- Skill Tree Schema -----------------------------------------------------------------

/// Optional per-node proficiency threshold overrides (Phase 8C §3.3, 0–100 scale).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeMasteryThresholds {
    /// Minimum proficiency (1..=100) for [`MasteryLevel::Familiar`] (default: 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub familiar_proficiency: Option<u8>,
    /// Minimum proficiency (1..=100) for [`MasteryLevel::Proficient`] (default: 85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proficient_proficiency: Option<u8>,
}

/// One algorithm domain in a skill tree (e.g. `intro`, `basic`, `ds`, `graph`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDomainDef {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<u32>,
}

/// One node in a skill tree DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillNodeDef {
    pub id: String,
    pub domain: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prereqs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Optional sheet section references (`"<sheet_id>/<section_id>"`) merged bidirectionally with `section.skill_nodes`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheet_sections: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thresholds: Option<NodeMasteryThresholds>,
}

/// Complete or overlay skill tree definition (shared by built-in presets and plugins).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillTreeDef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<SkillDomainDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<SkillNodeDef>,
    /// Additive tag aliases keyed by node ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_aliases: BTreeMap<String, Vec<String>>,
}

// ---- Achievement Schema ----------------------------------------------------------------

/// Display and progression category for a declarative achievement (Spec §4.1–4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AchievementKind {
    #[default]
    Tiered,
    Highlight,
    Hidden,
}

/// Whitelisted declarative metric primitives evaluated by Rust Core (Spec §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AchievementMetric {
    // Cumulative / counting metrics
    AcCount,
    MaxSolvedRating,
    LongestStreakDays,
    ContestCount,
    EditorialCount,
    VerifiedSnippetCount,
    SkillLitCount,
    SkillProficientCount,
    DistinctLanguages,
    DistinctPlatforms,
    MaxDailyAc,
    MaxContestRating,
    MaxRatingGain,
    LongestRatingGainStreak,
    InContestAc,
    AllDomainsLit,
    LongestCleanAcStreak,
    MaxMonthlyActiveDays,
    SheetItemsSolved,
    SheetSectionsCompleted,
    SheetsCompleted,
    // Event-matching metrics
    OneShotAc,
    ComebackAc,
    PostContestUpsolve,
    LocalHourAc,
    DomainFullyLit,
    DomainFullyProficient,
}

/// Declarative rule evaluated deterministically over full-history training data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementRule {
    pub metric: AchievementMetric,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_id: Option<String>,
    #[serde(default)]
    pub upsolved_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_ac_per_platform: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_failed_attempts: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within_days: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hour_start: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hour_end: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet_id: Option<String>,
    #[serde(default)]
    pub include_optional: bool,
}

impl AchievementRule {
    /// Creates a minimal rule for `metric` with all optional filters unset.
    pub fn new(metric: AchievementMetric) -> Self {
        Self {
            metric,
            min_rating: None,
            tags: Vec::new(),
            platform: None,
            domain_id: None,
            upsolved_only: false,
            min_ac_per_platform: None,
            min_failed_attempts: None,
            within_days: None,
            hour_start: None,
            hour_end: None,
            sheet_id: None,
            include_optional: false,
        }
    }
}

/// Declarative achievement definition (shared by built-in, plugin packs, and workspace config).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementDef {
    pub id: String,
    pub title: LocalizedText,
    #[serde(default)]
    pub description: LocalizedText,
    pub icon: String,
    #[serde(default)]
    pub kind: AchievementKind,
    #[serde(default)]
    pub hidden_hint: LocalizedText,
    /// Tier thresholds (1..=4 strictly increasing values for `tiered`; optional `[target]` for `highlight`/`hidden`, defaulting to `[1]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tiers: Vec<u64>,
    /// Visual badge tier (`1..=4`) for single-tier `highlight` / `hidden` achievements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_tier: Option<u8>,
    #[serde(default)]
    pub unit: LocalizedText,
    pub rule: AchievementRule,
}

/// Standalone achievement pack TOML file (`achievements/*.toml` in a `training_pack` plugin).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementPackDef {
    #[serde(default)]
    pub achievements: Vec<AchievementDef>,
}

// ---- Workspace Progression Config & Manual Skill States --------------------------------

/// Workspace-level `training/progression.toml` (Spec §5.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressionConfig {
    /// Base skill tree preset ID (default: `"builtin:xcpc-default"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Problem sheet IDs hidden and excluded from proficiency/recommendations/achievements.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_sheets: Vec<String>,
    /// Additive tag aliases per node ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_aliases: BTreeMap<String, Vec<String>>,
    /// Additional or overridden domains.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<SkillDomainDef>,
    /// Additional or overridden skill nodes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<SkillNodeDef>,
    /// Additional or overridden declarative achievements.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub achievements: Vec<AchievementDef>,
}

/// User-selected manual status override for a skill node (Phase 8C §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillManualStatus {
    #[default]
    Auto,
    Learning,
    Proficient,
}

impl SkillManualStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Learning => "learning",
            Self::Proficient => "proficient",
        }
    }
}

impl fmt::Display for SkillManualStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SkillManualStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "learning" => Ok(Self::Learning),
            "proficient" => Ok(Self::Proficient),
            other => Err(format!(
                "invalid skill manual status {other:?}; expected one of: auto, learning, proficient"
            )),
        }
    }
}

/// Contents of `training/skill-states.toml` (Spec §2.2).
///
/// Only non-`auto` entries are persisted; setting a node to `auto` removes its key.
/// Each manual override also records its RFC 3339 `marked_at` timestamp (older entries without
/// `marked_at` fall back to the file mtime when loaded by `xcpc-sync`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillStatesFile {
    #[serde(default)]
    pub states: BTreeMap<String, SkillManualStatus>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub marked_at: BTreeMap<String, String>,
}

impl SkillStatesFile {
    /// Returns the manual override for `node_id` (or [`SkillManualStatus::Auto`] when absent).
    pub fn get(&self, node_id: &str) -> SkillManualStatus {
        self.states
            .get(node_id)
            .copied()
            .unwrap_or(SkillManualStatus::Auto)
    }

    /// Returns the recorded RFC 3339 `marked_at` timestamp for `node_id`, if present.
    pub fn marked_at(&self, node_id: &str) -> Option<&str> {
        self.marked_at
            .get(node_id)
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Updates the manual status for `node_id`. Setting [`SkillManualStatus::Auto`] removes the key.
    pub fn set(&mut self, node_id: impl Into<String>, status: SkillManualStatus) {
        self.set_with_timestamp(node_id, status, None);
    }

    /// Updates the manual status for `node_id` along with an optional RFC 3339 `marked_at` timestamp.
    /// Setting [`SkillManualStatus::Auto`] removes both the status and timestamp entries.
    pub fn set_with_timestamp(
        &mut self,
        node_id: impl Into<String>,
        status: SkillManualStatus,
        marked_at: Option<String>,
    ) {
        let key = node_id.into();
        if status == SkillManualStatus::Auto {
            self.states.remove(&key);
            self.marked_at.remove(&key);
        } else {
            self.states.insert(key.clone(), status);
            if let Some(ts) = marked_at
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
            {
                self.marked_at.insert(key, ts);
            }
        }
    }

    /// Parses `training/skill-states.toml`, stripping any redundant `auto` entries and orphaned timestamps.
    pub fn from_toml_str(raw: &str) -> Result<Self, toml::de::Error> {
        let mut file: Self = toml::from_str(raw)?;
        file.states.retain(|_, v| *v != SkillManualStatus::Auto);
        file.marked_at
            .retain(|k, v| file.states.contains_key(k) && !v.trim().is_empty());
        Ok(file)
    }

    /// Serializes `training/skill-states.toml` with deterministic sorted keys and no `auto` entries.
    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        let mut cleaned = BTreeMap::new();
        let mut cleaned_marked_at = BTreeMap::new();
        for (k, v) in &self.states {
            if *v != SkillManualStatus::Auto {
                cleaned.insert(k.clone(), *v);
                if let Some(ts) = self.marked_at(k) {
                    cleaned_marked_at.insert(k.clone(), ts.to_owned());
                }
            }
        }
        let payload = Self {
            states: cleaned,
            marked_at: cleaned_marked_at,
        };
        let body = toml::to_string_pretty(&payload)?;
        Ok(format!(
            "# Manual skill node overrides (learning | proficient). Auto nodes are omitted.\n{body}"
        ))
    }
}

/// Derived 5-level proficiency state of a skill node (Phase 8C §3.1).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MasteryLevel {
    #[default]
    Untouched,
    Learning,
    Novice,
    Familiar,
    Proficient,
}

impl MasteryLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Untouched => "untouched",
            Self::Learning => "learning",
            Self::Novice => "novice",
            Self::Familiar => "familiar",
            Self::Proficient => "proficient",
        }
    }

    /// Returns `true` for `novice`, `familiar`, or `proficient` (counts as "lit").
    pub fn is_lit(self) -> bool {
        matches!(self, Self::Novice | Self::Familiar | Self::Proficient)
    }
}

impl fmt::Display for MasteryLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// ---- Validation Helpers ----------------------------------------------------------------

/// Validates a complete skill tree (limits, ID uniqueness, domain & prereq existence, and DAG acyclicity).
///
/// On success, returns a deterministic topological ordering of node IDs.
pub fn validate_skill_tree(tree: &SkillTreeDef) -> Result<Vec<String>, ProgressionValidationError> {
    if tree.domains.len() > MAX_SKILL_TREE_DOMAINS {
        return Err(ProgressionValidationError::TooManyDomains {
            count: tree.domains.len(),
            max: MAX_SKILL_TREE_DOMAINS,
        });
    }
    if tree.nodes.len() > MAX_SKILL_TREE_NODES {
        return Err(ProgressionValidationError::TooManyNodes {
            count: tree.nodes.len(),
            max: MAX_SKILL_TREE_NODES,
        });
    }

    let mut domain_ids = HashSet::with_capacity(tree.domains.len());
    for d in &tree.domains {
        if d.id.trim().is_empty() {
            return Err(ProgressionValidationError::EmptyId { kind: "domain" });
        }
        if !domain_ids.insert(d.id.as_str()) {
            return Err(ProgressionValidationError::DuplicateId {
                kind: "domain",
                id: d.id.clone(),
            });
        }
    }

    let mut node_ids = HashSet::with_capacity(tree.nodes.len());
    for n in &tree.nodes {
        if n.id.trim().is_empty() {
            return Err(ProgressionValidationError::EmptyId { kind: "node" });
        }
        if !node_ids.insert(n.id.as_str()) {
            return Err(ProgressionValidationError::DuplicateId {
                kind: "node",
                id: n.id.clone(),
            });
        }
        if !domain_ids.contains(n.domain.as_str()) {
            return Err(ProgressionValidationError::UnknownDomain {
                node_id: n.id.clone(),
                domain: n.domain.clone(),
            });
        }
    }

    for n in &tree.nodes {
        for prereq in &n.prereqs {
            if prereq == &n.id {
                return Err(ProgressionValidationError::SelfPrereq {
                    node_id: n.id.clone(),
                });
            }
            if !node_ids.contains(prereq.as_str()) {
                return Err(ProgressionValidationError::UnknownPrereq {
                    node_id: n.id.clone(),
                    prereq: prereq.clone(),
                });
            }
        }
    }

    topological_sort_nodes(&tree.nodes)
}

/// Validates a partial overlay skill tree (which may reference domains or prerequisites
/// defined in the base tree). Checks limits, ID uniqueness, self-loops, and local cycles.
pub fn validate_skill_tree_overlay(
    overlay: &SkillTreeDef,
) -> Result<(), ProgressionValidationError> {
    if overlay.domains.len() > MAX_SKILL_TREE_DOMAINS {
        return Err(ProgressionValidationError::TooManyDomains {
            count: overlay.domains.len(),
            max: MAX_SKILL_TREE_DOMAINS,
        });
    }
    if overlay.nodes.len() > MAX_SKILL_TREE_NODES {
        return Err(ProgressionValidationError::TooManyNodes {
            count: overlay.nodes.len(),
            max: MAX_SKILL_TREE_NODES,
        });
    }

    let mut domain_ids = HashSet::with_capacity(overlay.domains.len());
    for d in &overlay.domains {
        if d.id.trim().is_empty() {
            return Err(ProgressionValidationError::EmptyId { kind: "domain" });
        }
        if !domain_ids.insert(d.id.as_str()) {
            return Err(ProgressionValidationError::DuplicateId {
                kind: "domain",
                id: d.id.clone(),
            });
        }
    }

    let mut node_ids = HashSet::with_capacity(overlay.nodes.len());
    for n in &overlay.nodes {
        if n.id.trim().is_empty() {
            return Err(ProgressionValidationError::EmptyId { kind: "node" });
        }
        if !node_ids.insert(n.id.as_str()) {
            return Err(ProgressionValidationError::DuplicateId {
                kind: "node",
                id: n.id.clone(),
            });
        }
        for prereq in &n.prereqs {
            if prereq == &n.id {
                return Err(ProgressionValidationError::SelfPrereq {
                    node_id: n.id.clone(),
                });
            }
        }
    }

    let _ = topological_sort_nodes(&overlay.nodes)?;
    Ok(())
}

/// Runs Kahn's topological sort over `nodes`, ignoring edges to external IDs not in `nodes`.
fn topological_sort_nodes(
    nodes: &[SkillNodeDef],
) -> Result<Vec<String>, ProgressionValidationError> {
    let mut in_degree: HashMap<&str, usize> = HashMap::with_capacity(nodes.len());
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::with_capacity(nodes.len());
    let mut order_index: HashMap<&str, usize> = HashMap::with_capacity(nodes.len());

    for (idx, n) in nodes.iter().enumerate() {
        in_degree.insert(n.id.as_str(), 0);
        dependents.entry(n.id.as_str()).or_default();
        order_index.insert(n.id.as_str(), idx);
    }

    for n in nodes {
        let mut seen_prereq = HashSet::new();
        for prereq in &n.prereqs {
            if prereq == &n.id {
                return Err(ProgressionValidationError::SelfPrereq {
                    node_id: n.id.clone(),
                });
            }
            if in_degree.contains_key(prereq.as_str()) && seen_prereq.insert(prereq.as_str()) {
                *in_degree.get_mut(n.id.as_str()).unwrap() += 1;
                dependents
                    .entry(prereq.as_str())
                    .or_default()
                    .push(n.id.as_str());
            }
        }
    }

    let mut queue: VecDeque<&str> = nodes
        .iter()
        .filter(|n| in_degree[n.id.as_str()] == 0)
        .map(|n| n.id.as_str())
        .collect();

    let mut sorted = Vec::with_capacity(nodes.len());
    while let Some(u) = queue.pop_front() {
        sorted.push(u.to_owned());
        if let Some(nexts) = dependents.get(u) {
            for &v in nexts {
                let deg = in_degree.get_mut(v).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    queue.push_back(v);
                }
            }
        }
    }

    if sorted.len() != nodes.len() {
        let mut cyclic: Vec<String> = in_degree
            .into_iter()
            .filter(|(_, deg)| *deg > 0)
            .map(|(id, _)| id.to_owned())
            .collect();
        cyclic.sort_by_key(|id| order_index.get(id.as_str()).copied().unwrap_or(usize::MAX));
        return Err(ProgressionValidationError::CycleDetected { nodes: cyclic });
    }

    Ok(sorted)
}

/// Validates a single [`AchievementDef`] (ID, icon whitelist, tiers, and rule parameters).
pub fn validate_achievement(def: &AchievementDef) -> Result<(), ProgressionValidationError> {
    if def.id.trim().is_empty() {
        return Err(ProgressionValidationError::EmptyId {
            kind: "achievement",
        });
    }
    if !is_valid_achievement_icon(&def.icon) {
        return Err(ProgressionValidationError::InvalidIcon {
            achievement_id: def.id.clone(),
            icon: def.icon.clone(),
        });
    }

    match def.kind {
        AchievementKind::Tiered => {
            if def.tiers.is_empty() || def.tiers.len() > 4 {
                return Err(ProgressionValidationError::InvalidTiers {
                    achievement_id: def.id.clone(),
                    message: format!(
                        "tiered achievement must have 1..=4 tiers, got {}",
                        def.tiers.len()
                    ),
                });
            }
            let mut prev = 0u64;
            for &t in &def.tiers {
                if t == 0 || t <= prev {
                    return Err(ProgressionValidationError::InvalidTiers {
                        achievement_id: def.id.clone(),
                        message: "tier thresholds must be strictly increasing positive integers"
                            .to_owned(),
                    });
                }
                prev = t;
            }
        }
        AchievementKind::Highlight | AchievementKind::Hidden => {
            if def.tiers.len() > 1 {
                return Err(ProgressionValidationError::InvalidTiers {
                    achievement_id: def.id.clone(),
                    message: format!(
                        "single-tier achievement may declare at most 1 threshold, got {}",
                        def.tiers.len()
                    ),
                });
            }
            if def.tiers.first() == Some(&0) {
                return Err(ProgressionValidationError::InvalidTiers {
                    achievement_id: def.id.clone(),
                    message: "threshold must be positive".to_owned(),
                });
            }
        }
    }

    if let Some(dt) = def.display_tier
        && !(1..=4).contains(&dt)
    {
        return Err(ProgressionValidationError::InvalidTiers {
            achievement_id: def.id.clone(),
            message: format!("display_tier must be 1..=4, got {dt}"),
        });
    }

    validate_achievement_rule(&def.id, &def.rule)
}

fn validate_achievement_rule(
    achievement_id: &str,
    rule: &AchievementRule,
) -> Result<(), ProgressionValidationError> {
    match rule.metric {
        AchievementMetric::LocalHourAc => {
            let start = rule.hour_start.unwrap_or(0);
            let end = rule.hour_end.unwrap_or(24);
            if start > 23 || end > 24 || start == end {
                return Err(ProgressionValidationError::InvalidRule {
                    achievement_id: achievement_id.to_owned(),
                    message: format!(
                        "local_hour_ac requires hour_start in 0..=23, hour_end in 0..=24, and hour_start != hour_end (got {start}..{end})"
                    ),
                });
            }
        }
        AchievementMetric::PostContestUpsolve => {
            if let Some(days) = rule.within_days
                && days == 0
            {
                return Err(ProgressionValidationError::InvalidRule {
                    achievement_id: achievement_id.to_owned(),
                    message: "post_contest_upsolve within_days must be >= 1".to_owned(),
                });
            }
        }
        AchievementMetric::ComebackAc => {
            if let Some(n) = rule.min_failed_attempts
                && n == 0
            {
                return Err(ProgressionValidationError::InvalidRule {
                    achievement_id: achievement_id.to_owned(),
                    message: "comeback_ac min_failed_attempts must be >= 1".to_owned(),
                });
            }
        }
        AchievementMetric::DistinctPlatforms => {
            if let Some(n) = rule.min_ac_per_platform
                && n == 0
            {
                return Err(ProgressionValidationError::InvalidRule {
                    achievement_id: achievement_id.to_owned(),
                    message: "distinct_platforms min_ac_per_platform must be >= 1".to_owned(),
                });
            }
        }
        _ => {}
    }
    Ok(())
}

/// Validates a slice of [`AchievementDef`] entries (count limit, ID uniqueness, and each rule).
pub fn validate_achievements(defs: &[AchievementDef]) -> Result<(), ProgressionValidationError> {
    if defs.len() > MAX_ACHIEVEMENTS {
        return Err(ProgressionValidationError::TooManyAchievements {
            count: defs.len(),
            max: MAX_ACHIEVEMENTS,
        });
    }
    let mut ids = HashSet::with_capacity(defs.len());
    for def in defs {
        validate_achievement(def)?;
        if !ids.insert(def.id.as_str()) {
            return Err(ProgressionValidationError::DuplicateId {
                kind: "achievement",
                id: def.id.clone(),
            });
        }
    }
    Ok(())
}

/// Validates a workspace [`ProgressionConfig`] (`training/progression.toml`).
pub fn validate_progression_config(
    config: &ProgressionConfig,
) -> Result<(), ProgressionValidationError> {
    let overlay = SkillTreeDef {
        id: "workspace-overlay".to_owned(),
        name: LocalizedText::default(),
        domains: config.domains.clone(),
        nodes: config.nodes.clone(),
        tag_aliases: config.tag_aliases.clone(),
    };
    validate_skill_tree_overlay(&overlay)?;
    validate_achievements(&config.achievements)?;
    Ok(())
}

// ---- Built-in Default Sheet, Tree & Achievements ---------------------------------------

pub use crate::progression_builtin::{
    builtin_default_achievements, builtin_default_skill_tree, builtin_sfoi_luogu_sheet,
    builtin_skill_practice_sheet,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn test_domain(id: &str, name: &str, order: u32) -> SkillDomainDef {
        SkillDomainDef {
            id: id.to_owned(),
            name: LocalizedText::from(name),
            order: Some(order),
        }
    }

    fn test_node(id: &str, domain: &str, prereqs: &[&str]) -> SkillNodeDef {
        SkillNodeDef {
            id: id.to_owned(),
            domain: domain.to_owned(),
            name: LocalizedText::from(id),
            prereqs: prereqs.iter().map(|s| (*s).to_owned()).collect(),
            tags: Vec::new(),
            sheet_sections: Vec::new(),
            thresholds: None,
        }
    }

    #[test]
    fn builtin_default_tree_has_10_domains_110_nodes_and_is_acyclic() {
        let tree = builtin_default_skill_tree();
        assert_eq!(tree.id, BUILTIN_DEFAULT_PRESET_ID);
        assert_eq!(tree.domains.len(), 10);
        assert_eq!(tree.nodes.len(), 110);

        let domain_counts: BTreeMap<&str, usize> =
            tree.nodes.iter().fold(BTreeMap::new(), |mut acc, n| {
                *acc.entry(n.domain.as_str()).or_default() += 1;
                acc
            });
        assert_eq!(domain_counts["intro"], 5);
        assert_eq!(domain_counts["basic"], 8);
        assert_eq!(domain_counts["search"], 8);
        assert_eq!(domain_counts["dp"], 12);
        assert_eq!(domain_counts["string"], 8);
        assert_eq!(domain_counts["math"], 22);
        assert_eq!(domain_counts["ds"], 18);
        assert_eq!(domain_counts["graph"], 18);
        assert_eq!(domain_counts["geo"], 3);
        assert_eq!(domain_counts["misc"], 8);

        let topo = validate_skill_tree(&tree).expect("builtin tree must be valid DAG");
        assert_eq!(topo.len(), 110);
    }

    #[test]
    fn builtin_sfoi_sheet_is_valid_and_binds_1_to_1_with_default_tree() {
        let tree = builtin_default_skill_tree();
        let sheet = builtin_sfoi_luogu_sheet();
        assert_eq!(sheet.id, BUILTIN_SFOI_SHEET_ID);
        assert_eq!(sheet.sections.len(), 110);
        let total_items: usize = sheet.sections.iter().map(|s| s.items.len()).sum();
        assert!(
            total_items >= 725,
            "expected >= 725 items, got {total_items}"
        );

        let attr = sheet
            .attribution
            .as_ref()
            .expect("SFOI sheet must carry attribution");
        assert_eq!(attr.author, "StudyingFather");
        assert_eq!(attr.license.as_deref(), Some("CC BY-SA 4.0 + SATA"));

        let warnings =
            validate_problem_sheet(&sheet, Some(&tree)).expect("SFOI sheet must pass validation");
        assert!(
            warnings.is_empty(),
            "SFOI sheet should have 0 unknown skill_nodes warnings, got: {warnings:?}"
        );

        let tree_node_ids: HashSet<&str> = tree.nodes.iter().map(|n| n.id.as_str()).collect();
        let mut bound_node_ids = HashSet::new();
        for sec in &sheet.sections {
            assert!(
                !sec.items.is_empty(),
                "section {} must not be empty",
                sec.id
            );
            assert_eq!(sec.skill_nodes.len(), 1);
            assert!(bound_node_ids.insert(sec.skill_nodes[0].as_str()));
        }
        assert_eq!(bound_node_ids, tree_node_ids);
    }

    #[test]
    fn cf_coarse_tags_do_not_pollute_fine_child_nodes() {
        let tree = builtin_default_skill_tree();
        let expected_backbone: &[(&str, &str)] = &[
            ("implementation", "simulation"),
            ("sortings", "sorting"),
            ("brute force", "dfs"),
            ("bitmasks", "bit-ops"),
            ("two pointers", "prefix-diff"),
            ("binary search", "bsearch"),
            ("greedy", "greedy"),
            ("constructive algorithms", "constructive"),
            ("divide and conquer", "dnc"),
            ("meet-in-the-middle", "mitm"),
            ("dsu", "dsu"),
            ("data structures", "segtree"),
            ("graphs", "graph-basic"),
            ("dfs and similar", "dfs"),
            ("shortest paths", "sp"),
            ("graph matchings", "bipartite"),
            ("2-sat", "2sat"),
            ("flows", "flow"),
            ("trees", "binary-tree"),
            ("dp", "dp-linear"),
            ("math", "gcd"),
            ("number theory", "primes"),
            ("combinatorics", "comb"),
            ("probabilities", "prob-ev"),
            ("games", "game"),
            ("matrices", "mat"),
            ("chinese remainder theorem", "crt"),
            ("fft", "ntt"),
            ("hashing", "hash"),
            ("strings", "kmp"),
            ("string suffix structures", "sa"),
            ("geometry", "convex"),
        ];

        for &(coarse_tag, expected_node) in expected_backbone {
            let norm = normalize_progression_tag(coarse_tag);
            let matched: Vec<&str> = tree
                .nodes
                .iter()
                .filter(|n| n.tags.iter().any(|t| normalize_progression_tag(t) == norm))
                .map(|n| n.id.as_str())
                .collect();
            assert_eq!(
                matched,
                vec![expected_node],
                "CF coarse tag {coarse_tag:?} must map ONLY to {expected_node:?}, got {matched:?}"
            );
        }

        let manacher = tree.nodes.iter().find(|n| n.id == "manacher").unwrap();
        assert!(!manacher.tags.iter().any(|t| t == "pam"));
    }

    #[test]
    fn builtin_43_achievements_are_valid() {
        let achievements = builtin_default_achievements();
        assert_eq!(achievements.len(), 43);
        assert_eq!(
            achievements
                .iter()
                .filter(|a| a.kind == AchievementKind::Tiered)
                .count(),
            20
        );
        assert_eq!(
            achievements
                .iter()
                .filter(|a| a.kind == AchievementKind::Highlight)
                .count(),
            15
        );
        assert_eq!(
            achievements
                .iter()
                .filter(|a| a.kind == AchievementKind::Hidden)
                .count(),
            8
        );
        validate_achievements(&achievements).expect("builtin achievements must be valid");
    }

    #[test]
    fn problem_sheet_validation_rejects_bad_ids_items_and_urls() {
        let mut sheet = ProblemSheetDef {
            id: "Bad/Id".to_owned(),
            name: LocalizedText::from("Test"),
            description: None,
            attribution: None,
            sections: vec![],
        };
        assert!(matches!(
            validate_problem_sheet(&sheet, None),
            Err(ProgressionValidationError::InvalidSheetId { .. })
        ));

        sheet.id = "my-sheet".to_owned();
        sheet.sections.push(ProblemSheetSectionDef {
            id: "s1".to_owned(),
            name: LocalizedText::from("S1"),
            description: None,
            skill_nodes: vec!["nonexistent-node".to_owned()],
            items: vec![ProblemSheetItemDef {
                platform: None,
                problem_key: None,
                problem_id: None,
                title: Some("No id".to_owned()),
                url: None,
                rating: None,
                required: true,
                note: None,
            }],
        });
        assert!(matches!(
            validate_problem_sheet(&sheet, None),
            Err(ProgressionValidationError::InvalidSheetItem { .. })
        ));

        sheet.sections[0].items[0].problem_id = Some("two-sum".to_owned());
        sheet.sections[0].items[0].url = Some("javascript:alert(1)".to_owned());
        assert!(matches!(
            validate_problem_sheet(&sheet, None),
            Err(ProgressionValidationError::InvalidSheetUrl { .. })
        ));

        sheet.sections[0].items[0].url = Some("https://example.com/p/1".to_owned());
        let tree = builtin_default_skill_tree();
        let warnings = validate_problem_sheet(&sheet, Some(&tree)).unwrap();
        assert_eq!(warnings.len(), 1);

        let item = &mut sheet.sections[0].items[0];
        item.problem_id = None;
        item.platform = Some("luogu".to_owned());
        item.problem_key = Some("P1000".to_owned());
        item.title = Some("P1000 超级玛丽游戏".to_owned());
        let warnings = validate_problem_sheet(&sheet, None).unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "TITLE_REPEATS_KEY");
        sheet.sections[0].items[0].title = Some("超级玛丽游戏".to_owned());
        assert!(validate_problem_sheet(&sheet, None).unwrap().is_empty());
    }

    #[test]
    fn dag_cycle_detection_rejects_cycles_and_self_loops() {
        let mut tree = SkillTreeDef {
            id: "cyclic".to_owned(),
            name: LocalizedText::from("Cyclic"),
            domains: vec![test_domain("d", "D", 0)],
            nodes: vec![test_node("a", "d", &["b"]), test_node("b", "d", &["a"])],
            tag_aliases: BTreeMap::new(),
        };
        let err = validate_skill_tree(&tree).unwrap_err();
        assert!(matches!(
            err,
            ProgressionValidationError::CycleDetected { .. }
        ));

        tree.nodes = vec![test_node("a", "d", &["a"])];
        let err = validate_skill_tree(&tree).unwrap_err();
        assert!(matches!(err, ProgressionValidationError::SelfPrereq { .. }));
    }

    #[test]
    fn tag_normalization_handles_spaces_underscores_and_unicode() {
        assert_eq!(
            normalize_progression_tag("  Binary_Search  "),
            "binary-search"
        );
        assert_eq!(
            normalize_progression_tag("data   structures"),
            "data-structures"
        );
        assert_eq!(normalize_progression_tag("树链剖分"), "树链剖分");
        assert_eq!(normalize_progression_tag("CDQ_分治"), "cdq-分治");
    }

    #[test]
    fn skill_states_toml_roundtrip_omits_auto() {
        let mut states = SkillStatesFile::default();
        states.set("dsu", SkillManualStatus::Proficient);
        states.set("bbst", SkillManualStatus::Learning);
        states.set("greedy", SkillManualStatus::Auto);

        let toml_str = states.to_toml_string().unwrap();
        assert!(!toml_str.contains("greedy"));
        assert!(toml_str.contains("dsu = \"proficient\""));
        assert!(toml_str.contains("bbst = \"learning\""));

        let parsed = SkillStatesFile::from_toml_str(&toml_str).unwrap();
        assert_eq!(parsed.get("dsu"), SkillManualStatus::Proficient);
        assert_eq!(parsed.get("bbst"), SkillManualStatus::Learning);
        assert_eq!(parsed.get("greedy"), SkillManualStatus::Auto);
    }

    #[test]
    fn validation_enforces_limits_and_icon_whitelist() {
        let bad_icon = AchievementDef {
            id: "x".to_owned(),
            title: LocalizedText::from("X"),
            description: LocalizedText::default(),
            icon: "nonexistent-icon".to_owned(),
            kind: AchievementKind::Highlight,
            hidden_hint: LocalizedText::default(),
            tiers: vec![1],
            display_tier: Some(2),
            unit: LocalizedText::default(),
            rule: AchievementRule::new(AchievementMetric::AcCount),
        };
        assert!(matches!(
            validate_achievement(&bad_icon),
            Err(ProgressionValidationError::InvalidIcon { .. })
        ));

        let too_many_domains = SkillTreeDef {
            id: "big".to_owned(),
            name: LocalizedText::default(),
            domains: (0..=MAX_SKILL_TREE_DOMAINS)
                .map(|i| test_domain(&format!("d{i}"), "D", i as u32))
                .collect(),
            nodes: Vec::new(),
            tag_aliases: BTreeMap::new(),
        };
        assert!(matches!(
            validate_skill_tree(&too_many_domains),
            Err(ProgressionValidationError::TooManyDomains { .. })
        ));
    }
}
