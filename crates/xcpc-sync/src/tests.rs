use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tempfile::TempDir;
use xcpc_domain::{
    ProblemSource, SyncedProblemStatus, TrainingStatus, check_id, derive_training_status,
};
use xcpc_plugin::{
    HttpRequest, HttpResponse, MemoryCredentialStore, MockHttpClient, PluginError, PluginManager,
};

use crate::{
    SyncConfig, SyncDb, SyncEngine, SyncOptions, default_data_dir_with, suggest_problem_slug,
    unix_secs_to_rfc3339_utc,
};

fn ok_json(body: &str) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: BTreeMap::new(),
        body: body.to_string(),
        body_base64: None,
    }
}

#[test]
fn default_data_dir_matches_nsh_and_env_override() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |key: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| PathBuf::from(v))
        }
    };

    assert_eq!(
        default_data_dir_with("linux", env(&[("XCPC_DATA_DIR", "/tmp/custom-xcpc")])),
        Some(PathBuf::from("/tmp/custom-xcpc"))
    );
    assert_eq!(
        default_data_dir_with(
            "linux",
            env(&[
                ("XCPC_DATA_DIR", ""),
                ("XDG_DATA_HOME", "/data"),
                ("HOME", "/home/u")
            ])
        ),
        Some(PathBuf::from("/data/dev.xcpc.workstation"))
    );
    assert_eq!(
        default_data_dir_with("linux", env(&[("XDG_DATA_HOME", ""), ("HOME", "/home/u")])),
        Some(PathBuf::from("/home/u/.local/share/dev.xcpc.workstation"))
    );
    assert_eq!(
        default_data_dir_with("macos", env(&[("HOME", "/Users/u")])),
        Some(PathBuf::from(
            "/Users/u/Library/Application Support/dev.xcpc.workstation"
        ))
    );
    assert_eq!(
        default_data_dir_with(
            "windows",
            env(&[("APPDATA", r"C:\Users\u\AppData\Roaming")])
        ),
        Some(PathBuf::from(r"C:\Users\u\AppData\Roaming").join("dev.xcpc.workstation"))
    );
    assert_eq!(unix_secs_to_rfc3339_utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(
        unix_secs_to_rfc3339_utc(1_732_450_800),
        "2024-11-24T12:20:00Z"
    );
}

#[test]
fn sync_config_roundtrip_and_handle_management() {
    let dir = TempDir::new().unwrap();
    let mut cfg = SyncConfig::load(dir.path()).unwrap();
    assert!(cfg.handles.is_empty());
    assert!(cfg.auto_sync_on_startup);
    assert!(cfg.last_synced_at.is_none());

    cfg.set_handle("CodeForces", "  tourist  ");
    cfg.set_handle("atcoder", "chokudai");
    assert_eq!(cfg.handle_for("codeforces"), Some("tourist"));
    assert_eq!(cfg.handle_for("CODEFORCES"), Some("tourist"));
    assert_eq!(cfg.handle_for("atcoder"), Some("chokudai"));

    cfg.auto_sync_on_startup = false;
    cfg.last_synced_at = Some("2026-11-24T12:00:00Z".into());
    cfg.save(dir.path()).unwrap();

    let reloaded = SyncConfig::load(dir.path()).unwrap();
    assert_eq!(reloaded, cfg);

    let mut cleared = reloaded;
    cleared.set_handle("codeforces", "   ");
    assert_eq!(cleared.handle_for("codeforces"), None);
    assert_eq!(cleared.handle_for("atcoder"), Some("chokudai"));
}

#[test]
fn full_and_incremental_sync_codeforces_and_atcoder() {
    let data_dir = TempDir::new().unwrap();
    let phase = Arc::new(AtomicUsize::new(1));
    let phase_http = Arc::clone(&phase);

    let http = Arc::new(MockHttpClient::new(move |req: &HttpRequest| {
        let p = phase_http.load(Ordering::SeqCst);
        let url = req.url.as_str();

        // Codeforces endpoints
        if url.contains("codeforces.com/api/user.info") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"handle":"tourist","rating":3800,"maxRating":3979,"rank":"legendary grandmaster"}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.rating") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"contestId":1999,"contestName":"Codeforces Round 964","oldRating":3750,"newRating":3800,"rank":1,"ratingUpdateTimeSeconds":1722960000}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.status") {
            if p == 1 {
                return Ok(ok_json(
                    r#"{"status":"OK","result":[
                        {"id":1002,"creationTimeSeconds":1722961000,"programmingLanguage":"C++20","verdict":"OK","problem":{"contestId":1999,"index":"A","name":"A+B Again?","rating":800,"tags":["implementation","math"]}},
                        {"id":1001,"creationTimeSeconds":1722960500,"programmingLanguage":"C++20","verdict":"WRONG_ANSWER","problem":{"contestId":1999,"index":"B","name":"Card Game","rating":1000,"tags":["greedy"]}}
                    ]}"#,
                ));
            } else {
                return Ok(ok_json(
                    r#"{"status":"OK","result":[
                        {"id":1003,"creationTimeSeconds":1722962000,"programmingLanguage":"C++20","verdict":"OK","problem":{"contestId":1999,"index":"B","name":"Card Game","rating":1000,"tags":["greedy"]}},
                        {"id":1002,"creationTimeSeconds":1722961000,"programmingLanguage":"C++20","verdict":"OK","problem":{"contestId":1999,"index":"A","name":"A+B Again?","rating":800,"tags":["implementation","math"]}}
                    ]}"#,
                ));
            }
        }
        if url.contains("codeforces.com/api/contest.list") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"id":2000,"name":"CF Round 966","phase":"BEFORE","startTimeSeconds":1800000000,"durationSeconds":7200,"type":"CF"}]}"#,
            ));
        }

        // AtCoder endpoints
        if url.contains("atcoder.jp/users/chokudai/history/json") {
            return Ok(ok_json(
                r#"[
                    {"ContestScreenName":"abc350.contest.atcoder.jp","ContestName":"ABC 350","IsRated":true,"ContestType":0,"OldRating":2800,"NewRating":2850,"Place":5,"EndTime":"2024-04-20T13:40:00+09:00"},
                    {"ContestScreenName":"ahc030.contest.atcoder.jp","ContestName":"AHC 030","IsRated":true,"ContestType":1,"OldRating":2000,"NewRating":2100,"Place":1,"EndTime":"2024-04-21T13:40:00+09:00"}
                ]"#,
            ));
        }
        if url.contains("kenkoooo.com/atcoder/atcoder-api/v3/user/submissions") {
            if url.contains("from_second=0") {
                return Ok(ok_json(
                    r#"[{"id":5001,"epoch_second":1713600000,"problem_id":"abc350_a","contest_id":"abc350","result":"AC","language":"C++ 23"}]"#,
                ));
            } else {
                return Ok(ok_json(
                    r#"[{"id":5002,"epoch_second":1713601000,"problem_id":"abc350_b","contest_id":"abc350","result":"WA","language":"C++ 23"}]"#,
                ));
            }
        }
        if url.contains("kenkoooo.com/atcoder/resources/problems.json") {
            return Ok(ok_json(
                r#"[
                    {"id":"abc350_a","contest_id":"abc350","problem_index":"A","title":"A. Past ABCs"},
                    {"id":"abc350_b","contest_id":"abc350","problem_index":"B","title":"B. Dentist Aoki"}
                ]"#,
            ));
        }
        if url.contains("kenkoooo.com/atcoder/resources/problem-models.json") {
            return Ok(ok_json(
                r#"{"abc350_a":{"difficulty":50},"abc350_b":{"difficulty":250}}"#,
            ));
        }
        if url == "https://atcoder.jp/contests/" {
            return Ok(ok_json(
                r#"<div id="contest-table-upcoming"><table><tbody>
                    <tr><td>2026-12-01 21:00:00+0900</td><td><a href="/contests/abc400">AtCoder Beginner Contest 400</a></td><td>01:40</td></tr>
                </tbody></table></div>"#,
            ));
        }

        Err(PluginError::Http(format!("unexpected URL: {url}")))
    }));

    let creds = Arc::new(MemoryCredentialStore::new());
    let engine = SyncEngine::new(data_dir.path(), http.clone(), creds);

    let mut cfg = SyncConfig::default();
    cfg.set_handle("codeforces", "tourist");
    cfg.set_handle("atcoder", "chokudai");
    engine.save_config(&cfg).unwrap();

    // First sync (initial).
    let report1 = engine.sync(&SyncOptions::default()).unwrap();
    assert_eq!(report1.platforms.len(), 2);
    assert!(report1.platforms.iter().all(|p| p.ok));

    let cf_rep1 = report1
        .platforms
        .iter()
        .find(|p| p.platform == "codeforces")
        .unwrap();
    assert!(cf_rep1.account_synced);
    assert_eq!(cf_rep1.submissions_synced, 2);
    assert_eq!(cf_rep1.rating_history_synced, 1);
    assert_eq!(cf_rep1.contests_synced, 1);

    let ac_rep1 = report1
        .platforms
        .iter()
        .find(|p| p.platform == "atcoder")
        .unwrap();
    assert!(ac_rep1.account_synced);
    assert_eq!(ac_rep1.submissions_synced, 1);
    assert_eq!(ac_rep1.rating_history_synced, 1); // AHC skipped
    assert_eq!(ac_rep1.contests_synced, 1);

    // Check DB contents after phase 1.
    let db = engine.open_db().unwrap();
    let accounts = db.list_accounts().unwrap();
    assert_eq!(accounts.len(), 2);
    assert_eq!(
        accounts
            .iter()
            .find(|a| a.platform == "codeforces")
            .unwrap()
            .rating,
        Some(3800)
    );
    assert_eq!(
        accounts
            .iter()
            .find(|a| a.platform == "atcoder")
            .unwrap()
            .rating,
        Some(2850)
    );

    let contests = db.list_contests().unwrap();
    assert_eq!(contests.len(), 2);

    // Phase 1 status for CF 1999B is attempted (not AC).
    let st_1999b = db
        .get_problem_sync_status(&[ProblemSource {
            platform: "CodeForces".into(),
            id: "1999b".into(),
            url: None,
            difficulty: None,
        }])
        .unwrap();
    assert_eq!(
        st_1999b,
        SyncedProblemStatus {
            ac: false,
            attempted: true,
        }
    );

    // Verify cursor stored in plugin_kv.
    let pm = engine.plugin_manager();
    let cf_cursor = pm
        .kv_store("codeforces")
        .unwrap()
        .get("sync_cursor")
        .unwrap();
    assert_eq!(cf_cursor, Some(serde_json::json!("1002")));

    // Phase 2: incremental sync fetches only the new CF submission (1003) and AtCoder from_second > 0.
    phase.store(2, Ordering::SeqCst);
    let report2 = engine.sync(&SyncOptions::default()).unwrap();
    let cf_rep2 = report2
        .platforms
        .iter()
        .find(|p| p.platform == "codeforces")
        .unwrap();
    assert_eq!(cf_rep2.submissions_synced, 1);
    let ac_rep2 = report2
        .platforms
        .iter()
        .find(|p| p.platform == "atcoder")
        .unwrap();
    assert_eq!(ac_rep2.submissions_synced, 1);

    // Now CF 1999B is AC!
    let st_1999b_after = db
        .get_problem_sync_status(&[ProblemSource {
            platform: "codeforces".into(),
            id: "1999B".into(),
            url: None,
            difficulty: None,
        }])
        .unwrap();
    assert_eq!(
        st_1999b_after,
        SyncedProblemStatus {
            ac: true,
            attempted: true,
        }
    );

    // Full sync ignores stored cursor (CF returns both 1003 & 1002 -> 2 submissions).
    let report3 = engine
        .sync(&SyncOptions {
            platform: Some("codeforces".into()),
            full: true,
        })
        .unwrap();
    assert_eq!(report3.platforms.len(), 1);
    assert_eq!(report3.platforms[0].submissions_synced, 2);

    // Config last_synced_at updated.
    let updated_cfg = engine.load_config().unwrap();
    assert!(updated_cfg.last_synced_at.is_some());
}

#[test]
fn phase8e_rewrite_relative_links_and_needs_login_sync_report() {
    // 1. Relative markdown link rewriting preserves code blocks, inline code, and // URLs.
    let md = "See [P1001](/problem/P1001) and ![fig](/img/a.png), keep [ext](https://example.com/x), [proto](//cdn.example.com/y), and `[code](/not-a-link)`.\n\n```\n[fenced](/ignore)\n```\n";
    let rewritten = crate::ingest::rewrite_relative_markdown_links(
        md,
        "https://www.luogu.com.cn/problem/P1000",
    );
    assert!(rewritten.contains("[P1001](https://www.luogu.com.cn/problem/P1001)"));
    assert!(rewritten.contains("![fig](https://www.luogu.com.cn/img/a.png)"));
    assert!(rewritten.contains("[ext](https://example.com/x)"));
    assert!(rewritten.contains("[proto](//cdn.example.com/y)"));
    assert!(rewritten.contains("`[code](/not-a-link)`"));
    assert!(rewritten.contains("[fenced](/ignore)"));

    // 2. Web-login OJ plugin without cookie/web session reports needs_login = true.
    let data_dir = TempDir::new().unwrap();
    let plugin_src = TempDir::new().unwrap();
    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r##"id = "luogu-auth"
name = "Luogu Auth"
version = "0.1.0"
description = "Web login test plugin"
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["www.luogu.com.cn"]
workspace_read = false

[oj.web_login]
login_url = "https://www.luogu.com.cn/auth/login"
origin = "https://www.luogu.com.cn"
check_js = "true"
"##,
    )
    .unwrap();
    std::fs::write(
        plugin_src.path().join("index.js"),
        r#"
function verify(ctx) {
  return { ok: true, handle: "1", display_name: "kkksc03", uid: "1" };
}
function syncSubmissions(ctx, cursor) {
  return { submissions: [], next_cursor: null };
}
module.exports = { verify, syncSubmissions };
"#,
    )
    .unwrap();

    let pm = PluginManager::new(data_dir.path());
    pm.install_from_dir(plugin_src.path()).unwrap();
    pm.trust_plugin("luogu-auth").unwrap();

    let http = Arc::new(MockHttpClient::new(|req| {
        Err(PluginError::Http(format!("unexpected HTTP: {}", req.url)))
    }));
    let creds = Arc::new(MemoryCredentialStore::new());
    let engine = SyncEngine::new(data_dir.path(), http, creds.clone());
    let mut cfg = SyncConfig::default();
    cfg.set_handle("luogu-auth", "1");
    engine.save_config(&cfg).unwrap();

    let rep = engine
        .sync(&SyncOptions {
            platform: Some("luogu-auth".into()),
            full: false,
        })
        .unwrap();
    assert_eq!(rep.platforms.len(), 1);
    let p = &rep.platforms[0];
    assert!(p.ok);
    assert!(p.needs_login);
    assert_eq!(p.status, "partial_needs_login");
    assert_eq!(p.reason.as_deref(), Some("login_required"));

    // Once cookie is stored, needs_login clears to false and status becomes "ok".
    xcpc_plugin::CredentialStore::set(
        creds.as_ref(),
        "luogu-auth",
        "cookie",
        "__client_id=abc; _uid=1",
    )
    .unwrap();
    let rep2 = engine
        .sync(&SyncOptions {
            platform: Some("luogu-auth".into()),
            full: false,
        })
        .unwrap();
    let p2 = &rep2.platforms[0];
    assert!(p2.ok);
    assert!(!p2.needs_login);
    assert_eq!(p2.status, "ok");
    assert_eq!(p2.reason, None);
}

#[test]
fn lightweight_sync_summary_plugin_and_batch_training_status_merge() {
    let data_dir = TempDir::new().unwrap();
    let plugin_src = TempDir::new().unwrap();

    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r#"id = "luogu-lite"
name = "Luogu Lite"
version = "0.1.0"
description = "Lightweight summary OJ plugin"
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["www.luogu.com.cn"]
workspace_read = false
"#,
    )
    .unwrap();

    std::fs::write(
        plugin_src.path().join("index.js"),
        r#"
function syncSummary(ctx) {
  return {
    handle: ctx.handle,
    solved_count: 2,
    submission_count: 5,
    rating: 1950,
    solved_problem_keys: ["P1001", "P3372"],
  };
}
module.exports = { syncSummary };
"#,
    )
    .unwrap();

    let pm = PluginManager::new(data_dir.path());
    pm.install_from_dir(plugin_src.path()).unwrap();
    pm.trust_plugin("luogu-lite").unwrap();

    let http = Arc::new(MockHttpClient::new(|req| {
        Err(PluginError::Http(format!("unexpected HTTP: {}", req.url)))
    }));
    let creds = Arc::new(MemoryCredentialStore::new());
    let engine = SyncEngine::new(data_dir.path(), http, creds);

    let mut cfg = SyncConfig::default();
    cfg.set_handle("luogu-lite", "kkksc03");
    engine.save_config(&cfg).unwrap();

    let report = engine
        .sync(&SyncOptions {
            platform: Some("luogu-lite".into()),
            full: false,
        })
        .unwrap();
    assert_eq!(report.platforms.len(), 1);
    assert!(report.platforms[0].ok);
    assert!(report.platforms[0].summary_synced);
    assert!(!report.platforms[0].account_synced);

    let db = engine.open_db().unwrap();
    let summaries = db.list_summaries().unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].solved_count, 2);
    assert_eq!(summaries[0].submission_count, Some(5));
    assert_eq!(summaries[0].rating, Some(1950));

    // Single lookup (case-insensitive).
    let st = db
        .get_problem_sync_status(&[ProblemSource {
            platform: "LUOGU-LITE".into(),
            id: "p1001".into(),
            url: None,
            difficulty: None,
        }])
        .unwrap();
    assert_eq!(
        st,
        SyncedProblemStatus {
            ac: true,
            attempted: true,
        }
    );

    // Batch lookup + merge with xcpc_domain::derive_training_status.
    let s1 = [ProblemSource {
        platform: "luogu-lite".into(),
        id: "P1001".into(),
        url: None,
        difficulty: None,
    }];
    let s2 = [ProblemSource {
        platform: "luogu-lite".into(),
        id: "p3372".into(),
        url: None,
        difficulty: None,
    }];
    let s3 = [ProblemSource {
        platform: "luogu-lite".into(),
        id: "P9999".into(),
        url: None,
        difficulty: None,
    }];

    let batch = db
        .get_problems_sync_statuses(&[("p1", &s1), ("p2", &s2), ("p3", &s3)])
        .unwrap();
    assert_eq!(
        derive_training_status(batch["p1"], None),
        TrainingStatus::Ac
    );
    assert_eq!(
        derive_training_status(batch["p2"], Some(TrainingStatus::Upsolved)),
        TrainingStatus::Upsolved
    );
    assert_eq!(
        derive_training_status(batch["p3"], Some(TrainingStatus::Todo)),
        TrainingStatus::Todo
    );
}

#[test]
fn multi_workspace_shares_global_oj_sync_db() {
    let data_dir = TempDir::new().unwrap();
    let ws_a = TempDir::new().unwrap();
    let ws_b = TempDir::new().unwrap();

    // Seed global oj_sync.db from workspace A context.
    {
        let mut db_a = SyncDb::open(data_dir.path()).unwrap();
        db_a.upsert_submissions(
            "codeforces",
            &[xcpc_plugin::OjSubmission {
                submission_id: "777".into(),
                handle: "tourist".into(),
                contest_id: Some("1999".into()),
                problem_index: Some("A".into()),
                problem_key: "1999A".into(),
                problem_title: "A+B Again?".into(),
                problem_url: Some("https://codeforces.com/contest/1999/problem/A".into()),
                raw_rating: Some(800.0),
                normalized_rating: Some(800),
                tags: vec!["math".into()],
                verdict: "AC".into(),
                language: Some("C++20".into()),
                submitted_at: 1_722_961_000,
            }],
            "2026-11-24T12:00:00Z",
        )
        .unwrap();
    }

    // Both workspaces open the shared global <dataDir>/oj_sync.db independently.
    assert!(ws_a.path() != ws_b.path());
    let src = [ProblemSource {
        platform: "codeforces".into(),
        id: "1999a".into(),
        url: None,
        difficulty: None,
    }];
    let db_from_a = SyncDb::open(data_dir.path()).unwrap();
    let db_from_b = SyncDb::open(data_dir.path()).unwrap();
    assert_eq!(
        db_from_a.get_problem_sync_status(&src).unwrap(),
        SyncedProblemStatus {
            ac: true,
            attempted: true,
        }
    );
    assert_eq!(
        db_from_b.get_problem_sync_status(&src).unwrap(),
        SyncedProblemStatus {
            ac: true,
            attempted: true,
        }
    );
}

#[test]
fn resolve_problem_url_enriches_from_cache_and_fetch_problem() {
    let data_dir = TempDir::new().unwrap();

    // Pre-populate cache with CF 1999A and AtCoder abc350_a.
    {
        let mut db = SyncDb::open(data_dir.path()).unwrap();
        db.upsert_submissions(
            "codeforces",
            &[xcpc_plugin::OjSubmission {
                submission_id: "1".into(),
                handle: "tourist".into(),
                contest_id: Some("1999".into()),
                problem_index: Some("A".into()),
                problem_key: "1999A".into(),
                problem_title: "A+B Again?".into(),
                problem_url: Some("https://codeforces.com/contest/1999/problem/A".into()),
                raw_rating: Some(800.0),
                normalized_rating: Some(800),
                tags: vec!["implementation".into(), "math".into()],
                verdict: "AC".into(),
                language: Some("C++20".into()),
                submitted_at: 1_722_961_000,
            }],
            "2026-11-24T12:00:00Z",
        )
        .unwrap();
        db.upsert_submissions(
            "atcoder",
            &[xcpc_plugin::OjSubmission {
                submission_id: "2".into(),
                handle: "chokudai".into(),
                contest_id: Some("abc350".into()),
                problem_index: Some("A".into()),
                problem_key: "abc350_a".into(),
                problem_title: "A. Past ABCs".into(),
                problem_url: Some("https://atcoder.jp/contests/abc350/tasks/abc350_a".into()),
                raw_rating: Some(50.0),
                normalized_rating: Some(933),
                tags: vec![],
                verdict: "AC".into(),
                language: Some("C++23".into()),
                submitted_at: 1_713_600_000,
            }],
            "2026-11-24T12:00:00Z",
        )
        .unwrap();
    }

    // Also install a custom plugin that supports fetchProblem for uncached URLs.
    let custom_dir = TempDir::new().unwrap();
    std::fs::write(
        custom_dir.path().join("manifest.toml"),
        r#"id = "customoj"
name = "Custom OJ"
version = "0.1.0"
description = "Custom OJ with fetchProblem"
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["custom.oj"]
workspace_read = false
"#,
    )
    .unwrap();
    std::fs::write(
        custom_dir.path().join("index.js"),
        r#"
function parseProblemUrl(url) {
  const m = String(url).match(/^https:\/\/custom\.oj\/p\/([A-Za-z0-9_]+)$/);
  if (!m) return null;
  return { platform: "customoj", problem_id: m[1], url };
}
function fetchProblem(_ctx, id) {
  return {
    problem_id: id,
    title: "Fetched Problem " + id,
    raw_rating: 1500,
    tags: ["dp", "graphs"],
    samples: [{ input: "1 2\n", output: "3\n" }],
  };
}
function normalizeRating(raw) {
  return Math.round(raw + 100);
}
module.exports = { parseProblemUrl, fetchProblem, normalizeRating };
"#,
    )
    .unwrap();
    let pm = PluginManager::new(data_dir.path());
    pm.install_from_dir(custom_dir.path()).unwrap();
    pm.trust_plugin("customoj").unwrap();

    let http = Arc::new(MockHttpClient::new(|req| {
        Err(PluginError::Http(format!("unexpected HTTP: {}", req.url)))
    }));
    let creds = Arc::new(MemoryCredentialStore::new());
    let engine = SyncEngine::new(data_dir.path(), http, creds);

    let cf = engine
        .resolve_problem_url("https://codeforces.com/problemset/problem/1999/A")
        .unwrap()
        .expect("should parse CF URL");
    assert_eq!(cf.platform, "codeforces");
    assert_eq!(cf.problem_key, "1999A");
    assert_eq!(cf.suggested_slug, "cf-1999a");
    assert!(check_id(&cf.suggested_slug).is_ok());
    assert_eq!(cf.title.as_deref(), Some("A+B Again?"));
    assert_eq!(cf.raw_rating, Some(800));
    assert_eq!(cf.normalized_rating, None);
    assert_eq!(cf.tags, vec!["implementation", "math"]);

    let ac = engine
        .resolve_problem_url("https://atcoder.jp/contests/abc350/tasks/abc350_a")
        .unwrap()
        .expect("should parse AtCoder URL");
    assert_eq!(ac.platform, "atcoder");
    assert_eq!(ac.problem_key, "abc350_a");
    assert_eq!(ac.suggested_slug, "atcoder-abc350-a");
    assert!(check_id(&ac.suggested_slug).is_ok());
    assert_eq!(ac.title.as_deref(), Some("A. Past ABCs"));
    assert_eq!(ac.raw_rating, Some(50));
    assert_eq!(ac.normalized_rating, None);

    let custom = engine
        .resolve_problem_url("https://custom.oj/p/PROB_42")
        .unwrap()
        .expect("should parse custom OJ URL");
    assert_eq!(custom.suggested_slug, "customoj-prob-42");
    assert!(check_id(&custom.suggested_slug).is_ok());
    assert_eq!(custom.title.as_deref(), Some("Fetched Problem PROB_42"));
    assert_eq!(custom.raw_rating, Some(1500));
    assert_eq!(custom.normalized_rating, None);
    assert_eq!(custom.tags, vec!["dp", "graphs"]);
    assert_eq!(custom.samples.len(), 1);

    // Unrecognized URL returns None.
    assert!(
        engine
            .resolve_problem_url("https://unknown.example.com/problem/1")
            .unwrap()
            .is_none()
    );

    // Slug edge cases always pass xcpc_domain::check_id.
    for (p, k) in [
        ("codeforces", "1999A"),
        ("atcoder", "abc350_a"),
        ("!!!", "???"),
        ("very-long-platform-name", &"a".repeat(100)),
    ] {
        let slug = suggest_problem_slug(p, k);
        assert!(
            check_id(&slug).is_ok(),
            "invalid slug {slug:?} for ({p}, {k})"
        );
    }
}

#[test]
fn error_isolation_records_and_clears_last_error() {
    let data_dir = TempDir::new().unwrap();
    let fail_cf = Arc::new(AtomicUsize::new(1));
    let fail_cf_http = Arc::clone(&fail_cf);

    let http = Arc::new(MockHttpClient::new(move |req: &HttpRequest| {
        let url = req.url.as_str();
        if url.contains("codeforces.com") {
            if fail_cf_http.load(Ordering::SeqCst) == 1 {
                return Err(PluginError::Http("CF simulated outage".into()));
            }
            if url.contains("user.info") {
                return Ok(ok_json(
                    r#"{"status":"OK","result":[{"handle":"tourist","rating":3800}]}"#,
                ));
            }
            return Ok(ok_json(r#"{"status":"OK","result":[]}"#));
        }
        if url.contains("atcoder.jp/users/chokudai/history/json") {
            return Ok(ok_json(r#"[]"#));
        }
        if url == "https://atcoder.jp/users/chokudai" {
            return Ok(ok_json(r#"<html><body>chokudai</body></html>"#));
        }
        if url.contains("kenkoooo.com/atcoder/atcoder-api/v3/user/submissions") {
            return Ok(ok_json(r#"[]"#));
        }
        if url.contains("kenkoooo.com/atcoder/resources/problems.json") {
            return Ok(ok_json(r#"[]"#));
        }
        if url.contains("kenkoooo.com/atcoder/resources/problem-models.json") {
            return Ok(ok_json(r#"{}"#));
        }
        if url == "https://atcoder.jp/contests/" {
            return Ok(ok_json(r#"<html></html>"#));
        }
        if url.contains("kenkoooo.com/atcoder/resources/contests.json") {
            return Ok(ok_json(r#"[]"#));
        }
        Err(PluginError::Http(format!("unexpected URL: {url}")))
    }));

    let creds = Arc::new(MemoryCredentialStore::new());
    let engine = SyncEngine::new(data_dir.path(), http, creds);

    let mut cfg = SyncConfig::default();
    cfg.set_handle("codeforces", "tourist");
    cfg.set_handle("atcoder", "chokudai");
    engine.save_config(&cfg).unwrap();

    // Run 1: CF fails, AtCoder still succeeds.
    let rep1 = engine.sync(&SyncOptions::default()).unwrap();
    assert_eq!(rep1.platforms.len(), 2);
    let cf1 = rep1
        .platforms
        .iter()
        .find(|p| p.platform == "codeforces")
        .unwrap();
    let ac1 = rep1
        .platforms
        .iter()
        .find(|p| p.platform == "atcoder")
        .unwrap();
    assert!(!cf1.ok);
    assert!(
        cf1.error
            .as_deref()
            .unwrap_or("")
            .contains("CF simulated outage")
    );
    assert!(ac1.ok);
    assert!(ac1.error.is_none());

    let plugins = engine.plugin_manager().list_plugins().unwrap();
    let cf_info = plugins
        .iter()
        .find(|p| p.manifest.id == "codeforces")
        .unwrap();
    assert!(
        cf_info
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("CF simulated outage")
    );

    // Run 2: CF recovers -> last_error is cleared.
    fail_cf.store(0, Ordering::SeqCst);
    let rep2 = engine.sync(&SyncOptions::default()).unwrap();
    assert!(rep2.platforms.iter().all(|p| p.ok));
    let plugins2 = engine.plugin_manager().list_plugins().unwrap();
    let cf_info2 = plugins2
        .iter()
        .find(|p| p.manifest.id == "codeforces")
        .unwrap();
    assert!(cf_info2.last_error.is_none());
}

#[test]
fn scheduler_stores_native_raw_rating_and_uses_manifest_slug_prefix() {
    let data_dir = TempDir::new().unwrap();
    let plugin_src = TempDir::new().unwrap();

    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r##"id = "luogu-mock"
name = "Luogu Mock"
version = "0.1.0"
description = "Discrete tiers OJ with custom slug_prefix"
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = []
workspace_read = false

[oj]
slug_prefix = "lg"
handle_placeholder = "输入 UID"

[difficulty]
kind = "tiers"

[[difficulty.tiers]]
value = 5
label = "提高+/省选-"
label_en = "Medium+/Provincial-"
color = "#3498db"
priority = 2000
"##,
    )
    .unwrap();
    std::fs::write(
        plugin_src.path().join("index.js"),
        r#"
function syncSubmissions(ctx, _cursor) {
  return {
    submissions: [{
      submission_id: "s1",
      handle: ctx.handle,
      problem_key: "P1001",
      problem_title: "A+B Problem",
      raw_rating: 5,
      tags: ["math"],
      verdict: "AC",
      submitted_at: 1700000000
    }],
    next_cursor: "s1"
  };
}
function parseProblemUrl(url) {
  const m = url.match(/luogu\.mock\/problem\/([A-Za-z0-9_]+)/);
  if (!m) return null;
  return { platform: "luogu-mock", problem_id: m[1], url };
}
module.exports = { syncSubmissions, parseProblemUrl };
"#,
    )
    .unwrap();

    PluginManager::new(data_dir.path())
        .install_from_dir(plugin_src.path())
        .unwrap();

    let http = Arc::new(MockHttpClient::new(|req| {
        Err(PluginError::Http(format!("unexpected HTTP: {}", req.url)))
    }));
    let creds = Arc::new(MemoryCredentialStore::new());
    let engine = SyncEngine::new(data_dir.path(), http, creds);

    let mut cfg = SyncConfig::default();
    cfg.set_handle("luogu-mock", "alice");
    engine.save_config(&cfg).unwrap();

    let rep = engine
        .sync(&SyncOptions {
            platform: Some("luogu-mock".into()),
            full: false,
        })
        .unwrap();
    assert!(rep.platforms[0].ok);

    let db = engine.open_db().unwrap();
    let meta = db
        .lookup_problem_meta("luogu-mock", "P1001")
        .unwrap()
        .expect("problem meta populated");
    assert_eq!(meta.raw_rating, Some(5));
    assert_eq!(meta.normalized_rating, None);

    // resolve_problem_url should use [oj].slug_prefix = "lg".
    let resolved = engine
        .resolve_problem_url("https://luogu.mock/problem/P1001")
        .unwrap()
        .expect("resolved");
    assert_eq!(resolved.suggested_slug, "lg-p1001");
    assert_eq!(resolved.raw_rating, Some(5));
}

#[test]
fn three_tier_priority_resolver_heatmap_stacking_and_platform_difficulty_stats() {
    use std::collections::BTreeMap;
    use xcpc_plugin::{DifficultyKind, PluginManifest};

    let data_dir = TempDir::new().unwrap();
    let db = SyncDb::open(data_dir.path()).unwrap();

    let luogu_manifest = PluginManifest::from_toml_str(
        r##"
id = "luogu"
name = "洛谷"
version = "1.0.0"
capabilities = ["oj_source"]

[difficulty]
kind = "tiers"

[[difficulty.tiers]]
value = 1
label = "入门"
label_en = "Beginner"
color = "#fe4c61"
priority = 800

[[difficulty.tiers]]
value = 5
label = "提高+/省选-"
label_en = "Medium+/Provincial-"
color = "#3498db"
priority = 2000
"##,
    )
    .unwrap();
    let cf_manifest = PluginManifest::from_toml_str(
        xcpc_plugin::builtin::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.id == "codeforces")
            .unwrap()
            .manifest_toml,
    )
    .unwrap();
    let ac_manifest = PluginManifest::from_toml_str(
        xcpc_plugin::builtin::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.id == "atcoder")
            .unwrap()
            .manifest_toml,
    )
    .unwrap();

    // Configure platform-level overrides in SyncConfig and verify atomic roundtrip.
    let mut cfg = SyncConfig::default();
    let mut lg_tiers = BTreeMap::new();
    lg_tiers.insert(5, 2250);
    cfg.set_difficulty_priority(
        "luogu",
        crate::PlatformDifficultyPriority {
            tiers: lg_tiers,
            offset: None,
        },
    );
    cfg.set_difficulty_priority(
        "atcoder",
        crate::PlatformDifficultyPriority {
            tiers: BTreeMap::new(),
            offset: Some(200),
        },
    );
    cfg.save(data_dir.path()).unwrap();
    let reloaded_cfg = SyncConfig::load(data_dir.path()).unwrap();
    assert_eq!(
        reloaded_cfg.difficulty_priorities,
        cfg.difficulty_priorities
    );

    // Set a per-problem override in oj_sync.db.
    db.set_problem_priority_override("codeforces", "1999A", 2600, "2026-11-30T00:00:00Z")
        .unwrap();
    assert_eq!(
        db.get_problem_priority_override("CODEFORCES", "1999a")
            .unwrap()
            .unwrap()
            .priority,
        2600
    );
    assert_eq!(db.list_problem_priority_overrides(None).unwrap().len(), 1);

    let resolver = crate::DifficultyResolver::from_sources(
        &[luogu_manifest, cf_manifest, ac_manifest],
        &reloaded_cfg,
        &db,
    )
    .unwrap();

    // Tier 1: per-problem override wins over CF raw_rating 800.
    assert_eq!(
        resolver.resolve_priority("codeforces", "1999A", Some(800)),
        Some(2600)
    );
    assert!(resolver.has_problem_override("codeforces", "1999A"));
    // Tier 2: platform-level override for Luogu tier 5 -> 2250 (instead of default 2000).
    assert_eq!(
        resolver.resolve_priority("luogu", "P1001", Some(5)),
        Some(2250)
    );
    // Tier 2: platform-level offset for AtCoder 1600 + 200 -> 1800.
    assert_eq!(
        resolver.resolve_priority("atcoder", "abc350_e", Some(1600)),
        Some(1800)
    );
    // Tier 3: plugin default for Luogu tier 1 -> 800, CF 1900 -> 1900.
    assert_eq!(
        resolver.resolve_priority("luogu", "P1000", Some(1)),
        Some(800)
    );
    assert_eq!(
        resolver.resolve_priority("codeforces", "1999C", Some(1900)),
        Some(1900)
    );

    // Native display stays faithful to home platform.
    let lg_disp = resolver.resolve_display("luogu", Some(5)).unwrap();
    assert_eq!(lg_disp.color, "#3498db");
    assert_eq!(lg_disp.label, "提高+/省选-");
    assert_eq!(lg_disp.kind, DifficultyKind::Tiers);

    // Same day ACs: CF 1900 (prio 1900) vs Luogu tier 5 (prio 2250) -> Luogu wins heatmap z-index!
    let day_ts = 1_795_500_000i64; // 2026-11-25
    let mut db = db;
    db.upsert_submissions(
        "codeforces",
        &[xcpc_plugin::OjSubmission {
            submission_id: "cf1".into(),
            handle: "u".into(),
            contest_id: Some("1999".into()),
            problem_index: Some("C".into()),
            problem_key: "1999C".into(),
            problem_title: "CF 1900".into(),
            problem_url: None,
            raw_rating: Some(1900.0),
            normalized_rating: None,
            tags: vec!["dp".into()],
            verdict: "AC".into(),
            language: None,
            submitted_at: day_ts,
        }],
        "2026-11-30T00:00:00Z",
    )
    .unwrap();
    db.upsert_submissions(
        "luogu",
        &[xcpc_plugin::OjSubmission {
            submission_id: "lg1".into(),
            handle: "u".into(),
            contest_id: None,
            problem_index: None,
            problem_key: "P1001".into(),
            problem_title: "Luogu Blue".into(),
            problem_url: None,
            raw_rating: Some(5.0),
            normalized_rating: None,
            tags: vec!["graph".into()],
            verdict: "AC".into(),
            language: None,
            submitted_at: day_ts + 60,
        }],
        "2026-11-30T00:00:00Z",
    )
    .unwrap();

    let dash = crate::compute_training_dashboard_with_resolver(
        &db,
        &reloaded_cfg,
        None,
        &crate::TrainingDashboardQuery {
            window: crate::TimeWindow::All,
            heatmap_year: Some(2026),
            tag_min_rating: None,
            platform: None,
            now_unix: Some(day_ts + 3600),
        },
        &resolver,
    )
    .unwrap();

    assert_eq!(dash.heatmap.len(), 1);
    let cell = &dash.heatmap[0];
    assert_eq!(cell.max_priority, Some(2250));
    assert_eq!(cell.top_problem_platform.as_deref(), Some("luogu"));
    assert_eq!(cell.top_problem_key.as_deref(), Some("P1001"));
    assert_eq!(cell.top_problem_raw_rating, Some(5));
    assert_eq!(cell.top_problem_color.as_deref(), Some("#3498db"));
    assert_eq!(cell.top_problem_label.as_deref(), Some("提高+/省选-"));

    // Per-platform difficulty stats separate rating vs tiers.
    let lg_stats = dash
        .platform_difficulty
        .iter()
        .find(|p| p.platform == "luogu")
        .expect("luogu stats");
    assert_eq!(lg_stats.kind, DifficultyKind::Tiers);
    assert!(
        !lg_stats.trend.is_empty(),
        "tiers platforms also get a monthly trend"
    );
    assert_eq!(
        lg_stats
            .tier_distribution
            .iter()
            .find(|t| t.value == 5)
            .unwrap()
            .ac_count,
        1
    );

    let cf_stats = dash
        .platform_difficulty
        .iter()
        .find(|p| p.platform == "codeforces")
        .expect("cf stats");
    assert_eq!(cf_stats.kind, DifficultyKind::Rating);
    assert!(!cf_stats.trend.is_empty());
    assert!(cf_stats.tier_distribution.is_empty());

    // Cross-platform sorting by effective_priority descending puts Luogu (2250) before CF (1900).
    let page = crate::query_submissions_with_resolver(
        &db,
        None,
        &crate::SubmissionsQuery {
            by_problem: true,
            sort_by: Some("priority_desc".into()),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].platform, "luogu");
    assert_eq!(page.items[0].effective_priority, Some(2250));
    assert_eq!(page.items[0].difficulty_color.as_deref(), Some("#3498db"));
    assert_eq!(page.items[1].platform, "codeforces");
    assert_eq!(page.items[1].effective_priority, Some(1900));

    // Deleting override works.
    assert!(
        db.delete_problem_priority_override("codeforces", "1999A")
            .unwrap()
    );
    assert!(
        db.get_problem_priority_override("codeforces", "1999A")
            .unwrap()
            .is_none()
    );
}

#[test]
fn codeforces_pagination_full_and_incremental_early_stop() {
    use std::sync::Mutex;
    use xcpc_plugin::{HostContext, KvStore, OjContext, OjPluginClient, SandboxLimits};

    let data_dir = TempDir::new().unwrap();
    let pm = PluginManager::new(data_dir.path());
    let loaded = pm.load_plugin("codeforces").unwrap();

    // Helper to synthesize a descending page of CF user.status rows.
    let make_page = |start_id: i64, count: usize| -> String {
        let mut items = Vec::with_capacity(count);
        for i in 0..count {
            let id = start_id - i as i64;
            items.push(format!(
                r#"{{"id":{id},"creationTimeSeconds":{ts},"programmingLanguage":"C++20","verdict":"OK","problem":{{"contestId":1999,"index":"A","name":"P{id}","rating":1200,"tags":["math"]}}}}"#,
                ts = 1_700_000_000 + id
            ));
        }
        format!(r#"{{"status":"OK","result":[{}]}}"#, items.join(","))
    };

    let requested_urls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let urls_clone = Arc::clone(&requested_urls);
    let mode = Arc::new(AtomicUsize::new(1));
    let mode_clone = Arc::clone(&mode);

    let http = Arc::new(MockHttpClient::new(move |req: &HttpRequest| {
        urls_clone.lock().unwrap().push(req.url.clone());
        let m = mode_clone.load(Ordering::SeqCst);
        if m == 1 {
            // Full sync: 1500 total submissions across 2 pages (1000 + 500).
            if req.url.contains("from=1&count=1000") {
                return Ok(ok_json(&make_page(2500, 1000)));
            }
            if req.url.contains("from=1001&count=1000") {
                return Ok(ok_json(&make_page(1500, 500)));
            }
        } else {
            // Incremental sync: 5 new submissions (2505..=2501) on top of previous 2500..=1001.
            if req.url.contains("from=1&count=1000") {
                return Ok(ok_json(&make_page(2505, 1000)));
            }
            if req.url.contains("from=1001&count=1000") {
                return Ok(ok_json(&make_page(1505, 1000)));
            }
        }
        Err(PluginError::Http(format!("unexpected URL: {}", req.url)))
    }));

    let host_ctx = HostContext {
        manifest: loaded.info.manifest.clone(),
        http_client: http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
    let oj_ctx = OjContext {
        handle: "tourist".into(),
    };

    // 1. Full sync (no cursor) fetches both pages (1000 + 500 = 1500).
    let full = client.sync_submissions(&oj_ctx, None).unwrap();
    assert_eq!(full.submissions.len(), 1500);
    assert_eq!(full.next_cursor.as_deref(), Some("2500"));
    assert_eq!(requested_urls.lock().unwrap().len(), 2);

    // 2. Incremental sync with cursor "2500" stops after page 1 (does NOT fetch from=1001).
    mode.store(2, Ordering::SeqCst);
    requested_urls.lock().unwrap().clear();
    let inc1 = client.sync_submissions(&oj_ctx, Some("2500")).unwrap();
    assert_eq!(inc1.submissions.len(), 5);
    assert_eq!(inc1.submissions[0].submission_id, "2505");
    assert_eq!(inc1.submissions[4].submission_id, "2501");
    assert_eq!(inc1.next_cursor.as_deref(), Some("2505"));
    assert_eq!(requested_urls.lock().unwrap().len(), 1);

    // 3. Incremental sync with cursor "1490" spans page 1 + page 2, then stops on page 2
    //    without fetching page 3 (from=2001).
    requested_urls.lock().unwrap().clear();
    let inc2 = client.sync_submissions(&oj_ctx, Some("1490")).unwrap();
    assert_eq!(inc2.submissions.len(), 1015); // 2505..=1491
    assert_eq!(inc2.next_cursor.as_deref(), Some("2505"));
    assert_eq!(requested_urls.lock().unwrap().len(), 2);
}

#[test]
fn atcoder_verify_rejects_nonexistent_user_and_accepts_unrated_existing_user() {
    use xcpc_plugin::{HostContext, KvStore, OjContext, OjPluginClient, SandboxLimits};

    let data_dir = TempDir::new().unwrap();
    let pm = PluginManager::new(data_dir.path());
    let loaded = pm.load_plugin("atcoder").unwrap();

    let http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        if req.url == "https://atcoder.jp/users/no_such_user_zz9/history/json" {
            return Ok(ok_json("[]"));
        }
        if req.url == "https://atcoder.jp/users/no_such_user_zz9" {
            return Ok(HttpResponse {
                status: 404,
                headers: BTreeMap::new(),
                body: "Not Found".into(),
                body_base64: None,
            });
        }
        if req.url == "https://atcoder.jp/users/fresh_unrated/history/json" {
            return Ok(ok_json("[]"));
        }
        if req.url == "https://atcoder.jp/users/fresh_unrated" {
            return Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: "<html><body>fresh_unrated</body></html>".into(),
                body_base64: None,
            });
        }
        if req.url == "https://atcoder.jp/users/chokudai/history/json" {
            return Ok(ok_json(
                r#"[{"ContestScreenName":"abc350.contest.atcoder.jp","IsRated":true,"NewRating":2850}]"#,
            ));
        }
        Err(PluginError::Http(format!("unexpected URL: {}", req.url)))
    }));

    let host_ctx = HostContext {
        manifest: loaded.info.manifest.clone(),
        http_client: http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);

    let missing = client
        .verify(&OjContext {
            handle: "no_such_user_zz9".into(),
        })
        .unwrap();
    assert!(!missing.ok);
    assert_eq!(missing.message.as_deref(), Some("未找到该 AtCoder 账号"));

    let unrated = client
        .verify(&OjContext {
            handle: "fresh_unrated".into(),
        })
        .unwrap();
    assert!(unrated.ok);
    assert_eq!(unrated.handle.as_deref(), Some("fresh_unrated"));

    let rated = client
        .verify(&OjContext {
            handle: "chokudai".into(),
        })
        .unwrap();
    assert!(rated.ok);
    assert_eq!(rated.handle.as_deref(), Some("chokudai"));
}

#[test]
fn luogu_requests_require_explicit_sync() {
    let data_dir = TempDir::new().unwrap();
    let plugin_src = TempDir::new().unwrap();
    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r#"id = "luogu"
name = "Luogu"
version = "0.1.0"
description = "Luogu sync fixture"
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["www.luogu.com.cn"]
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_src.path().join("index.js"),
        r#"
const base = "https://www.luogu.com.cn";
function fetchContests() {
  host.http.fetch({ url: base + "/contests" });
  return [];
}
function syncSummary(ctx) {
  host.http.fetch({ url: base + "/user/" + ctx.handle });
  return { handle: ctx.handle, solved_count: 1 };
}
function parseProblemUrl(url) {
  if (!url.startsWith(base + "/problem/")) return null;
  return { platform: "luogu", problem_id: "P1001", url };
}
function fetchProblem(_ctx, id) {
  host.http.fetch({ url: base + "/problem/" + id });
  return { problem_id: id, title: "A+B Problem", statement_md: "Add two integers." };
}
module.exports = { fetchContests, syncSummary, parseProblemUrl, fetchProblem };
"#,
    )
    .unwrap();
    let pm = PluginManager::new(data_dir.path());
    pm.install_from_dir(plugin_src.path()).unwrap();
    pm.trust_plugin("luogu").unwrap();

    let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);
    let http = Arc::new(MockHttpClient::new(move |req: &HttpRequest| {
        captured.lock().unwrap().push(req.url.clone());
        Ok(ok_json("[]"))
    }));
    let engine = SyncEngine::new(
        data_dir.path(),
        http,
        Arc::new(MemoryCredentialStore::new()),
    );
    pm.set_enabled("atcoder", false).unwrap();
    pm.set_enabled("codeforces", false).unwrap();

    // No configured account would ordinarily use the calendar-only path on startup.
    assert!(engine.sync_on_startup().unwrap().platforms.is_empty());
    engine.set_handle("luogu", "1234").unwrap();
    assert!(engine.sync_on_startup().unwrap().platforms.is_empty());
    let url = "https://www.luogu.com.cn/problem/P1001";
    let preview = engine.resolve_problem_url(url).unwrap().unwrap();
    assert_eq!(preview.problem_key, "P1001");
    assert!(preview.title.is_none());
    let import = engine
        .resolve_problem_url_with_statement(url)
        .unwrap()
        .unwrap();
    assert_eq!(import.problem_key, "P1001");
    assert!(import.statement_md.is_none());
    assert!(requests.lock().unwrap().is_empty());

    let report = engine.sync(&SyncOptions::default()).unwrap();
    assert!(report.platforms[0].summary_synced);
    let requests_after_sync = requests.lock().unwrap().clone();
    assert!(
        requests_after_sync
            .iter()
            .any(|url| url.ends_with("/user/1234"))
    );
    assert!(
        requests_after_sync
            .iter()
            .any(|url| url.ends_with("/contests"))
    );
}

#[test]
fn contest_sync_aggregates_without_handle_and_does_not_fake_last_synced_at() {
    let data_dir = TempDir::new().unwrap();
    let http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        let url = req.url.as_str();
        if url.contains("codeforces.com/api/user.info") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"handle":"tourist","rating":3800}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.rating") {
            return Ok(ok_json(r#"{"status":"OK","result":[]}"#));
        }
        if url.contains("codeforces.com/api/user.status") {
            return Ok(ok_json(r#"{"status":"OK","result":[]}"#));
        }
        if url.contains("codeforces.com/api/contest.list") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"id":2050,"name":"CF Round 990","phase":"BEFORE","startTimeSeconds":1800000000,"durationSeconds":7200,"type":"CF"}]}"#,
            ));
        }
        if url == "https://atcoder.jp/contests/" {
            return Ok(ok_json(
                r#"<div id="contest-table-upcoming"><table><tbody>
                    <tr><td>2026-12-01 21:00:00+0900</td><td><a href="/contests/abc400">AtCoder Beginner Contest 400</a></td><td>01:40</td></tr>
                </tbody></table></div>"#,
            ));
        }
        Err(PluginError::Http(format!("unexpected URL: {url}")))
    }));

    let engine = SyncEngine::new(
        data_dir.path(),
        http,
        Arc::new(MemoryCredentialStore::new()),
    );

    // 1. With NO handles configured: report.platforms is empty, last_synced_at stays None,
    //    yet upcoming contests from BOTH enabled plugins (CF + AtCoder) are aggregated.
    let empty_report = engine.sync(&SyncOptions::default()).unwrap();
    assert!(empty_report.platforms.is_empty());
    assert!(engine.load_config().unwrap().last_synced_at.is_none());

    let contests = engine.open_db().unwrap().list_contests().unwrap();
    assert_eq!(contests.len(), 2);
    assert!(
        contests
            .iter()
            .any(|c| c.platform == "codeforces" && c.contest_id == "2050")
    );
    assert!(
        contests
            .iter()
            .any(|c| c.platform == "atcoder" && c.contest_id == "abc400")
    );

    // 2. With only Codeforces handle configured: AtCoder contests are still aggregated,
    //    reports only lists Codeforces, and last_synced_at is updated.
    let mut cfg = SyncConfig::default();
    cfg.set_handle("codeforces", "tourist");
    engine.save_config(&cfg).unwrap();

    let cf_only_report = engine.sync_on_startup().unwrap();
    assert_eq!(cf_only_report.platforms.len(), 1);
    assert_eq!(cf_only_report.platforms[0].platform, "codeforces");
    assert!(cf_only_report.platforms[0].ok);
    assert!(engine.load_config().unwrap().last_synced_at.is_some());

    let contests_after = engine.open_db().unwrap().list_contests().unwrap();
    assert_eq!(contests_after.len(), 2);
    assert!(contests_after.iter().any(|c| c.platform == "atcoder"));

    // 3. Dedicated sync_contests(None) refreshes all enabled oj_source plugins without handles.
    let contest_reports = engine.sync_contests(None).unwrap();
    assert_eq!(contest_reports.len(), 2);
    assert!(
        contest_reports
            .iter()
            .all(|r| r.ok && r.contests_synced == 1)
    );
}

#[test]
fn ingest_problem_omits_fake_default_limits() {
    use crate::{IngestProblemRequest, ingest_problem};

    let data_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    xcpc_storage::init_workspace(ws_dir.path()).unwrap();
    let ws = xcpc_storage::Workspace::open(ws_dir.path(), false).unwrap();

    let res = ingest_problem(
        &ws,
        data_dir.path(),
        None,
        &IngestProblemRequest {
            platform: Some("codeforces".into()),
            problem_key: Some("1999A".into()),
            title: Some("A+B Again?".into()),
            rating: Some(800),
            tags: Some(vec!["math".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(res.created);

    let loaded = ws.load_problem(&res.problem_id).unwrap();
    assert_eq!(loaded.meta.title, "A+B Again?");
    assert_eq!(loaded.meta.limits.time, None);
    assert_eq!(loaded.meta.limits.memory, None);
    assert_eq!(loaded.meta.limits.input, None);
    assert_eq!(loaded.meta.limits.output, None);

    let raw_toml = std::fs::read_to_string(
        ws_dir
            .path()
            .join("problems")
            .join(&res.problem_id)
            .join("problem.toml"),
    )
    .unwrap();
    assert!(
        !raw_toml.contains("[limits]"),
        "unexpected [limits] in:\n{raw_toml}"
    );
    assert!(
        !raw_toml.contains("256MB"),
        "unexpected fake memory limit in:\n{raw_toml}"
    );
}

#[test]
fn builtin_oj_plugin_descriptions_are_plain_chinese() {
    let data_dir = TempDir::new().unwrap();
    let plugins = PluginManager::new(data_dir.path()).list_plugins().unwrap();

    let cf = plugins
        .iter()
        .find(|p| p.manifest.id == "codeforces")
        .expect("codeforces plugin present");
    assert_eq!(cf.manifest.description, "同步 Codeforces 提交与 Rating");

    let ac = plugins
        .iter()
        .find(|p| p.manifest.id == "atcoder")
        .expect("atcoder plugin present");
    assert_eq!(ac.manifest.description, "同步 AtCoder 提交与 Rating");
}

#[test]
fn failed_verification_during_sync_returns_error_and_does_not_advance_last_synced_at() {
    let data_dir = TempDir::new().unwrap();
    let http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        let url = req.url.as_str();
        if url == "https://atcoder.jp/users/no_such_user_zz9x/history/json" {
            return Ok(ok_json("[]"));
        }
        if url == "https://atcoder.jp/users/no_such_user_zz9x" {
            return Ok(HttpResponse {
                status: 404,
                headers: BTreeMap::new(),
                body: "Not Found".into(),
                body_base64: None,
            });
        }
        if url == "https://atcoder.jp/contests/" {
            return Ok(ok_json("<html></html>"));
        }
        if url.contains("codeforces.com/api/contest.list") {
            return Ok(ok_json(r#"{"status":"OK","result":[]}"#));
        }
        if url.contains("codeforces.com/api/user.info") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"handle":"tourist","rating":3800}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.rating") {
            return Ok(ok_json(r#"{"status":"OK","result":[]}"#));
        }
        if url.contains("codeforces.com/api/user.status") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[
                    {"id":2002,"creationTimeSeconds":1722961000,"programmingLanguage":"C++20","verdict":"OK","problem":{"contestId":1999,"index":"A","name":"A+B Again?","rating":800,"tags":["math"]}},
                    {"id":2001,"creationTimeSeconds":1722960500,"programmingLanguage":"C++20","verdict":"OK","problem":{"contestId":1999,"index":"B","name":"Card Game","rating":1000,"tags":["greedy"]}}
                ]}"#,
            ));
        }
        Err(PluginError::Http(format!("unexpected URL: {url}")))
    }));

    let engine = SyncEngine::new(
        data_dir.path(),
        http,
        Arc::new(MemoryCredentialStore::new()),
    );

    // 1. Configure only a non-existent AtCoder handle -> sync must report ok: false and NOT set last_synced_at.
    let mut cfg = SyncConfig::default();
    cfg.set_handle("atcoder", "no_such_user_zz9x");
    engine.save_config(&cfg).unwrap();

    let failed_report = engine.sync(&SyncOptions::default()).unwrap();
    assert_eq!(failed_report.platforms.len(), 1);
    assert_eq!(failed_report.platforms[0].platform, "atcoder");
    assert!(!failed_report.platforms[0].ok);
    assert_eq!(
        failed_report.platforms[0].error.as_deref(),
        Some("未找到该 AtCoder 账号")
    );
    assert!(
        engine.load_config().unwrap().last_synced_at.is_none(),
        "failed verification must not advance last_synced_at"
    );

    // Plugin last_error should also record the verification error.
    let plugins = engine.plugin_manager().list_plugins().unwrap();
    let ac_info = plugins.iter().find(|p| p.manifest.id == "atcoder").unwrap();
    assert_eq!(ac_info.last_error.as_deref(), Some("未找到该 AtCoder 账号"));

    // 2. Full sync on a valid Codeforces handle ignores stored cursor and advances last_synced_at.
    let mut cfg2 = SyncConfig::default();
    cfg2.set_handle("codeforces", "tourist");
    engine.save_config(&cfg2).unwrap();

    // Seed cursor at latest ID so incremental sync gets 0, while full sync re-fetches all 2.
    engine
        .plugin_manager()
        .kv_store("codeforces")
        .unwrap()
        .set("sync_cursor", serde_json::json!("2002"))
        .unwrap();

    let inc_report = engine
        .sync(&SyncOptions {
            platform: Some("codeforces".into()),
            full: false,
        })
        .unwrap();
    assert!(inc_report.platforms[0].ok);
    assert_eq!(inc_report.platforms[0].submissions_synced, 0);

    let full_report = engine
        .sync(&SyncOptions {
            platform: Some("codeforces".into()),
            full: true,
        })
        .unwrap();
    assert!(full_report.platforms[0].ok);
    assert_eq!(full_report.platforms[0].submissions_synced, 2);
    assert!(engine.load_config().unwrap().last_synced_at.is_some());
}

#[test]
fn handle_switch_and_clear_purges_old_user_db_rows_and_cursor() {
    let data_dir = TempDir::new().unwrap();
    let http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        let url = req.url.as_str();
        if url.contains("codeforces.com/api/user.info?handles=alice") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"handle":"alice","rating":2100,"maxRating":2200,"rank":"master"}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.rating?handle=alice") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"contestId":1900,"contestName":"CF 900","oldRating":2000,"newRating":2100,"rank":100,"ratingUpdateTimeSeconds":1700000000}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.status?handle=alice") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[
                    {"id":9000,"creationTimeSeconds":1700001000,"programmingLanguage":"C++20","verdict":"OK","problem":{"contestId":1900,"index":"A","name":"Alice Problem","rating":1200,"tags":["math"]}}
                ]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.info?handles=bob") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"handle":"bob","rating":1500,"maxRating":1550,"rank":"specialist"}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.rating?handle=bob") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"contestId":1800,"contestName":"CF 800","oldRating":1400,"newRating":1500,"rank":500,"ratingUpdateTimeSeconds":1690000000}]}"#,
            ));
        }
        if url.contains("codeforces.com/api/user.status?handle=bob") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[
                    {"id":500,"creationTimeSeconds":1690001000,"programmingLanguage":"C++20","verdict":"OK","problem":{"contestId":1800,"index":"A","name":"Bob Problem","rating":900,"tags":["greedy"]}}
                ]}"#,
            ));
        }
        if url.contains("codeforces.com/api/contest.list") {
            return Ok(ok_json(
                r#"{"status":"OK","result":[{"id":2050,"name":"CF Round 990","phase":"BEFORE","startTimeSeconds":1800000000,"durationSeconds":7200,"type":"CF"}]}"#,
            ));
        }
        Err(PluginError::Http(format!("unexpected URL: {url}")))
    }));

    let engine = SyncEngine::new(
        data_dir.path(),
        http,
        Arc::new(MemoryCredentialStore::new()),
    );

    // 1. Configure alice and sync.
    engine.set_handle("codeforces", "alice").unwrap();
    let rep_a = engine
        .sync(&SyncOptions {
            platform: Some("codeforces".into()),
            full: false,
        })
        .unwrap();
    assert!(rep_a.platforms[0].ok);
    assert_eq!(rep_a.platforms[0].submissions_synced, 1);
    assert_eq!(
        engine
            .plugin_manager()
            .kv_store("codeforces")
            .unwrap()
            .get("sync_cursor")
            .unwrap(),
        Some(serde_json::json!("9000"))
    );

    // 2. Switch to bob: alice's DB rows & sync_cursor must be purged immediately, while shared contests & problem_meta remain.
    engine.set_handle("codeforces", "bob").unwrap();
    {
        let db = engine.open_db().unwrap();
        assert!(db.list_accounts().unwrap().is_empty());
        assert!(
            db.list_rating_history(Some("codeforces"))
                .unwrap()
                .is_empty()
        );
        assert!(db.list_submissions(Some("codeforces")).unwrap().is_empty());
        assert_eq!(db.list_contests().unwrap().len(), 1);
        assert!(
            db.lookup_problem_meta("codeforces", "1900A")
                .unwrap()
                .is_some()
        );
    }
    assert_eq!(
        engine
            .plugin_manager()
            .kv_store("codeforces")
            .unwrap()
            .get("sync_cursor")
            .unwrap(),
        None
    );

    // 3. Sync bob (whose submission ID 500 < alice's old cursor 9000): must fetch bob's submission and not mix alice's.
    let rep_b = engine
        .sync(&SyncOptions {
            platform: Some("codeforces".into()),
            full: false,
        })
        .unwrap();
    assert!(rep_b.platforms[0].ok);
    assert_eq!(rep_b.platforms[0].submissions_synced, 1);
    {
        let db = engine.open_db().unwrap();
        let accts = db.list_accounts().unwrap();
        assert_eq!(accts.len(), 1);
        assert_eq!(accts[0].handle, "bob");
        let subs = db.list_submissions(Some("codeforces")).unwrap();
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].handle, "bob");
        assert_eq!(subs[0].submission_id, "500");
    }

    // 4. Clear handle: purges bob's DB rows & cursor while keeping shared contests.
    engine.set_handle("codeforces", "").unwrap();
    assert_eq!(engine.load_config().unwrap().handle_for("codeforces"), None);
    {
        let db = engine.open_db().unwrap();
        assert!(db.list_accounts().unwrap().is_empty());
        assert!(
            db.list_rating_history(Some("codeforces"))
                .unwrap()
                .is_empty()
        );
        assert!(db.list_submissions(Some("codeforces")).unwrap().is_empty());
        assert_eq!(db.list_contests().unwrap().len(), 1);
    }
    assert_eq!(
        engine
            .plugin_manager()
            .kv_store("codeforces")
            .unwrap()
            .get("sync_cursor")
            .unwrap(),
        None
    );
}

#[test]
fn resolve_with_statement_fetches_even_when_cached_and_persists_files() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let ws_dir = tmp.path().join("ws");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(ws_dir.join("problems")).unwrap();
    std::fs::write(ws_dir.join("workspace.toml"), "name = \"Test WS\"\n").unwrap();
    let ws = xcpc_storage::Workspace::open(&ws_dir, false).unwrap();

    // Seed cached metadata with a title so plain `resolve_problem_url` would skip `fetchProblem`.
    {
        let mut db = SyncDb::open(&data_dir).unwrap();
        db.upsert_problem_meta(&crate::CachedProblemMeta {
            platform: "atcoder".into(),
            problem_key: "abc350_a".into(),
            title: Some("Past ABCs".into()),
            url: Some("https://atcoder.jp/contests/abc350/tasks/abc350_a".into()),
            raw_rating: Some(42),
            normalized_rating: None,
            tags: Vec::new(),
            updated_at: "2026-11-30T00:00:00Z".into(),
        })
        .unwrap();
    }

    let atcoder_html = r#"<!doctype html><html><body>
      <span class="h2">A - Past ABCs</span>
      <div id="task-statement">
        <span class="lang-en">
          <div class="part"><section><h3>Problem Statement</h3><p>Check <var>S</var>.</p></section></div>
          <div class="part"><section><h3>Sample Input 1</h3><pre>ABC349</pre></section></div>
          <div class="part"><section><h3>Sample Output 1</h3><pre>Yes</pre></section></div>
        </span>
      </div>
    </body></html>"#;
    let http = Arc::new(MockHttpClient::new(move |req: &HttpRequest| {
        if req.url.contains("/contests/abc350/tasks/abc350_a") {
            Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: atcoder_html.to_string(),
                body_base64: None,
            })
        } else {
            Ok(HttpResponse {
                status: 404,
                headers: BTreeMap::new(),
                body: String::new(),
                body_base64: None,
            })
        }
    }));

    let engine = SyncEngine::new(&data_dir, http, Arc::new(MemoryCredentialStore::new()));
    let url = "https://atcoder.jp/contests/abc350/tasks/abc350_a";

    // Plain resolve hits cache without statement.
    let cached_only = engine.resolve_problem_url(url).unwrap().unwrap();
    assert_eq!(cached_only.title.as_deref(), Some("Past ABCs"));
    assert!(cached_only.statement_md.is_none());

    // `resolve_problem_url_with_statement` fetches statement_md & samples even with warm cache.
    let full = engine
        .resolve_problem_url_with_statement(url)
        .unwrap()
        .unwrap();
    assert!(full.statement_md.as_deref().unwrap().contains("Check $S$."));
    assert_eq!(full.samples.len(), 1);

    // Persist into workspace and verify files on disk.
    ws.create_problem("at-abc350-a", "Past ABCs").unwrap();
    crate::persist_resolved_statement_and_samples(
        &ws,
        "at-abc350-a",
        full.statement_md.as_deref(),
        &full.samples,
    )
    .unwrap();
    let stmt = std::fs::read_to_string(ws_dir.join("problems/at-abc350-a/statement.md")).unwrap();
    assert!(stmt.contains("Check $S$."));
    let s_in = std::fs::read_to_string(ws_dir.join("problems/at-abc350-a/samples/01.in")).unwrap();
    let s_ans =
        std::fs::read_to_string(ws_dir.join("problems/at-abc350-a/samples/01.ans")).unwrap();
    assert_eq!(s_in.trim(), "ABC349");
    assert_eq!(s_ans.trim(), "Yes");
}
