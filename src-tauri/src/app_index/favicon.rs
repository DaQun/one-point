//! Fetch and cache webpage favicons as PNG for URL key bindings.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use url::Url;

use super::icon::icon_cache_dir;

const ICON_SIZE: u32 = 32;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_ICON_BYTES: u64 = 512 * 1024;
const MAX_HTML_BYTES: u64 = 96 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 OnePoint/0.1";

/// Return a cached PNG path for the page's favicon, fetching on first use.
pub fn icon_png_path(page_url: &str) -> Result<PathBuf, String> {
    let page = parse_http_url(page_url)?;
    let host = cache_host(&page)?;

    let cache = icon_cache_dir();
    std::fs::create_dir_all(&cache).map_err(|e| format!("创建图标缓存目录失败: {e}"))?;

    let key = host_cache_key(&host);
    let out = cache.join(format!("url-{key}.png"));
    if out.is_file() {
        return Ok(out);
    }

    let png = fetch_favicon_png(&page)?;
    let tmp = cache.join(format!("url-{key}.png.tmp"));
    std::fs::write(&tmp, &png).map_err(|e| format!("写入图标缓存失败: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp, &out) {
        let _ = std::fs::remove_file(&tmp);
        if out.is_file() {
            return Ok(out);
        }
        return Err(format!("写入图标缓存失败: {e}"));
    }
    Ok(out)
}

/// Best-effort warm of URL binding icons (network; ignore failures).
pub fn prefetch_urls(urls: &[String]) {
    for url in urls {
        let _ = icon_png_path(url);
    }
}

fn parse_http_url(raw: &str) -> Result<Url, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("网址为空".into());
    }
    let parsed = Url::parse(raw).map_err(|_| "网址无效".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("URL 须以 http:// 或 https:// 开头".into());
    }
    if parsed.host_str().map(str::is_empty).unwrap_or(true) {
        return Err("网址无效".into());
    }
    Ok(parsed)
}

fn cache_host(url: &Url) -> Result<String, String> {
    let host = url
        .host_str()
        .map(str::to_ascii_lowercase)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "网址无效".to_string())?;
    Ok(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

fn host_cache_key(host: &str) -> String {
    let mut h = DefaultHasher::new();
    host.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn origin_url(page: &Url) -> Url {
    let mut origin = page.clone();
    origin.set_path("/");
    origin.set_query(None);
    origin.set_fragment(None);
    origin
}

fn fetch_favicon_png(page: &Url) -> Result<Vec<u8>, String> {
    let origin = origin_url(page);
    let mut last_err = "未找到网站图标".to_string();

    for href in well_known_icon_hrefs() {
        match try_icon(&origin, href) {
            Ok(png) => return Ok(png),
            Err(e) => last_err = e,
        }
    }

    match fetch_bytes(&origin, MAX_HTML_BYTES) {
        Ok(html_bytes) => {
            let html = String::from_utf8_lossy(&html_bytes);
            for href in ranked_icon_hrefs(&html) {
                match try_icon(page, &href) {
                    Ok(png) => return Ok(png),
                    Err(e) => last_err = e,
                }
            }
        }
        Err(e) => last_err = e,
    }

    // Sites behind Cloudflare (e.g. linux.do) often 403 the raw HTTP client
    // but still have icons on public favicon services.
    if !should_bypass_proxy(page) {
        for url in fallback_icon_urls(page) {
            match try_icon_url(&url) {
                Ok(png) => return Ok(png),
                Err(e) => last_err = e,
            }
        }
    }

    Err(last_err)
}

fn well_known_icon_hrefs() -> &'static [&'static str] {
    &[
        "/favicon.ico",
        "/apple-touch-icon.png",
        "/apple-touch-icon-precomposed.png",
        "/favicon.png",
    ]
}

fn try_icon(base: &Url, href: &str) -> Result<Vec<u8>, String> {
    let icon_url = base
        .join(href)
        .map_err(|_| "图标地址无效".to_string())?;
    try_icon_url(&icon_url)
}

fn try_icon_url(icon_url: &Url) -> Result<Vec<u8>, String> {
    if icon_url.scheme() != "http" && icon_url.scheme() != "https" {
        return Err("不支持该图标地址".into());
    }
    let bytes = fetch_bytes(icon_url, MAX_ICON_BYTES)?;
    bytes_to_png(&bytes)
}

fn fallback_icon_urls(page: &Url) -> Vec<Url> {
    let Some(host) = page.host_str().map(str::to_ascii_lowercase) else {
        return Vec::new();
    };
    if host.is_empty() {
        return Vec::new();
    }
    [
        format!("https://icons.duckduckgo.com/ip3/{host}.ico"),
        format!("https://www.google.com/s2/favicons?sz=64&domain={host}"),
        format!("https://favicon.yandex.net/favicon/{host}"),
    ]
    .into_iter()
    .filter_map(|raw| Url::parse(&raw).ok())
    .collect()
}

fn bytes_to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if looks_like_svg(bytes) {
        return Err("不支持 SVG 图标".into());
    }
    if bytes.len() < 16 {
        return Err("图标过小".into());
    }
    let img = image::load_from_memory(bytes).map_err(|e| format!("无法解码图标: {e}"))?;
    let img = if img.width() == ICON_SIZE && img.height() == ICON_SIZE {
        img
    } else {
        img.resize(ICON_SIZE, ICON_SIZE, image::imageops::FilterType::Triangle)
    };
    let mut png = Vec::new();
    img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| format!("PNG 编码失败: {e}"))?;
    Ok(png)
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(0);
    let head = &bytes[start..bytes.len().min(start + 256)];
    let lower: Vec<u8> = head.iter().map(|b| b.to_ascii_lowercase()).collect();
    lower.starts_with(b"<svg") || lower.windows(4).any(|w| w == b"<svg")
}

fn fetch_bytes(url: &Url, max_bytes: u64) -> Result<Vec<u8>, String> {
    let req = if should_bypass_proxy(url) {
        direct_agent().get(url.as_str())
    } else {
        http_agent().get(url.as_str())
    };
    let resp = req
        .set(
            "Accept",
            "image/png,image/x-icon,image/vnd.microsoft.icon,image/jpeg,image/gif,text/html;q=0.8,*/*;q=0.5",
        )
        .set("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .call()
        .map_err(|e| format!("请求失败: {e}"))?;
    let status = resp.status();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    let content_type = resp.header("Content-Type").unwrap_or("").to_ascii_lowercase();
    if content_type.contains("svg") {
        return Err("不支持 SVG 图标".into());
    }
    let mut reader = resp.into_reader().take(max_bytes.saturating_add(1));
    let mut buf = Vec::new();
    reader
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取失败: {e}"))?;
    if buf.is_empty() {
        return Err("空响应".into());
    }
    if buf.len() as u64 > max_bytes {
        buf.truncate(max_bytes as usize);
    }
    Ok(buf)
}

fn should_bypass_proxy(url: &Url) -> bool {
    matches!(
        url.host_str().map(str::to_ascii_lowercase).as_deref(),
        Some("localhost") | Some("127.0.0.1") | Some("::1")
    )
}

fn http_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| build_agent(system_proxy()))
        .clone()
}

fn direct_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| build_agent(None)).clone()
}

fn build_agent(proxy: Option<String>) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT)
        .redirects(5);
    // ureq's `native-tls` feature is not a default backend; the connector must be set.
    match ureq::native_tls::TlsConnector::new() {
        Ok(tls) => {
            builder = builder.tls_connector(Arc::new(tls));
        }
        Err(e) => {
            eprintln!("[OnePoint/一点] TLS 初始化失败: {e}");
        }
    }
    if let Some(proxy) = proxy {
        if let Ok(p) = ureq::Proxy::new(&proxy) {
            builder = builder.proxy(p);
        }
    }
    builder.build()
}

fn system_proxy() -> Option<String> {
    const KEYS: [&str; 4] = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"];
    for key in KEYS {
        if let Ok(value) = std::env::var(key) {
            if let Some(proxy) = normalize_proxy_server(&value) {
                return Some(proxy);
            }
        }
    }
    #[cfg(windows)]
    {
        windows_ie_proxy()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn windows_ie_proxy() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let internet = hkcu
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    let enabled: u32 = internet.get_value("ProxyEnable").ok()?;
    if enabled == 0 {
        return None;
    }
    let server: String = internet.get_value("ProxyServer").ok()?;
    normalize_proxy_server(&server)
}

/// Parse Windows / env proxy strings into `http://host:port`.
fn normalize_proxy_server(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains('=') {
        let mut http = None;
        let mut https = None;
        for part in raw.split(';') {
            let part = part.trim();
            if let Some((kind, value)) = part.split_once('=') {
                let value = value.trim();
                if value.is_empty() {
                    continue;
                }
                match kind.trim().to_ascii_lowercase().as_str() {
                    "https" => https = Some(value),
                    "http" => http = Some(value),
                    _ => {}
                }
            }
        }
        return https.or(http).and_then(with_http_scheme);
    }
    with_http_scheme(raw)
}

fn with_http_scheme(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("socks://") || lower.starts_with("socks5://") {
        return None;
    }
    if lower.contains("://") {
        Some(raw.to_string())
    } else {
        Some(format!("http://{raw}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IconHint {
    href: String,
    rel: String,
    sizes: String,
}

fn ranked_icon_hrefs(html: &str) -> Vec<String> {
    let mut hints = extract_icon_hrefs(html);
    hints.sort_by(|a, b| hint_score(b).cmp(&hint_score(a)));
    let mut out = Vec::new();
    for hint in hints {
        if !is_usable_icon_href(&hint.href) {
            continue;
        }
        if out.iter().any(|h| h == &hint.href) {
            continue;
        }
        out.push(hint.href);
    }
    out
}

fn is_svg_href(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    lower.ends_with(".svg") || lower.starts_with("data:image/svg")
}

fn is_usable_icon_href(href: &str) -> bool {
    let href = href.trim();
    if href.is_empty() {
        return false;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("data:") {
        return false;
    }
    !is_svg_href(href)
}

fn hint_score(hint: &IconHint) -> i32 {
    let rel = hint.rel.to_ascii_lowercase();
    let mut score = 0;
    if rel.split_whitespace().any(|t| t == "apple-touch-icon" || t == "apple-touch-icon-precomposed")
    {
        score += 200;
    } else if rel.split_whitespace().any(|t| t == "icon") {
        score += 100;
    }
    score += size_hint_score(&hint.sizes) as i32;
    score
}

fn size_hint_score(sizes: &str) -> u32 {
    let sizes = sizes.trim();
    if sizes.is_empty() || sizes.eq_ignore_ascii_case("any") {
        return 32;
    }
    sizes
        .split_whitespace()
        .filter_map(|token| {
            let lower = token.to_ascii_lowercase();
            let (w, h) = lower.split_once('x')?;
            let w = w.parse::<u32>().ok()?;
            let h = h.parse::<u32>().ok()?;
            Some(w.min(h).min(256))
        })
        .max()
        .unwrap_or(16)
}

fn extract_icon_hrefs(html: &str) -> Vec<IconHint> {
    let lower = html.to_ascii_lowercase();
    let mut hints = Vec::new();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<link") {
        let start = pos + rel;
        let after = &html[start..];
        let end = after.find('>').unwrap_or(after.len());
        let tag = &after[..end];
        pos = start + 5;
        let rel_attr = attr(tag, "rel").unwrap_or_default();
        if !is_icon_rel(&rel_attr) {
            continue;
        }
        let Some(href) = attr(tag, "href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() {
            continue;
        }
        hints.push(IconHint {
            href: href.to_string(),
            rel: rel_attr,
            sizes: attr(tag, "sizes").unwrap_or_default(),
        });
    }
    hints
}

fn is_icon_rel(rel: &str) -> bool {
    rel.split_whitespace().any(|token| {
        let t = token.to_ascii_lowercase();
        t == "icon" || t == "apple-touch-icon" || t == "apple-touch-icon-precomposed"
    })
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let key = name.to_ascii_lowercase();
    let mut search = 0;
    while let Some(idx) = lower[search..].find(&key) {
        let abs = search + idx;
        let before_ok = abs == 0
            || tag.as_bytes()[abs - 1].is_ascii_whitespace()
            || tag.as_bytes()[abs - 1] == b'<';
        let after = abs + key.len();
        let after_bytes = tag.as_bytes().get(after).copied();
        let after_ok = after_bytes.map(|b| b == b'=' || b.is_ascii_whitespace()).unwrap_or(false);
        if !before_ok || !after_ok {
            search = abs + 1;
            continue;
        }
        let rest = tag[after..].trim_start();
        let rest = rest.strip_prefix('=')?.trim_start();
        return Some(parse_attr_value(rest));
    }
    None
}

fn parse_attr_value(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if bytes.first() == Some(&b'"') || bytes.first() == Some(&b'\'') {
        let quote = bytes[0];
        let inner = &raw[1..];
        match inner.as_bytes().iter().position(|b| *b == quote) {
            Some(end) => inner[..end].to_string(),
            None => inner.to_string(),
        }
    } else {
        raw.split(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .next()
            .unwrap_or("")
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ExtendedColorType, ImageEncoder};

    #[test]
    fn parse_rejects_non_http() {
        assert!(parse_http_url("ftp://example.com").is_err());
        assert!(parse_http_url("").is_err());
        assert!(parse_http_url("example.com").is_err());
    }

    #[test]
    fn parse_accepts_http_https() {
        assert!(parse_http_url("https://github.com/foo").is_ok());
        assert!(parse_http_url(" http://example.com ").is_ok());
    }

    #[test]
    fn cache_host_lowercases_and_keeps_port() {
        let u = parse_http_url("https://GitHub.com:8443/a").unwrap();
        assert_eq!(cache_host(&u).unwrap(), "github.com:8443");
        let u = parse_http_url("https://GitHub.com/a").unwrap();
        assert_eq!(cache_host(&u).unwrap(), "github.com");
    }

    #[test]
    fn extract_link_icons_any_attr_order() {
        let html = r#"
            <html><head>
              <link href="/a.png" rel="icon" sizes="32x32">
              <LINK REL='apple-touch-icon' HREF="https://cdn.example.com/touch.png" SIZES="180x180">
              <link rel="mask-icon" href="/safari.svg">
              <link rel="stylesheet" href="/app.css">
              <link rel="shortcut icon" href="/favicon.ico">
            </head></html>
        "#;
        let hrefs = ranked_icon_hrefs(html);
        assert_eq!(hrefs[0], "https://cdn.example.com/touch.png");
        assert!(hrefs.contains(&"/a.png".to_string()));
        assert!(hrefs.contains(&"/favicon.ico".to_string()));
        assert!(!hrefs.iter().any(|h| h.contains("safari.svg") || h.contains("app.css")));
    }

    #[test]
    fn skips_svg_hrefs() {
        let html = r#"<link rel="icon" href="/icon.svg"><link rel="icon" href="/icon.png">"#;
        assert_eq!(ranked_icon_hrefs(html), vec!["/icon.png".to_string()]);
    }

    #[test]
    fn skips_empty_data_uri_icons() {
        let html = r#"<link rel="icon" href="data:,"><link rel="icon" href="/favicon.png">"#;
        assert_eq!(ranked_icon_hrefs(html), vec!["/favicon.png".to_string()]);
    }

    #[test]
    fn looks_like_svg_detects_markup() {
        assert!(looks_like_svg(b"  <svg xmlns='http://www.w3.org/2000/svg'></svg>"));
        assert!(!looks_like_svg(b"\x00\x00\x01\x00"));
    }

    #[test]
    fn proxy_server_https_preferred() {
        assert_eq!(
            normalize_proxy_server("http=127.0.0.1:8000;https=127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".into())
        );
        assert_eq!(
            normalize_proxy_server("127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".into())
        );
        assert_eq!(normalize_proxy_server("socks=127.0.0.1:1080"), None);
        assert_eq!(
            normalize_proxy_server("http://127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".into())
        );
    }

    #[test]
    fn png_roundtrip_resizes() {
        let mut rgba = vec![0u8; 64 * 64 * 4];
        rgba[0] = 255;
        rgba[3] = 255;
        let mut png = Vec::new();
        {
            let encoder = image::codecs::png::PngEncoder::new(Cursor::new(&mut png));
            encoder
                .write_image(&rgba, 64, 64, ExtendedColorType::Rgba8)
                .unwrap();
        }
        let out = bytes_to_png(&png).unwrap();
        let decoded = image::load_from_memory(&out).unwrap();
        assert_eq!(decoded.width(), ICON_SIZE);
        assert_eq!(decoded.height(), ICON_SIZE);
    }

    #[test]
    fn fallback_urls_use_host() {
        let page = parse_http_url("https://linux.do/t/topic/1").unwrap();
        let urls: Vec<String> = fallback_icon_urls(&page)
            .into_iter()
            .map(|u| u.as_str().to_string())
            .collect();
        assert!(urls.iter().any(|u| u.contains("linux.do") && u.contains("duckduckgo")));
        assert!(urls.iter().any(|u| u.contains("google.com/s2/favicons")));
        assert!(urls.iter().any(|u| u.contains("yandex.net/favicon")));
    }

    #[test]
    fn live_fetch_github_favicon() {
        let page = parse_http_url("https://github.com").unwrap();
        let png = match fetch_favicon_png(&page) {
            Ok(png) => png,
            Err(e) if e.contains("no TLS backend") => panic!("{e}"),
            Err(e) => {
                eprintln!("live favicon skipped: {e}");
                return;
            }
        };
        assert!(png.len() > 32, "png too small: {}", png.len());
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!(decoded.width(), ICON_SIZE);
        assert_eq!(decoded.height(), ICON_SIZE);
    }

    #[test]
    fn live_fetch_linux_do_favicon() {
        let page = parse_http_url("https://linux.do").unwrap();
        let png = match fetch_favicon_png(&page) {
            Ok(png) => png,
            Err(e) if e.contains("no TLS backend") => panic!("{e}"),
            Err(e) => {
                eprintln!("live linux.do favicon skipped: {e}");
                return;
            }
        };
        assert!(png.len() > 32, "png too small: {}", png.len());
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!(decoded.width(), ICON_SIZE);
        assert_eq!(decoded.height(), ICON_SIZE);
    }

    #[test]
    fn origin_url_strips_path() {
        let page = parse_http_url("https://example.com/a/b?x=1#h").unwrap();
        let origin = origin_url(&page);
        assert_eq!(origin.as_str(), "https://example.com/");
        assert_eq!(origin.join("/favicon.ico").unwrap().as_str(), "https://example.com/favicon.ico");
    }
}
