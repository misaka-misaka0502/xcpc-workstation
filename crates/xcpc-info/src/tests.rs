use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use encoding_rs::GB18030;
use url::Url;

use crate::db::InfoDb;
use crate::declarative::{
    DeclarativeExtractSpec, DeclarativeFeedSpec, DeclarativeMode, MAX_DECLARATIVE_ITEMS,
    extract_declarative_items, parse_declarative_descriptor,
};
use crate::encoding::decode_bytes;
use crate::error::InfoError;
use crate::feed::parse_feed;
use crate::fetch::{FetchOptions, FetchOutcome, Fetcher, HttpFetcher};
use crate::model::{
    ContentFormat, CustomNavInput, CustomNavPatch, FeedItemInput, FeedQuery, LocalizedText,
    NavCategoryInput, NavEntryInput, NavLayout, NavPayloadInput, NavQuery, SourceKind, SyncStatus,
};
use crate::nav::{MAX_NAV_CATEGORIES, MAX_NAV_ENTRIES, parse_nav_manifest};
use crate::opml::{export_opml, parse_opml};
use crate::sanitize::{SUMMARY_MAX_CHARS, build_summary, sanitize_content};
use crate::security::{
    MAX_DECLARATIVE_DESCRIPTOR_BYTES, MAX_DECLARATIVE_RESPONSE_BYTES, MAX_NAV_BYTES,
    MAX_OPML_BYTES, compute_stable_item_key, normalize_url_for_dedup, sha256_hex,
    validate_external_url, validate_source_url,
};
use crate::service::InfoService;

// ---------------------------------------------------------------------------
// 1. Security & URL guardrails
// ---------------------------------------------------------------------------

#[test]
fn url_security_guardrails() {
    assert!(validate_source_url("https://codeforces.com/rss").is_ok());
    assert!(validate_source_url("http://127.0.0.1:8080/feed.xml").is_ok());
    assert!(validate_source_url("http://localhost:3000/nav.toml").is_ok());
    assert!(validate_source_url("http://[::1]:9000/feed").is_ok());

    assert!(validate_source_url("http://example.com/rss").is_err());
    assert!(validate_source_url("file:///etc/passwd").is_err());
    assert!(validate_source_url("javascript:alert(1)").is_err());
    assert!(validate_source_url("data:text/html,hi").is_err());

    assert!(validate_external_url("http://acm.hdu.edu.cn/").is_ok());
    assert!(validate_external_url("https://icpc.global/").is_ok());
    assert!(validate_external_url("file:///tmp/a").is_err());
    assert!(validate_external_url("javascript:void(0)").is_err());
    assert!(validate_external_url("data:image/png;base64,abc").is_err());
    assert!(validate_external_url("shell://open").is_err());
}

#[test]
fn url_normalization_and_three_tier_dedup_keys() {
    let norm = normalize_url_for_dedup(
        "https://example.com/post/42/?utm_source=rss&id=7&utm_medium=feed#section",
    )
    .unwrap();
    assert_eq!(norm, "https://example.com/post/42/?id=7");

    // Tier 1: guid wins
    let k1 = compute_stable_item_key(
        Some("guid-123"),
        "https://example.com/a",
        "Title",
        Some(100),
        "sum",
    );
    assert_eq!(k1, "guid-123");

    // Tier 2: normalized URL strips utm_*
    let k2a = compute_stable_item_key(
        None,
        "https://example.com/post/1?utm_source=twitter&p=2",
        "Title A",
        Some(100),
        "sum",
    );
    let k2b = compute_stable_item_key(
        Some("  "),
        "https://example.com/post/1?p=2&utm_campaign=fall#top",
        "Title B",
        Some(200),
        "other",
    );
    assert_eq!(k2a, k2b);
    assert!(k2a.starts_with("url:"));

    // Tier 3: fallback hash when URL is non-http (defensive)
    let k3 = compute_stable_item_key(None, "invalid", "Hello", Some(1700000000), "sum");
    assert!(k3.starts_with("hash:"));
}

// ---------------------------------------------------------------------------
// 2. Tier-1 Parsers: RSS 2.0, Atom 1.0, JSON Feed 1.1, GBK/GB18030
// ---------------------------------------------------------------------------

#[test]
fn parse_rss2_with_cdata_relative_links_and_gbk_encoding() {
    let rss_utf8 = r#"<?xml version="1.0" encoding="gb18030"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel>
    <title>全国赛公告</title>
    <link>https://ccpc.io/</link>
    <item>
      <title><![CDATA[2026 CCPC 网络赛通知 &amp; 须知]]></title>
      <link>/news/2026-online</link>
      <guid>ccpc-2026-online</guid>
      <dc:creator>CCPC 组委会</dc:creator>
      <pubDate>Mon, 15 Jan 2026 12:30:00 GMT</pubDate>
      <category>CCPC</category>
      <description>简短摘要</description>
      <content:encoded><![CDATA[<p>详情见 <a href="/rules">规则页</a></p>]]></content:encoded>
    </item>
    <item>
      <title>Bad Link Item</title>
      <link>javascript:alert(1)</link>
    </item>
  </channel>
</rss>"#;

    let (gbk_bytes, _, _) = GB18030.encode(rss_utf8);
    let decoded = decode_bytes(&gbk_bytes, Some("application/xml"));
    assert!(decoded.contains("全国赛公告"));

    let parsed = parse_feed(&gbk_bytes, Some("application/rss+xml"), None).unwrap();
    assert_eq!(parsed.title.as_deref(), Some("全国赛公告"));
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(parsed.warnings.len(), 1);

    let item = &parsed.items[0];
    assert_eq!(item.id.as_deref(), Some("ccpc-2026-online"));
    assert_eq!(item.title, "2026 CCPC 网络赛通知 &amp; 须知");
    assert_eq!(item.url, "https://ccpc.io/news/2026-online");
    assert_eq!(item.author.as_deref(), Some("CCPC 组委会"));
    assert!(item.published_at.is_some());
    assert_eq!(item.tags, vec!["CCPC"]);
    assert!(item.content.as_deref().unwrap().contains("/rules"));
}

#[test]
fn parse_rss2_entity_escaped_html_description_and_title_entities() {
    // The most common RSS 2.0 form: HTML body entity-escaped inside <description>.
    let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Tom &amp; Jerry&#39;s Blog</title><link>https://example.com/</link>
<item>
  <title>Segment Tree &amp; Li Chao &#x2014; Notes</title>
  <link>https://example.com/p/1</link>
  <guid>p1</guid>
  <description>&lt;h2&gt;Heading&lt;/h2&gt;&lt;p&gt;Body with &lt;code&gt;a &amp;amp;&amp;amp; b&lt;/code&gt;.&lt;/p&gt;&lt;pre&gt;&lt;code&gt;#include &amp;lt;bits/stdc++.h&amp;gt;&lt;/code&gt;&lt;/pre&gt;</description>
</item>
</channel></rss>"#;
    let parsed = parse_feed(rss.as_bytes(), Some("application/rss+xml"), None).unwrap();
    assert_eq!(parsed.title.as_deref(), Some("Tom & Jerry's Blog"));
    let item = &parsed.items[0];
    assert_eq!(item.title, "Segment Tree & Li Chao — Notes");
    let html = item.content.as_deref().unwrap();
    assert!(html.starts_with("<h2>Heading</h2><p>"), "{html}");
    assert!(html.contains("<code>a &amp;&amp; b</code>"), "{html}");
    assert!(html.contains("#include &lt;bits/stdc++.h&gt;"), "{html}");
}

#[test]
fn parse_atom1_feed() {
    let atom = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>CP Blog</title>
  <link href="https://blog.example.com/" rel="alternate" />
  <entry>
    <id>tag:blog.example.com,2026:post-1</id>
    <title>Segment Tree Beats</title>
    <link href="https://blog.example.com/self" rel="self" />
    <link href="/posts/seg-beats" rel="alternate" />
    <author><name>jiry_2</name></author>
    <updated>2026-02-10T08:00:00Z</updated>
    <category term="data-structures" />
    <summary>Short intro to Ji-driver segment tree.</summary>
    <content type="html">&lt;p&gt;Complexity is $O(n \log^2 n)$.&lt;/p&gt;</content>
  </entry>
</feed>"#;

    let parsed = parse_feed(atom.as_bytes(), Some("application/atom+xml"), None).unwrap();
    assert_eq!(parsed.title.as_deref(), Some("CP Blog"));
    assert_eq!(parsed.items.len(), 1);
    let item = &parsed.items[0];
    assert_eq!(item.id.as_deref(), Some("tag:blog.example.com,2026:post-1"));
    assert_eq!(item.url, "https://blog.example.com/posts/seg-beats");
    assert_eq!(item.author.as_deref(), Some("jiry_2"));
    assert_eq!(item.tags, vec!["data-structures"]);
    assert_eq!(item.content_format, ContentFormat::Html);
}

#[test]
fn parse_json_feed_1_1() {
    let json_feed = r#"{
        "version": "https://jsonfeed.org/version/1.1",
        "title": "XCPC News",
        "home_page_url": "https://xcpc.example.org",
        "items": [
            {
                "id": "jf-1",
                "url": "/posts/wf-2026",
                "title": "World Finals 2026",
                "content_html": "<p>Hello <b>ICPC</b></p>",
                "date_published": "2026-03-01T10:00:00Z",
                "authors": [{"name": "Staff"}],
                "tags": ["icpc", "wf"]
            }
        ]
    }"#;

    let parsed = parse_feed(json_feed.as_bytes(), Some("application/feed+json"), None).unwrap();
    assert_eq!(parsed.title.as_deref(), Some("XCPC News"));
    assert_eq!(parsed.items.len(), 1);
    let item = &parsed.items[0];
    assert_eq!(item.id.as_deref(), Some("jf-1"));
    assert_eq!(item.url, "https://xcpc.example.org/posts/wf-2026");
    assert_eq!(item.author.as_deref(), Some("Staff"));
    assert_eq!(item.tags, vec!["icpc", "wf"]);
}

// ---------------------------------------------------------------------------
// 3. OPML 2.0 Import & Export
// ---------------------------------------------------------------------------

#[test]
fn opml_import_dedup_validation_and_export_native_only() {
    let opml = r#"<?xml version="1.0" encoding="UTF-8"?>
<opml version="2.0">
  <head><title>Subs</title></head>
  <body>
    <outline text="Blogs">
      <outline type="rss" text="CF Blog" xmlUrl="https://codeforces.com/rss" />
      <outline type="rss" text="CF Blog Dup" xmlUrl="https://codeforces.com/rss" />
      <outline type="rss" text="Local Dev" xmlUrl="http://127.0.0.1:8080/feed.xml" />
      <outline type="rss" text="Insecure" xmlUrl="http://insecure.example.com/rss" />
    </outline>
  </body>
</opml>"#;

    let parsed = parse_opml(opml.as_bytes()).unwrap();
    assert_eq!(parsed.outlines.len(), 2);
    assert_eq!(parsed.skipped_duplicates, 1);
    assert_eq!(parsed.warnings.len(), 1);

    // Oversized OPML rejected
    let huge = vec![b' '; MAX_OPML_BYTES + 1];
    assert!(matches!(
        parse_opml(&huge),
        Err(InfoError::PayloadTooLarge { .. })
    ));

    // Export only native feed_url sources
    let svc = InfoService::open_in_memory().unwrap();
    let report = svc.import_opml_bytes(opml.as_bytes()).unwrap();
    assert_eq!(report.added.len(), 2);
    svc.upsert_plugin_source(
        "official-feeds",
        "cf",
        SourceKind::PluginFeed,
        "Plugin Feed",
        None,
        true,
    )
    .unwrap();
    svc.add_nav_source("https://example.com/nav.toml", Some("Nav"), None)
        .unwrap();

    let exported = svc.export_opml_string(Some("My Feeds")).unwrap();
    assert!(exported.contains("https://codeforces.com/rss"));
    assert!(exported.contains("http://127.0.0.1:8080/feed.xml"));
    assert!(!exported.contains("Plugin Feed"));
    assert!(!exported.contains("nav.toml"));

    // Re-importing the same OPML skips all as duplicates
    let report2 = svc.import_opml_bytes(opml.as_bytes()).unwrap();
    assert_eq!(report2.added.len(), 0);
    assert!(report2.skipped_duplicates >= 2);

    // Direct export_opml helper sanity
    let all = svc.list_sources(None, false).unwrap();
    let exported2 = export_opml(&all, "Direct");
    assert!(exported2.contains("<title>Direct</title>"));
}

// ---------------------------------------------------------------------------
// 4. Navigation Manifest (TOML / JSON) & Guardrails
// ---------------------------------------------------------------------------

#[test]
fn nav_manifest_toml_json_and_guardrails() {
    let toml_manifest = r#"
schema_version = 1
name = { zh = "XCPC 资源导航", en = "XCPC Resources" }

[[categories]]
id = "oj"
name = { zh = "评测平台", en = "Online Judges" }
order = 10

[[entries]]
id = "cf"
category = "oj"
title = "Codeforces"
url = "https://codeforces.com"
description = { zh = "算法竞赛平台", en = "Competitive programming platform" }
tags = ["contest", "rating"]

[[entries]]
id = "bad"
category = "oj"
title = "XSS"
url = "javascript:alert(1)"
"#;

    let parsed = parse_nav_manifest(toml_manifest.as_bytes(), Some("toml")).unwrap();
    assert_eq!(parsed.name.resolve("zh"), "XCPC 资源导航");
    assert_eq!(parsed.name.resolve("en"), "XCPC Resources");
    assert_eq!(parsed.payload.categories.len(), 1);
    assert_eq!(parsed.payload.entries.len(), 1);
    assert_eq!(parsed.warnings.len(), 1);

    // JSON equivalent
    let json_manifest = r#"{
        "schema_version": 1,
        "name": "Simple Nav",
        "categories": [{"id": "tools", "name": "Tools", "order": 1}],
        "entries": [{"id": "oiwiki", "category": "tools", "title": "OI Wiki", "url": "https://oi-wiki.org"}]
    }"#;
    let parsed_json = parse_nav_manifest(json_manifest.as_bytes(), Some("json")).unwrap();
    assert_eq!(parsed_json.payload.entries.len(), 1);

    // Duplicate entry ID rejected
    let dup_id = r#"
schema_version = 1
name = "Dup"
[[entries]]
id = "same"
category = "oj"
title = "A"
url = "https://a.example.com"
[[entries]]
id = "same"
category = "oj"
title = "B"
url = "https://b.example.com"
"#;
    assert!(matches!(
        parse_nav_manifest(dup_id.as_bytes(), None),
        Err(InfoError::Validation(_))
    ));

    // > 64 categories rejected
    let mut too_many_cats = String::from("schema_version = 1\nname = \"Many\"\n");
    for i in 0..=MAX_NAV_CATEGORIES {
        too_many_cats.push_str(&format!("[[categories]]\nid = \"c{i}\"\nname = \"C{i}\"\n"));
    }
    assert!(matches!(
        parse_nav_manifest(too_many_cats.as_bytes(), None),
        Err(InfoError::Validation(_))
    ));

    // > 1000 entries rejected
    let mut too_many_entries = String::from("schema_version = 1\nname = \"Many\"\n");
    for i in 0..=MAX_NAV_ENTRIES {
        too_many_entries.push_str(&format!(
            "[[entries]]\nid = \"e{i}\"\ncategory = \"oj\"\ntitle = \"E{i}\"\nurl = \"https://e{i}.example.com\"\n"
        ));
    }
    assert!(matches!(
        parse_nav_manifest(too_many_entries.as_bytes(), None),
        Err(InfoError::Validation(_))
    ));

    // > 2 MiB rejected
    let oversized = vec![b' '; MAX_NAV_BYTES + 1];
    assert!(matches!(
        parse_nav_manifest(&oversized, None),
        Err(InfoError::PayloadTooLarge { .. })
    ));
}

// ---------------------------------------------------------------------------
// 5. Tier-2 Declarative Feed Extractor (HTML + JSON + Guardrails)
// ---------------------------------------------------------------------------

#[test]
fn declarative_html_and_json_extraction_and_guardrails() {
    let html_desc = r#"
schema_version = 1
id = "qoj-announcements"
name = { zh = "QOJ 公告", en = "QOJ Announcements" }
url = "https://qoj.ac/"
mode = "html"
ttl_seconds = 3600

[extract]
item_selector = "table.table tbody tr"
title = "td:nth-child(1) a"
url = "td:nth-child(1) a@href"
published_at = "td:nth-child(2)"
summary = "td:nth-child(3)"
"#;
    let spec = parse_declarative_descriptor(html_desc.as_bytes(), Some("toml")).unwrap();
    assert_eq!(spec.mode, DeclarativeMode::Html);

    let html_body = r#"
<html><body>
<table class="table"><tbody>
  <tr>
    <td><a href="/blog/101">Universal Cup Stage 5</a></td>
    <td>2026-04-01</td>
    <td>Mirror opens Saturday</td>
  </tr>
  <tr>
    <td><a href="javascript:evil()">Bad Row</a></td>
    <td>2026-04-02</td>
    <td>Should skip</td>
  </tr>
</tbody></table>
</body></html>"#;

    let (items, warnings) = extract_declarative_items(&spec, html_body.as_bytes(), None).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(warnings.len(), 1);
    assert_eq!(items[0].title, "Universal Cup Stage 5");
    assert_eq!(items[0].url, "https://qoj.ac/blog/101");
    assert!(items[0].published_at.is_some());
    assert_eq!(items[0].summary.as_deref(), Some("Mirror opens Saturday"));

    // JSON mode with dot-separated path & 100-item cap
    let json_spec = DeclarativeFeedSpec {
        schema_version: 1,
        id: "xcpc-news".to_string(),
        name: LocalizedText::plain("XCPC News"),
        url: "https://xcpc.link/home-news.json".to_string(),
        mode: DeclarativeMode::Json,
        ttl_seconds: 1800,
        extract: DeclarativeExtractSpec {
            item_selector: "data.items".to_string(),
            title: "meta.title".to_string(),
            url: "link".to_string(),
            published_at: Some("ts".to_string()),
            summary: Some("desc".to_string()),
        },
    };

    let mut json_entries = Vec::new();
    for i in 0..120 {
        json_entries.push(serde_json::json!({
            "meta": { "title": format!("Item {i}") },
            "link": format!("/news/{i}"),
            "ts": 1700000000 + i,
            "desc": format!("Summary {i}")
        }));
    }
    let json_body = serde_json::json!({ "data": { "items": json_entries } }).to_string();
    let (json_items, _) =
        extract_declarative_items(&json_spec, json_body.as_bytes(), Some("application/json"))
            .unwrap();
    assert_eq!(json_items.len(), MAX_DECLARATIVE_ITEMS);
    assert_eq!(json_items[0].url, "https://xcpc.link/news/0");

    // Guardrails: descriptor > 256 KiB rejected
    let big_desc = vec![b' '; MAX_DECLARATIVE_DESCRIPTOR_BYTES + 1];
    assert!(matches!(
        parse_declarative_descriptor(&big_desc, None),
        Err(InfoError::PayloadTooLarge { .. })
    ));

    // Guardrails: response > 2 MiB rejected
    let big_resp = vec![b' '; MAX_DECLARATIVE_RESPONSE_BYTES + 1];
    assert!(matches!(
        extract_declarative_items(&spec, &big_resp, None),
        Err(InfoError::PayloadTooLarge { .. })
    ));

    // Guardrails: non-HTTPS URL rejected
    let insecure_desc = html_desc.replace("https://qoj.ac/", "http://qoj.ac/");
    assert!(matches!(
        parse_declarative_descriptor(insecure_desc.as_bytes(), None),
        Err(InfoError::InvalidUrl(_))
    ));
}

// ---------------------------------------------------------------------------
// 6. HTML Sanitization -> Markdown (XSS, Images, Math, Relative URLs, Summary)
// ---------------------------------------------------------------------------

#[test]
fn html_sanitization_xss_images_math_and_relative_urls() {
    let base = Url::parse("https://blog.example.com/posts/123").unwrap();
    let dirty_html = r#"
<h2 onclick="steal()">Editorial</h2>
<p>Check <a href="../problems/A" onmouseover="evil()">Problem A</a> and <a href="javascript:alert(1)">bad link</a>.</p>
<p>Inline math $a^2 + b^2 = c^2$ and <script type="math/tex">O(n \log n)</script>.</p>
<script type="math/tex; mode=display">\sum_{i=1}^n i = \frac{n(n+1)}{2}</script>
<script>alert('xss')</script>
<style>body { display: none; }</style>
<iframe src="https://evil.example.com"></iframe>
<svg><onload></onload></svg>
<form action="/steal"><input type="text"/><button>Go</button></form>
<img src="/assets/tree.png" alt="Segment Tree" />
<img src="https://cdn.example.org/pic.jpg" />
<img src="data:image/svg+xml,<svg onload=alert(1)>" alt="bad" />
<pre><code class="language-cpp">int main() { return 0; }</code></pre>
<table><thead><tr><th>Algo</th><th>Time</th></tr></thead><tbody><tr><td>DFS</td><td>O(V+E)</td></tr></tbody></table>
"#;

    let md = sanitize_content(dirty_html, ContentFormat::Html, Some(&base));

    assert!(md.contains("## Editorial"));
    assert!(md.contains("[Problem A](https://blog.example.com/problems/A)"));
    assert!(md.contains("bad link"));
    assert!(!md.contains("javascript:"));
    assert!(!md.contains("alert('xss')"));
    assert!(!md.contains("onclick"));
    assert!(!md.contains("display: none"));
    assert!(!md.contains("iframe"));
    assert!(!md.contains("<form"));
    assert!(!md.contains("data:image"));

    // Math preserved
    assert!(md.contains("$a^2 + b^2 = c^2$"));
    assert!(md.contains(r"$O(n \log n)$"));
    assert!(md.contains(r"\sum_{i=1}^n i = \frac{n(n+1)}{2}"));

    // Images kept as Markdown images with resolved URLs (the reader shows placeholder cards)
    assert!(md.contains("![Segment Tree](<https://blog.example.com/assets/tree.png>)"));
    assert!(md.contains("![](<https://cdn.example.org/pic.jpg>)"));

    // Code block with language preserved
    assert!(md.contains("```cpp\nint main() { return 0; }\n```"));

    // Table preserved
    assert!(md.contains("| Algo | Time |"));
    assert!(md.contains("| DFS | O(V+E) |"));

    // Markdown mode sanitization strips script/iframe/javascript links & degrades images
    let dirty_md = "Hello <script>evil()</script> [click](javascript:alert(1)) ![cap](/img.png)";
    let clean_md = sanitize_content(dirty_md, ContentFormat::Markdown, Some(&base));
    assert!(!clean_md.contains("script"));
    assert!(!clean_md.contains("javascript:"));
    assert!(clean_md.contains("click"));
    assert!(clean_md.contains("![cap](<https://blog.example.com/img.png>)"));

    // Text mode escapes markdown metacharacters
    let escaped = sanitize_content("*bold* [link] <tag>", ContentFormat::Text, None);
    assert!(escaped.contains("\\*bold\\*"));

    // 180-char plain-text summary fallback
    let long_body = format!("```cpp\nignored_code();\n```\n\n{}", "A".repeat(250));
    let summary = build_summary(None, &long_body, None);
    assert!(!summary.contains("ignored_code"));
    assert!(summary.chars().count() <= SUMMARY_MAX_CHARS + 1); // +1 for ellipsis
    assert!(summary.ends_with('…'));
}

// ---------------------------------------------------------------------------
// 7. Network Fetcher (304, No Referer, Hop-by-hop Redirect, Size Cap)
// ---------------------------------------------------------------------------

fn spawn_one_shot_http_server(
    responses: Vec<String>,
) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let recorded_clone = Arc::clone(&recorded);

    let handle = thread::spawn(move || {
        for resp in responses {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]).into_owned();
                recorded_clone.lock().unwrap().push(req_str);
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    (
        format!("http://127.0.0.1:{}", addr.port()),
        recorded,
        handle,
    )
}

#[test]
fn http_fetcher_conditional_get_no_referer_and_redirect_guardrails() {
    let fetcher = HttpFetcher::new();

    // 1. Conditional GET -> 304 Not Modified, verifies headers & absence of Referer
    let (base, recorded, handle) = spawn_one_shot_http_server(vec![
        "HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_string(),
    ]);
    let out = fetcher
        .fetch(
            &format!("{base}/feed.xml"),
            &FetchOptions {
                etag: Some("\"v1\"".to_string()),
                last_modified: Some("Mon, 01 Jan 2026 00:00:00 GMT".to_string()),
                max_bytes: 1024,
            },
        )
        .unwrap();
    handle.join().unwrap();
    assert!(matches!(out, FetchOutcome::NotModified { .. }));
    let req = &recorded.lock().unwrap()[0];
    let req_lower = req.to_ascii_lowercase();
    assert!(req_lower.contains("if-none-match: \"v1\""));
    assert!(req_lower.contains("if-modified-since: mon, 01 jan 2026 00:00:00 gmt"));
    assert!(!req_lower.contains("referer:"));

    // 2. Redirect to non-HTTPS non-loopback rejected
    let (base2, _, handle2) = spawn_one_shot_http_server(vec![
        "HTTP/1.1 302 Found\r\nLocation: http://evil.example.com/feed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_string(),
    ]);
    let err = fetcher.fetch(
        &format!("{base2}/start"),
        &FetchOptions {
            etag: None,
            last_modified: None,
            max_bytes: 1024,
        },
    );
    handle2.join().unwrap();
    assert!(matches!(err, Err(InfoError::InvalidUrl(_))));

    // 3. Oversized body rejected
    let big_body = "x".repeat(200);
    let (base3, _, handle3) = spawn_one_shot_http_server(vec![format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        big_body.len(),
        big_body
    )]);
    let err = fetcher.fetch(
        &format!("{base3}/big"),
        &FetchOptions {
            etag: None,
            last_modified: None,
            max_bytes: 100,
        },
    );
    handle3.join().unwrap();
    assert!(matches!(err, Err(InfoError::PayloadTooLarge { .. })));

    // 4. More than 5 redirect hops rejected
    let (base4, _, handle4) = spawn_one_shot_http_server(
        (1..=6)
            .map(|i| {
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: /hop{i}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
            })
            .collect(),
    );
    let err = fetcher.fetch(
        &format!("{base4}/hop0"),
        &FetchOptions {
            etag: None,
            last_modified: None,
            max_bytes: 1024,
        },
    );
    handle4.join().unwrap();
    assert!(matches!(err, Err(InfoError::Http(msg)) if msg.contains("too many redirects")));
}

#[test]
fn local_nav_file_and_declarative_source_sync_all() {
    let dir = tempfile::tempdir().unwrap();
    let nav_path = dir.path().join("local-nav.toml");
    std::fs::write(
        &nav_path,
        r#"
schema_version = 1
name = "Local Nav"
[[categories]]
id = "algo"
name = "Algorithms"
order = 1
[[entries]]
id = "cp-algo"
category = "algo"
title = "CP-Algorithms"
url = "https://cp-algorithms.com"
"#,
    )
    .unwrap();

    let json_body = serde_json::json!({
        "items": [
            { "title": "Contest 1", "url": "/c/1", "date": "2026-05-01" }
        ]
    })
    .to_string();
    let mock = Arc::new(MockFetcher::new(vec![Ok(FetchOutcome::Ok {
        body: json_body.as_bytes().to_vec(),
        body_hash: sha256_hex(json_body.as_bytes()),
        content_type: Some("application/json".to_string()),
        etag: None,
        last_modified: None,
        final_url: "https://example.org/news.json".to_string(),
    })]));

    let db = InfoDb::open_in_memory().unwrap();
    let mut svc = InfoService::with_fetcher(db, mock);

    svc.add_nav_source(nav_path.to_str().unwrap(), Some("Local Nav"), None)
        .unwrap();
    svc.add_declarative_feed(
        &DeclarativeFeedSpec {
            schema_version: 1,
            id: "news".to_string(),
            name: LocalizedText::plain("News"),
            url: "https://example.org/news.json".to_string(),
            mode: DeclarativeMode::Json,
            ttl_seconds: 1800,
            extract: DeclarativeExtractSpec {
                item_selector: "items".to_string(),
                title: "title".to_string(),
                url: "url".to_string(),
                published_at: Some("date".to_string()),
                summary: None,
            },
        },
        None,
    )
    .unwrap();

    let results = svc.sync_all(false).unwrap();
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r.status == SyncStatus::Updated));

    let items = svc.list_items(&FeedQuery::default()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].url, "https://example.org/c/1");

    let nav = svc.list_nav(&NavQuery::default()).unwrap();
    assert_eq!(nav.categories.len(), 1);
    assert_eq!(nav.categories[0].entries[0].title, "CP-Algorithms");
}

// ---------------------------------------------------------------------------
// 8. InfoService: 304, Hash-Skip, Backoff, Retention, FTS5, Nav & Plugin Lifecycle
// ---------------------------------------------------------------------------

struct MockFetcher {
    outcomes: Mutex<VecDeque<crate::error::Result<FetchOutcome>>>,
}

impl MockFetcher {
    fn new(items: Vec<crate::error::Result<FetchOutcome>>) -> Self {
        Self {
            outcomes: Mutex::new(VecDeque::from(items)),
        }
    }
}

impl Fetcher for MockFetcher {
    fn fetch(&self, _url: &str, _opts: &FetchOptions) -> crate::error::Result<FetchOutcome> {
        self.outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(InfoError::Http("no mock response left".to_string())))
    }
}

#[test]
fn luogu_icons_do_not_trigger_background_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let fetcher = Arc::new(MockFetcher::new(vec![Err(InfoError::Http(
        "unexpected icon request".to_string(),
    ))]));
    let store = crate::FaviconStore::new(tmp.path(), fetcher.clone());

    for req in [
        crate::IconRequest::Page("https://www.luogu.com.cn/problem/P1001".into()),
        crate::IconRequest::Image("https://cdn.luogu.com.cn/favicon.ico".into()),
    ] {
        assert!(!store.needs_resolve(&req));
        assert!(store.resolve(&req).is_none());
    }
    assert_eq!(fetcher.outcomes.lock().unwrap().len(), 1);
}

#[test]
fn sync_304_hash_skip_backoff_and_force_bypass() {
    let rss_body = br#"<?xml version="1.0"?>
<rss version="2.0"><channel><title>T</title><link>https://example.com</link>
<item><guid>g1</guid><title>First Post</title><link>https://example.com/1</link><description>Hello FTS5 world</description></item>
</channel></rss>"#
        .to_vec();
    let hash = sha256_hex(&rss_body);

    let mock = Arc::new(MockFetcher::new(vec![
        // 1st sync: 200 OK
        Ok(FetchOutcome::Ok {
            body: rss_body.clone(),
            body_hash: hash.clone(),
            content_type: Some("application/rss+xml".to_string()),
            etag: Some("\"e1\"".to_string()),
            last_modified: None,
            final_url: "https://example.com/rss".to_string(),
        }),
        // 2nd sync (forced): 304 Not Modified
        Ok(FetchOutcome::NotModified {
            etag: Some("\"e1\"".to_string()),
            last_modified: None,
        }),
        // 3rd sync (forced): 200 OK with identical body hash -> UnchangedHash
        Ok(FetchOutcome::Ok {
            body: rss_body,
            body_hash: hash,
            content_type: Some("application/rss+xml".to_string()),
            etag: Some("\"e2\"".to_string()),
            last_modified: None,
            final_url: "https://example.com/rss".to_string(),
        }),
        // 4th sync (forced): network error -> sets backoff
        Err(InfoError::Http("timeout".to_string())),
        // 5th sync (forced): succeeds and resets failure counter
        Ok(FetchOutcome::NotModified {
            etag: Some("\"e2\"".to_string()),
            last_modified: None,
        }),
    ]));

    let db = InfoDb::open_in_memory().unwrap();
    let mut svc = InfoService::with_fetcher(db, mock);
    let src = svc
        .add_feed_source("https://example.com/rss", Some("Example"), Some(1800))
        .unwrap();

    // 1. Initial sync updates
    let r1 = svc.sync_source(&src.id, false).unwrap();
    assert_eq!(r1.status, SyncStatus::Updated);
    assert_eq!(r1.items_upserted, 1);

    // Immediately syncing without force -> SkippedCooldown
    let r_cool = svc.sync_source(&src.id, false).unwrap();
    assert_eq!(r_cool.status, SyncStatus::SkippedCooldown);

    // 2. Forced sync -> 304
    let r2 = svc.sync_source(&src.id, true).unwrap();
    assert_eq!(r2.status, SyncStatus::NotModified);

    // 3. Forced sync -> UnchangedHash
    let r3 = svc.sync_source(&src.id, true).unwrap();
    assert_eq!(r3.status, SyncStatus::UnchangedHash);

    // 4. Forced sync -> Error + exponential backoff
    let r4 = svc.sync_source(&src.id, true).unwrap();
    assert_eq!(r4.status, SyncStatus::Error);
    let updated_src = svc.get_source(&src.id).unwrap().unwrap();
    assert_eq!(updated_src.consecutive_failures, 1);
    assert!(updated_src.next_retry_at.is_some());
    assert!(updated_src.last_error.is_some());

    // Without force during backoff -> SkippedCooldown
    let r_backoff = svc.sync_source(&src.id, false).unwrap();
    assert_eq!(r_backoff.status, SyncStatus::SkippedCooldown);

    // 5. Force bypasses backoff and clears failure state
    let r5 = svc.sync_source(&src.id, true).unwrap();
    assert_eq!(r5.status, SyncStatus::NotModified);
    let recovered = svc.get_source(&src.id).unwrap().unwrap();
    assert_eq!(recovered.consecutive_failures, 0);
    assert!(recovered.last_error.is_none());
    assert!(recovered.next_retry_at.is_none());
}

#[test]
fn retention_preserves_starred_items_and_upsert_preserves_state_and_fts5() {
    let db = InfoDb::open_in_memory().unwrap();
    assert_eq!(db.schema_version().unwrap(), crate::SCHEMA_VERSION);
    let mut svc =
        InfoService::with_fetcher(db, Arc::new(HttpFetcher::new())).with_retention_limit(5);

    let src = svc
        .upsert_plugin_source(
            "test-plugin",
            "news",
            SourceKind::PluginFeed,
            "Test Plugin Feed",
            None,
            true,
        )
        .unwrap();

    // Insert 3 initial items
    let initial: Vec<FeedItemInput> = (1..=3)
        .map(|i| FeedItemInput {
            id: Some(format!("id-{i}")),
            title: format!("Article {i}"),
            url: format!("https://example.com/article/{i}"),
            author: None,
            published_at: Some(1_700_000_000 + i),
            summary: Some(format!("Unique keyword alpha{i}")),
            content: Some(format!("<p>Body for article {i}</p>")),
            content_format: ContentFormat::Html,
            tags: vec!["tag".to_string()],
        })
        .collect();
    svc.ingest_plugin_feed(&src.id, &initial).unwrap();

    // Star the oldest item (id-1) and mark id-2 read
    let oldest_id = format!("{}::id-1", src.id);
    let second_id = format!("{}::id-2", src.id);
    assert!(svc.toggle_starred(&oldest_id).unwrap());
    assert!(svc.mark_read(&second_id, true).unwrap());

    // Ingest 10 newer items (including updated id-1 and id-2) -> retention limit 5
    let batch2: Vec<FeedItemInput> = (1..=10)
        .map(|i| FeedItemInput {
            id: Some(format!("id-{i}")),
            title: format!("Article {i} Updated"),
            url: format!("https://example.com/article/{i}"),
            author: None,
            published_at: Some(1_700_000_000 + i),
            summary: Some(format!("Updated keyword beta{i}")),
            content: Some(format!("<p>Updated body {i}</p>")),
            content_format: ContentFormat::Html,
            tags: vec!["icpc".to_string()],
        })
        .collect();
    let res = svc.ingest_plugin_feed(&src.id, &batch2).unwrap();
    assert_eq!(res.items_upserted, 10);
    assert_eq!(res.items_pruned, 4); // 9 unstarred items -> keep 5, prune 4

    // Starred oldest item MUST survive pruning and retain is_starred = true
    let oldest = svc.get_item(&oldest_id).unwrap().unwrap();
    assert!(oldest.is_starred);
    assert_eq!(oldest.title, "Article 1 Updated");

    // FTS5 search finds updated content and does not match pruned items
    let found = svc
        .list_items(&FeedQuery {
            query: Some("beta10".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].external_id, "id-10");

    // Disable plugin keeps starred item
    svc.set_plugin_enabled("test-plugin", false).unwrap();
    assert!(!svc.get_source(&src.id).unwrap().unwrap().enabled);
    assert!(svc.get_item(&oldest_id).unwrap().is_some());

    // Uninstall plugin removes unstarred items but preserves starred item
    svc.uninstall_plugin_sources("test-plugin").unwrap();
    let remaining = svc.list_items(&FeedQuery::default()).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, oldest_id);
    assert!(remaining[0].is_starred);
}

#[test]
fn nav_aggregation_pins_custom_nav_and_plugin_nav_uninstall() {
    let mut svc = InfoService::open_in_memory().unwrap();
    let src = svc
        .upsert_plugin_source(
            "starter-pack",
            "essentials",
            SourceKind::PluginNav,
            "Starter Pack",
            None,
            true,
        )
        .unwrap();

    svc.ingest_plugin_nav(
        &src.id,
        &NavPayloadInput {
            categories: vec![NavCategoryInput {
                id: "oj".to_string(),
                name: LocalizedText::Map {
                    zh: Some("评测平台".to_string()),
                    en: Some("Online Judges".to_string()),
                },
                order: 1,
                layout: NavLayout::Grid,
                column_labels: None,
            }],
            entries: vec![NavEntryInput {
                id: "cf".to_string(),
                category: "oj".to_string(),
                title: "Codeforces".to_string(),
                url: Some("https://codeforces.com".to_string()),
                description: LocalizedText::plain("Contests"),
                tags: vec!["rating".to_string()],
                sort_order: None,
                copy_value: None,
                copy_label: None,
                meta: None,
                note: None,
                detail: None,
                icon: None,
            }],
        },
    )
    .unwrap();

    let custom = svc
        .add_custom_nav(&CustomNavInput {
            title: "My Team Sheet".to_string(),
            url: Some("https://docs.example.com/team".to_string()),
            description: Some("Training links".to_string()),
            tags: vec!["team".to_string()],
            ..Default::default()
        })
        .unwrap();

    let cf_entry_id = format!("{}::cf", src.id);
    svc.pin_nav(&cf_entry_id).unwrap();
    svc.pin_nav(&custom.id).unwrap();

    let nav = svc.list_nav(&NavQuery::default()).unwrap();
    assert_eq!(nav.pinned.len(), 2);
    assert_eq!(nav.categories.len(), 2);

    // Search filter
    let searched = svc
        .list_nav(&NavQuery {
            query: Some("codeforces".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(searched.pinned.len(), 1);
    assert_eq!(searched.categories.len(), 1);

    // Update custom nav
    let updated = svc
        .update_custom_nav(
            &custom.id,
            &CustomNavPatch {
                title: Some("Team Sheet v2".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated.title, "Team Sheet v2");

    // Uninstall plugin removes plugin_nav and its pins, leaves custom nav intact
    svc.uninstall_plugin_sources("starter-pack").unwrap();
    let after = svc.list_nav(&NavQuery::default()).unwrap();
    assert_eq!(after.pinned.len(), 1);
    assert_eq!(after.pinned[0].id, custom.id);
    assert_eq!(after.categories.len(), 1);
}

#[test]
fn nav_table_layout_copy_only_url_plus_copy_validation_and_search() {
    let manifest_toml = r#"
schema_version = 1
name = { zh = "赛事群组目录", en = "Contest Groups Directory" }

[[categories]]
id = "groups"
name = { zh = "赛事交流群", en = "Contest Groups" }
order = 1
layout = "table"
[categories.column_labels]
copy = { zh = "QQ 群号", en = "QQ Group" }
meta = { zh = "承办方", en = "Host" }
note = { zh = "赛期/备注", en = "Schedule / Note" }

[[entries]]
id = "icpc-shanghai"
category = "groups"
title = "ICPC 上海站"
copy_value = "987654321"
copy_label = { zh = "复制群号", en = "Copy ID" }
meta = { zh = "上海大学", en = "Shanghai University" }
note = { zh = "11 月中旬", en = "Mid-November" }
detail = { zh = "加群请备注学校+队伍名", en = "Include school + team name" }
tags = ["icpc", "regional"]

[[entries]]
id = "ccpc-harbin"
category = "groups"
title = "CCPC 哈尔滨站"
url = "https://ccpc.io/harbin"
copy_value = "123456789"
meta = "HIT"
note = "2026-10"
"#;

    let parsed = parse_nav_manifest(manifest_toml.as_bytes(), Some("toml")).unwrap();
    assert_eq!(parsed.payload.categories.len(), 1);
    assert_eq!(parsed.payload.categories[0].layout, NavLayout::Table);
    let col_labels = parsed.payload.categories[0].column_labels.as_ref().unwrap();
    assert_eq!(col_labels.copy.as_ref().unwrap().resolve("zh"), "QQ 群号");
    assert_eq!(col_labels.meta.as_ref().unwrap().resolve("en"), "Host");

    assert_eq!(parsed.payload.entries.len(), 2);
    assert!(parsed.payload.entries[0].url.is_none());
    assert_eq!(
        parsed.payload.entries[0].copy_value.as_deref(),
        Some("987654321")
    );
    assert_eq!(
        parsed.payload.entries[1].url.as_deref(),
        Some("https://ccpc.io/harbin")
    );
    assert_eq!(
        parsed.payload.entries[1].copy_value.as_deref(),
        Some("123456789")
    );

    // Persist into InfoService and verify layout, column_labels, and search across new fields
    let mut svc = InfoService::open_in_memory().unwrap();
    let src = svc
        .upsert_plugin_source(
            "groups-pack",
            "dir",
            SourceKind::PluginNav,
            "Groups",
            None,
            true,
        )
        .unwrap();
    svc.ingest_plugin_nav(&src.id, &parsed.payload).unwrap();

    // Add a copy-only custom nav entry
    let custom_copy = svc
        .add_custom_nav(&CustomNavInput {
            title: "Team Training Group".to_string(),
            copy_value: Some("555666777".to_string()),
            copy_label: Some("QQ".to_string()),
            meta: Some("Coach Zhang".to_string()),
            note: Some("Weekly VP".to_string()),
            detail: Some("Password: acm".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert!(custom_copy.url.is_none());
    assert_eq!(custom_copy.copy_value.as_deref(), Some("555666777"));

    let full = svc.list_nav(&NavQuery::default()).unwrap();
    let groups_cat = full
        .categories
        .iter()
        .find(|c| c.id == "groups")
        .expect("groups category");
    assert_eq!(groups_cat.layout, NavLayout::Table);
    assert!(groups_cat.column_labels.is_some());
    assert_eq!(groups_cat.entries.len(), 2);

    // Search hits copy_value, meta, note, detail
    for q in ["987654321", "Shanghai University", "Mid-November", "队伍名"] {
        let res = svc
            .list_nav(&NavQuery {
                query: Some(q.to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(res.categories.len(), 1, "query '{q}' should match");
        assert_eq!(res.categories[0].entries[0].title, "ICPC 上海站");
    }
    let res_custom = svc
        .list_nav(&NavQuery {
            query: Some("Coach Zhang".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(res_custom.categories.len(), 1);
    assert_eq!(res_custom.categories[0].entries[0].id, custom_copy.id);

    // Reject manifest entry missing both url and copy_value
    let missing_both = r#"
schema_version = 1
name = "Invalid"
[[entries]]
id = "empty"
category = "groups"
title = "Neither URL nor Copy"
"#;
    assert!(matches!(
        parse_nav_manifest(missing_both.as_bytes(), Some("toml")),
        Err(InfoError::Validation(_))
    ));

    // Reject custom nav missing both url and copy_value
    assert!(matches!(
        svc.add_custom_nav(&CustomNavInput {
            title: "Invalid Custom".to_string(),
            ..Default::default()
        }),
        Err(InfoError::Validation(_))
    ));

    // Reject updating custom nav to clear its only copy_value without setting url
    assert!(matches!(
        svc.update_custom_nav(
            &custom_copy.id,
            &CustomNavPatch {
                copy_value: Some(None),
                ..Default::default()
            }
        ),
        Err(InfoError::Validation(_))
    ));
}

#[test]
fn sqlite_v1_to_v2_migration_preserves_existing_rows_and_allows_null_url() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("info.db");

    // Create a legacy v1 database directly via rusqlite
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            r#"
            PRAGMA foreign_keys = ON;
            CREATE TABLE info_sources (
                id                   TEXT PRIMARY KEY,
                kind                 TEXT NOT NULL,
                name                 TEXT NOT NULL,
                url                  TEXT,
                plugin_id            TEXT,
                enabled              INTEGER NOT NULL DEFAULT 1,
                ttl_seconds          INTEGER NOT NULL DEFAULT 1800,
                etag                 TEXT,
                last_modified        TEXT,
                body_hash            TEXT,
                last_synced_at       INTEGER,
                last_error           TEXT,
                consecutive_failures INTEGER NOT NULL DEFAULT 0,
                next_retry_at        INTEGER,
                config_json          TEXT,
                created_at           INTEGER NOT NULL
            );
            CREATE TABLE info_items (
                id              TEXT PRIMARY KEY,
                source_id       TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
                external_id     TEXT NOT NULL,
                title           TEXT NOT NULL,
                url             TEXT NOT NULL,
                author          TEXT,
                published_at    INTEGER,
                fetched_at      INTEGER NOT NULL,
                summary_md      TEXT NOT NULL DEFAULT '',
                content_md      TEXT NOT NULL DEFAULT '',
                tags_json       TEXT NOT NULL DEFAULT '[]',
                is_read         INTEGER NOT NULL DEFAULT 0,
                is_starred      INTEGER NOT NULL DEFAULT 0
            );
            CREATE VIRTUAL TABLE info_items_fts USING fts5(
                title, summary_md, content_md, tags_json,
                content='info_items', content_rowid='rowid'
            );
            CREATE TABLE info_nav_entries (
                id              TEXT PRIMARY KEY,
                source_id       TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
                category        TEXT NOT NULL,
                category_label  TEXT NOT NULL,
                title           TEXT NOT NULL,
                url             TEXT NOT NULL,
                description     TEXT NOT NULL DEFAULT '',
                tags_json       TEXT NOT NULL DEFAULT '[]',
                sort_order      INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE info_nav_pins (
                entry_id        TEXT PRIMARY KEY,
                pinned_at       INTEGER NOT NULL,
                sort_order      INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE info_custom_nav (
                id              TEXT PRIMARY KEY,
                category        TEXT NOT NULL DEFAULT 'custom',
                title           TEXT NOT NULL,
                url             TEXT NOT NULL,
                description     TEXT NOT NULL DEFAULT '',
                tags_json       TEXT NOT NULL DEFAULT '[]',
                created_at      INTEGER NOT NULL,
                updated_at      INTEGER NOT NULL
            );
            INSERT INTO info_sources (id, kind, name, enabled, ttl_seconds, created_at)
            VALUES ('plugin:p/nav', 'plugin_nav', 'Legacy Nav', 1, 1800, 1700000000);
            INSERT INTO info_nav_entries (id, source_id, category, category_label, title, url, description, tags_json, sort_order)
            VALUES ('plugin:p/nav::cf', 'plugin:p/nav', 'oj', 'OJ', 'Codeforces', 'https://codeforces.com', 'CF', '[]', 1);
            INSERT INTO info_custom_nav (id, category, title, url, description, tags_json, created_at, updated_at)
            VALUES ('custom::old', 'custom', 'Old Link', 'https://example.com', 'Old', '[]', 1700000000, 1700000000);
            PRAGMA user_version = 1;
            "#,
        )
        .unwrap();
    }

    // Re-open via InfoService -> triggers v1 -> v2 migration
    let svc = InfoService::open(&db_path).unwrap();
    assert_eq!(svc.db().schema_version().unwrap(), crate::SCHEMA_VERSION);

    // Existing v1 rows preserved with default grid layout
    let nav = svc.list_nav(&NavQuery::default()).unwrap();
    assert_eq!(nav.categories.len(), 2);
    let oj = nav.categories.iter().find(|c| c.id == "oj").unwrap();
    assert_eq!(oj.layout, NavLayout::Grid);
    assert_eq!(oj.entries[0].url.as_deref(), Some("https://codeforces.com"));

    // New copy-only custom nav with NULL url succeeds on migrated DB
    let copy_only = svc
        .add_custom_nav(&CustomNavInput {
            title: "Migrated Copy Item".to_string(),
            copy_value: Some("246813579".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert!(copy_only.url.is_none());
    assert_eq!(copy_only.copy_value.as_deref(), Some("246813579"));
}

/// Fetcher keyed by URL so concurrent `sync_all` batches stay deterministic.
struct UrlFetcher(HashMap<String, (String, &'static str)>);

impl Fetcher for UrlFetcher {
    fn fetch(&self, url: &str, _opts: &FetchOptions) -> crate::error::Result<FetchOutcome> {
        let (body, ctype) = self
            .0
            .get(url)
            .ok_or_else(|| InfoError::Http(format!("HTTP 404 for {url}")))?;
        Ok(FetchOutcome::Ok {
            body: body.as_bytes().to_vec(),
            body_hash: sha256_hex(body.as_bytes()),
            content_type: Some((*ctype).to_string()),
            etag: None,
            last_modified: None,
            final_url: url.to_string(),
        })
    }
}

#[test]
fn sync_all_isolates_parse_failures_and_backfills_default_names() {
    let rss = |title: &str| {
        format!(
            r#"<rss version="2.0"><channel><title>{title}</title><link>https://a.example/</link>
<item><guid>{title}-1</guid><title>Post</title><link>https://a.example/1</link></item></channel></rss>"#
        )
    };
    let nav = r#"schema_version = 1
name = { zh = "测试导航", en = "Test Directory" }
[[categories]]
id = "b"
name = "B"
order = 20
[[categories]]
id = "a"
name = "A"
order = 10
[[entries]]
id = "b1"
category = "b"
title = "B1"
url = "https://b.example/"
[[entries]]
id = "a1"
category = "a"
title = "A1"
url = "https://a.example/"
"#;
    let mut map = HashMap::new();
    map.insert(
        "https://broken.example/feed".to_string(),
        (
            "<html><body>not a feed</body></html>".to_string(),
            "text/html",
        ),
    );
    map.insert(
        "https://one.example/feed".to_string(),
        (rss("Blog One"), "application/rss+xml"),
    );
    map.insert(
        "https://two.example/feed".to_string(),
        (rss("Blog Two"), "application/rss+xml"),
    );
    map.insert(
        "https://dir.example/nav.toml".to_string(),
        (nav.to_string(), "text/plain"),
    );

    let db = InfoDb::open_in_memory().unwrap();
    let mut svc = InfoService::with_fetcher(db, Arc::new(UrlFetcher(map)));
    let broken = svc
        .add_feed_source("https://broken.example/feed", None, None)
        .unwrap();
    let one = svc
        .add_feed_source("https://one.example/feed", None, None)
        .unwrap();
    let two = svc
        .add_feed_source("https://two.example/feed", Some("我的命名"), None)
        .unwrap();
    let missing = svc
        .add_feed_source("https://gone.example/feed", None, None)
        .unwrap();
    let dir = svc
        .add_nav_source("https://dir.example/nav.toml", None, None)
        .unwrap();
    assert_eq!(one.name, LocalizedText::plain("one.example"));

    let results = svc.sync_all(true).unwrap();
    assert_eq!(
        results.len(),
        5,
        "one broken source must not abort the round"
    );
    let status = |id: &str| results.iter().find(|r| r.source_id == id).unwrap().status;
    assert_eq!(status(&broken.id), SyncStatus::Error);
    assert_eq!(status(&missing.id), SyncStatus::Error);
    assert_eq!(status(&one.id), SyncStatus::Updated);
    assert_eq!(status(&two.id), SyncStatus::Updated);
    assert_eq!(status(&dir.id), SyncStatus::Updated);

    let broken = svc.get_source(&broken.id).unwrap().unwrap();
    assert_eq!(broken.consecutive_failures, 1);
    assert!(broken.last_error.is_some());

    // Placeholder host names are replaced by the feed / manifest title; explicit names are kept.
    assert_eq!(
        svc.get_source(&one.id).unwrap().unwrap().name,
        LocalizedText::plain("Blog One")
    );
    assert_eq!(
        svc.get_source(&two.id).unwrap().unwrap().name,
        LocalizedText::plain("我的命名")
    );
    let dir = svc.get_source(&dir.id).unwrap().unwrap();
    assert_eq!(dir.name.resolve("en"), "Test Directory");
    assert_eq!(dir.name.resolve("zh"), "测试导航");

    // Category `order` wins over declaration order.
    let listed = svc.list_nav(&NavQuery::default()).unwrap();
    let ids: Vec<&str> = listed.categories.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["a", "b"]);
    assert_eq!(
        listed.categories[0].entries[0]
            .source_name
            .as_ref()
            .map(|n| n.resolve("en")),
        Some("Test Directory".to_string())
    );
}

#[test]
fn feed_search_matches_chinese_substrings_of_any_length() {
    let mut db = InfoDb::open_in_memory().unwrap();
    let src = crate::model::InfoSource {
        id: "feed:zh".to_string(),
        kind: SourceKind::FeedUrl,
        name: LocalizedText::plain("中文博客"),
        url: Some("https://zh.example/feed".to_string()),
        plugin_id: None,
        enabled: true,
        ttl_seconds: 3600,
        etag: None,
        last_modified: None,
        body_hash: None,
        last_synced_at: None,
        last_error: None,
        consecutive_failures: 0,
        next_retry_at: None,
        config_json: None,
        filter: crate::model::SourceFilter::default(),
        created_at: 1,
    };
    db.upsert_source(&src).unwrap();
    let item = FeedItemInput {
        id: Some("p1".to_string()),
        title: "从线段树到李超树再到 KTT 的完整演进".to_string(),
        url: "https://zh.example/p1".to_string(),
        author: None,
        published_at: Some(1_700_000_000),
        summary: None,
        content: Some("正文".to_string()),
        content_format: ContentFormat::Text,
        tags: vec![],
    };
    db.upsert_feed_items(&src.id, &[item], 1_700_000_100, 100, None)
        .unwrap();

    let search = |q: &str| {
        db.list_items(&FeedQuery {
            query: Some(q.to_string()),
            ..FeedQuery::default()
        })
        .unwrap()
        .len()
    };
    assert_eq!(
        search("线段树"),
        1,
        "three-character Chinese word inside a title"
    );
    assert_eq!(
        search("李超"),
        1,
        "two-character Chinese word falls back to substring match"
    );
    assert_eq!(search("KTT 演进"), 1);
    assert_eq!(search("树状数组"), 0);
}

#[test]
fn source_filter_applies_at_query_time_exempts_starred_and_preserves_user_edits() {
    use crate::model::SourceFilter;
    let mut svc = InfoService::open_in_memory().unwrap();
    let initial = SourceFilter {
        exclude_keywords: vec!["赞助".to_string(), "领导".to_string()],
        include_keywords: vec![],
    };
    let src = svc
        .upsert_plugin_source_with_filter(
            "official-notices",
            "ccpc",
            SourceKind::PluginFeed,
            "CCPC 官方通知",
            Some(3600),
            true,
            initial.clone(),
        )
        .unwrap();
    assert_eq!(src.filter, initial);

    svc.ingest_plugin_feed(
        &src.id,
        &[
            FeedItemInput {
                id: Some("a".to_string()),
                title: "2026 CCPC 网络赛通知".to_string(),
                url: "https://ccpc.io/post/1".to_string(),
                author: None,
                published_at: Some(1_700_000_003),
                summary: None,
                content: None,
                content_format: ContentFormat::Text,
                tags: vec!["CCPC".to_string()],
            },
            FeedItemInput {
                id: Some("b".to_string()),
                title: "2026 CCPC 征集赞助商说明".to_string(),
                url: "https://ccpc.io/post/2".to_string(),
                author: None,
                published_at: Some(1_700_000_002),
                summary: None,
                content: None,
                content_format: ContentFormat::Text,
                tags: vec![],
            },
            FeedItemInput {
                id: Some("c".to_string()),
                title: "某领导出席开幕式致辞".to_string(),
                url: "https://ccpc.io/post/3".to_string(),
                author: None,
                published_at: Some(1_700_000_001),
                summary: None,
                content: None,
                content_format: ContentFormat::Text,
                tags: vec![],
            },
        ],
    )
    .unwrap();

    // Default initial filter excludes "赞助" and "领导"
    let listed = svc.list_items(&FeedQuery::default()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].external_id, "a");

    // Starred item is exempt even when it matches exclude_keywords
    let b_id = format!("{}::b", src.id);
    svc.set_starred(&b_id, true).unwrap();
    let listed_with_star = svc.list_items(&FeedQuery::default()).unwrap();
    assert_eq!(listed_with_star.len(), 2);

    // Clearing filter immediately reveals all 3 cached items without re-fetching
    svc.set_source_filter(&src.id, &SourceFilter::default())
        .unwrap();
    assert_eq!(svc.list_items(&FeedQuery::default()).unwrap().len(), 3);

    // Re-upserting plugin source with initial filter does NOT overwrite user's cleared filter
    let reloaded = svc
        .upsert_plugin_source_with_filter(
            "official-notices",
            "ccpc",
            SourceKind::PluginFeed,
            "CCPC 官方通知",
            Some(3600),
            true,
            initial,
        )
        .unwrap();
    assert!(reloaded.filter.is_empty());

    // Include keyword filter narrows to matching items (+ starred exemption)
    svc.set_source_filter(
        &src.id,
        &SourceFilter {
            exclude_keywords: vec![],
            include_keywords: vec!["网络赛".to_string()],
        },
    )
    .unwrap();
    let inc = svc.list_items(&FeedQuery::default()).unwrap();
    assert_eq!(inc.len(), 2); // "a" (matches 网络赛) + "b" (starred)
}

// ---------------------------------------------------------------------------
// 6b. Formulas typeset in the page, nested lists, summaries, feed reader render (9D §4.2)
// ---------------------------------------------------------------------------

#[test]
fn html_sanitization_recovers_katex_mathml_and_zhihu_formulas() {
    let html = r#"
<p>KaTeX inline <span class="katex"><span class="katex-mathml"><math xmlns="http://www.w3.org/1998/Math/MathML"><semantics><mrow><mi>x</mi></mrow><annotation encoding="application/x-tex">a_i + b_j</annotation></semantics></math></span><span class="katex-html" aria-hidden="true"><span class="mord">a</span></span></span> done.</p>
<p><span class="katex-display"><span class="katex"><span class="katex-mathml"><math display="block"><semantics><mrow></mrow><annotation encoding="application/x-tex">\sum_{i=1}^n i</annotation></semantics></math></span><span class="katex-html" aria-hidden="true">GLYPHS</span></span></span></p>
<p>MathML <math><semantics><mi>y</mi><annotation encoding="application/x-tex">y^2</annotation></semantics></math>.</p>
<p>Zhihu <img src="https://www.zhihu.com/equation?tex=O%28n%29" alt="O(n)" eeimg="1"/> time.</p>
<p><img src="https://www.zhihu.com/equation?tex=f%28x%29%3Dx%5E2%5C%5C" alt="f(x)=x^2\\" eeimg="1"/></p>
<p>New Zhihu <span class="ztext-math" data-eeimg="1" data-tex="\log n">\log n</span>.</p>
<p>Query only <img src="https://www.zhihu.com/equation?tex=k%2B1" eeimg="1"/>.</p>
"#;
    let md = sanitize_content(html, ContentFormat::Html, None);
    assert!(md.contains("$a_i + b_j$"), "{md}");
    assert!(md.contains("$$\n\\sum_{i=1}^n i\n$$"), "{md}");
    assert!(!md.contains("GLYPHS"), "{md}");
    assert!(md.contains("$y^2$"), "{md}");
    assert!(md.contains("$O(n)$"), "{md}");
    assert!(md.contains("$$\nf(x)=x^2\n$$"), "{md}");
    assert!(md.contains("$\\log n$"), "{md}");
    assert!(!md.contains("\\log n\\log n"), "{md}");
    assert!(md.contains("$k+1$"), "{md}");
    assert!(!md.contains("zhihu.com/equation"), "{md}");
}

#[test]
fn html_sanitization_keeps_nested_lists_inside_their_items() {
    let html = r#"<ol><li><p>First</p><ul><li>inner a</li><li>inner b<ul><li>deep</li></ul></li></ul></li><li>Second</li></ol>"#;
    let md = sanitize_content(html, ContentFormat::Html, None);
    let doc = crate::render_feed_markdown(&md, None);
    let [
        crate::RenderBlock::List {
            ordered: true,
            items,
            ..
        },
    ] = doc.blocks.as_slice()
    else {
        panic!("one ordered list expected: {md}\n{:?}", doc.blocks);
    };
    assert_eq!(items.len(), 2, "{md}");
    let nested = items[0]
        .children
        .iter()
        .find_map(|b| match b {
            crate::RenderBlock::List {
                ordered: false,
                items,
                ..
            } => Some(items),
            _ => None,
        })
        .unwrap_or_else(|| panic!("nested list expected: {md}"));
    assert_eq!(nested.len(), 2, "{md}");
    assert!(
        nested[1]
            .children
            .iter()
            .any(|b| matches!(b, crate::RenderBlock::List { .. })),
        "{md}"
    );
}

#[test]
fn summaries_keep_intra_word_underscores() {
    let summary = build_summary(
        None,
        "Use max_flow on a_i and _emphasis_ with \\*stars\\*.",
        None,
    );
    assert_eq!(summary, "Use max_flow on a_i and emphasis with *stars*.");
    let with_image = build_summary(
        None,
        "Look ![chart](<https://x.org/a.png>) here [link](https://x.org).",
        None,
    );
    assert_eq!(with_image, "Look here link.");
}

#[test]
fn feed_render_keeps_title_resolves_links_and_blocks_images() {
    use crate::{RenderBlock, RenderInline};
    let md = "# Round 1 Editorial\n\nSee [problem](../problems/A), [bad](javascript:alert(1)) and use vector<int> here.\n\n![tree](<https://cdn.example.org/t.png>)\n\n## Solution\n\nText.";
    let doc = crate::render_feed_markdown(md, Some("https://blog.example.com/posts/1"));
    let RenderBlock::Heading {
        level: 1,
        anchor: None,
        content,
    } = &doc.blocks[0]
    else {
        panic!("leading title kept: {:?}", doc.blocks);
    };
    assert_eq!(crate::wiki_render::plain_text(content), "Round 1 Editorial");
    let RenderBlock::Paragraph { content } = &doc.blocks[1] else {
        panic!("paragraph expected");
    };
    assert!(content.iter().any(|n| matches!(n, RenderInline::Link { url, .. } if url == "https://blog.example.com/problems/A")));
    assert!(
        !content
            .iter()
            .any(|n| matches!(n, RenderInline::Link { url, .. } if url.contains("javascript")))
    );
    let text = crate::wiki_render::plain_text(content);
    assert!(text.contains("bad and use vector<int> here."), "{text}");
    let RenderBlock::Paragraph { content } = &doc.blocks[2] else {
        panic!("image paragraph expected");
    };
    let [RenderInline::Custom { name, attributes }] = content.as_slice() else {
        panic!("blocked image expected: {content:?}");
    };
    assert_eq!(name, "blockedImage");
    assert_eq!(attributes.get("label").map(String::as_str), Some("tree"));
    assert_eq!(
        attributes.get("url").map(String::as_str),
        Some("https://cdn.example.org/t.png")
    );
    // Not split into sections: the H2 is just a block, with no anchor.
    assert!(doc.blocks.iter().any(|b| matches!(
        b,
        RenderBlock::Heading {
            level: 2,
            anchor: None,
            ..
        }
    )));
}
