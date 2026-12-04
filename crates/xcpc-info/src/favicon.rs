//! Site icons for navigation entries and feed sources (`docs/specs/info/9a-polish.md` §4 S-1).
//!
//! Icons are fetched straight from the target site (never through a third-party favicon
//! service, never with a `Referer`), normalized to a small PNG (raster formats, ICO included)
//! or kept as SVG, and cached under `<dataDir>/favicons/` as files named by a hash of the
//! request. A hit stays fresh for [`FRESH_SECS`]; a failure is remembered for [`MISS_SECS`] so
//! unreachable sites are not hammered. Callers get `data:` URIs, which every platform's
//! `Image` decodes the same way.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine;
use image::ImageFormat;
use scraper::{Html, Selector};
use url::Url;

use crate::error::{InfoError, Result};
use crate::fetch::{FetchOptions, FetchOutcome, Fetcher};
use crate::security::short_hash;

/// Directory under `<dataDir>` holding cached icons.
pub const FAVICON_DIR: &str = "favicons";
/// A cached icon is reused without a network request for 30 days.
pub const FRESH_SECS: u64 = 30 * 24 * 3600;
/// A failed lookup is not retried for one day.
pub const MISS_SECS: u64 = 24 * 3600;
/// Largest icon file accepted (bytes).
pub const MAX_ICON_BYTES: usize = 256 * 1024;
/// Largest HTML page read while looking for `<link rel=icon>` (bytes).
pub const MAX_PAGE_BYTES: usize = 512 * 1024;
/// Raster icons are scaled to fit this many pixels per side.
pub const ICON_PX: u32 = 64;

/// What to look up: the icon of a web page, or an icon image at a known URL.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IconRequest {
    /// The page's declared icon (`<link rel=icon>`), falling back to `/favicon.ico`.
    Page(String),
    /// An image URL given explicitly (a manifest's `icon` field).
    Image(String),
}

impl IconRequest {
    fn is_luogu(&self) -> bool {
        let url = match self {
            Self::Page(url) | Self::Image(url) => url,
        };
        Url::parse(url).ok().is_some_and(|url| {
            url.host_str().is_some_and(|host| {
                let host = host.trim_end_matches('.');
                host == "luogu.com.cn" || host.ends_with(".luogu.com.cn")
            })
        })
    }

    fn cache_stem(&self) -> Option<String> {
        match self {
            // Icons belong to the origin: every page of a site shares one.
            Self::Page(u) => {
                let url = Url::parse(u).ok()?;
                if !matches!(url.scheme(), "http" | "https") {
                    return None;
                }
                Some(short_hash(&format!(
                    "page:{}",
                    url.origin().ascii_serialization()
                )))
            }
            Self::Image(u) => {
                let url = Url::parse(u).ok()?;
                if !matches!(url.scheme(), "http" | "https") {
                    return None;
                }
                Some(short_hash(&format!("img:{url}")))
            }
        }
    }
}

/// A normalized icon ready to cache or embed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconData {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

impl IconData {
    pub fn to_data_uri(&self) -> String {
        format!(
            "data:{};base64,{}",
            self.mime,
            base64::engine::general_purpose::STANDARD.encode(&self.bytes)
        )
    }
}

/// Normalizes raw icon bytes: SVG is kept as-is, raster formats (PNG, JPEG, GIF, WebP, ICO)
/// are decoded and re-encoded as a PNG no larger than [`ICON_PX`] per side.
pub fn normalize_icon(bytes: &[u8]) -> Result<IconData> {
    if bytes.is_empty() || bytes.len() > MAX_ICON_BYTES {
        return Err(InfoError::Validation(
            "icon is empty or too large".to_string(),
        ));
    }
    if looks_like_svg(bytes) {
        return Ok(IconData {
            mime: "image/svg+xml",
            bytes: bytes.to_vec(),
        });
    }
    let img = image::load_from_memory(bytes)
        .map_err(|e| InfoError::Parse(format!("unsupported icon image: {e}")))?;
    let img = if img.width() > ICON_PX || img.height() > ICON_PX {
        img.resize(ICON_PX, ICON_PX, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)
        .map_err(|e| InfoError::Parse(format!("failed to encode icon: {e}")))?;
    Ok(IconData {
        mime: "image/png",
        bytes: out.into_inner(),
    })
}

/// Reads an icon file bundled with a plugin pack or local manifest, refusing paths that escape
/// `root` (absolute paths, `..`, symlinks out).
pub fn load_bundled_icon(root: &Path, relative: &str) -> Result<IconData> {
    let rel = relative.trim();
    if rel.is_empty() || Path::new(rel).is_absolute() {
        return Err(InfoError::Validation(format!("invalid icon path '{rel}'")));
    }
    let root = root.canonicalize()?;
    let path = root.join(rel).canonicalize()?;
    if !path.starts_with(&root) {
        return Err(InfoError::Validation(format!(
            "icon path '{rel}' escapes its package"
        )));
    }
    let meta = fs::metadata(&path)?;
    if meta.len() as usize > MAX_ICON_BYTES {
        return Err(InfoError::Validation(format!(
            "icon '{rel}' is larger than 256 KiB"
        )));
    }
    normalize_icon(&fs::read(&path)?)
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    let text = String::from_utf8_lossy(head).to_ascii_lowercase();
    text.contains("<svg")
}

/// Disk cache plus network resolution of site icons.
pub struct FaviconStore {
    dir: PathBuf,
    fetcher: Arc<dyn Fetcher>,
}

impl FaviconStore {
    pub fn new(data_dir: &Path, fetcher: Arc<dyn Fetcher>) -> Self {
        Self {
            dir: data_dir.join(FAVICON_DIR),
            fetcher,
        }
    }

    /// The cached icon as a `data:` URI, without touching the network. `None` when nothing is
    /// cached (or the cached entry is a remembered miss).
    pub fn cached(&self, req: &IconRequest) -> Option<String> {
        let stem = req.cache_stem()?;
        for (ext, mime) in [("svg", "image/svg+xml"), ("png", "image/png")] {
            let path = self.dir.join(format!("{stem}.{ext}"));
            if let Ok(bytes) = fs::read(&path) {
                return Some(IconData { mime, bytes }.to_data_uri());
            }
        }
        None
    }

    /// Whether `req` needs a network lookup: nothing cached, the hit is stale, or a remembered
    /// miss has expired.
    pub fn needs_resolve(&self, req: &IconRequest) -> bool {
        if req.is_luogu() {
            return false;
        }
        let Some(stem) = req.cache_stem() else {
            return false;
        };
        for ext in ["svg", "png"] {
            if let Some(age) = age_of(&self.dir.join(format!("{stem}.{ext}"))) {
                return age > Duration::from_secs(FRESH_SECS);
            }
        }
        if let Some(age) = age_of(&self.dir.join(format!("{stem}.miss"))) {
            return age > Duration::from_secs(MISS_SECS);
        }
        true
    }

    /// Fetches and caches the icon for `req`; returns its `data:` URI, or `None` when the site
    /// has no usable icon (remembered for [`MISS_SECS`]). A stale cached icon is kept when the
    /// refresh fails.
    pub fn resolve(&self, req: &IconRequest) -> Option<String> {
        // Rendering a directory entry must not visit Luogu in the background.
        if req.is_luogu() {
            return self.cached(req);
        }
        let stem = req.cache_stem()?;
        let found = match req {
            IconRequest::Page(page) => self.fetch_page_icon(page),
            IconRequest::Image(url) => self.fetch_icon_image(url),
        };
        let _ = fs::create_dir_all(&self.dir);
        match found {
            Some(icon) => {
                let (keep, drop) = if icon.mime == "image/svg+xml" {
                    ("svg", "png")
                } else {
                    ("png", "svg")
                };
                let _ = fs::remove_file(self.dir.join(format!("{stem}.{drop}")));
                let _ = fs::remove_file(self.dir.join(format!("{stem}.miss")));
                let _ = write_atomic(&self.dir.join(format!("{stem}.{keep}")), &icon.bytes);
                Some(icon.to_data_uri())
            }
            None => {
                if let Some(stale) = self.cached(req) {
                    return Some(stale);
                }
                let _ = write_atomic(&self.dir.join(format!("{stem}.miss")), b"");
                None
            }
        }
    }

    fn fetch_page_icon(&self, page: &str) -> Option<IconData> {
        let page_url = Url::parse(page).ok()?;
        let mut candidates: Vec<Url> = Vec::new();
        if let Some((body, final_url)) = self.get(page_url.as_str(), MAX_PAGE_BYTES) {
            let base = Url::parse(&final_url).unwrap_or_else(|_| page_url.clone());
            candidates.extend(icon_links(&String::from_utf8_lossy(&body), &base));
        }
        if let Ok(ico) = page_url.join("/favicon.ico")
            && !candidates.contains(&ico)
        {
            candidates.push(ico);
        }
        candidates
            .into_iter()
            .take(4)
            .find_map(|u| self.fetch_icon_image(u.as_str()))
    }

    fn fetch_icon_image(&self, url: &str) -> Option<IconData> {
        if let Some(rest) = url.strip_prefix("data:") {
            let (_, b64) = rest.split_once(";base64,")?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
            return normalize_icon(&bytes).ok();
        }
        let (body, _) = self.get(url, MAX_ICON_BYTES)?;
        normalize_icon(&body).ok()
    }

    fn get(&self, url: &str, max_bytes: usize) -> Option<(Vec<u8>, String)> {
        let opts = FetchOptions {
            etag: None,
            last_modified: None,
            max_bytes,
        };
        match self.fetcher.fetch(url, &opts).ok()? {
            FetchOutcome::Ok {
                body, final_url, ..
            } => Some((body, final_url)),
            FetchOutcome::NotModified { .. } => None,
        }
    }
}

/// `<link rel=…icon…>` hrefs in `html`, best first: SVG, then the largest declared size,
/// then the rest in document order.
pub fn icon_links(html: &str, base: &Url) -> Vec<Url> {
    let doc = Html::parse_document(html);
    let Ok(sel) = Selector::parse("link[rel][href]") else {
        return Vec::new();
    };
    let mut scored: Vec<(i64, usize, Url)> = Vec::new();
    for (idx, el) in doc.select(&sel).enumerate() {
        let rel = el.value().attr("rel").unwrap_or("").to_ascii_lowercase();
        if !rel
            .split_ascii_whitespace()
            .any(|t| t == "icon" || t == "apple-touch-icon")
        {
            continue;
        }
        let Some(href) = el
            .value()
            .attr("href")
            .map(str::trim)
            .filter(|h| !h.is_empty())
        else {
            continue;
        };
        let Ok(url) = base.join(href) else { continue };
        if !matches!(url.scheme(), "http" | "https" | "data") {
            continue;
        }
        let ty = el.value().attr("type").unwrap_or("").to_ascii_lowercase();
        let is_svg = ty.contains("svg") || url.path().to_ascii_lowercase().ends_with(".svg");
        let size = el
            .value()
            .attr("sizes")
            .and_then(|s| {
                s.split_ascii_whitespace()
                    .filter_map(|p| p.split(['x', 'X']).next()?.parse::<i64>().ok())
                    .max()
            })
            .unwrap_or(if rel.contains("apple-touch-icon") {
                180
            } else {
                16
            });
        let score = if is_svg { 10_000 } else { size };
        scored.push((score, idx, url));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<Url> = Vec::new();
    for (_, _, u) in scored {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

fn age_of(path: &Path) -> Option<Duration> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(
        SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default(),
    )
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("bin")
    ));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}
