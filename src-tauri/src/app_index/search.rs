//! Unified launcher search: apps, bindings, recents, favorites, actions, clips.

use serde::{Deserialize, Serialize};

use super::{build_keywords, AppEntry};
use crate::core::actions;
use crate::core::model::{ActionId, Binding, BindingType, RecentLaunch};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    App,
    Binding,
    Favorite,
    Recent,
    Action,
    Clip,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchHit {
    pub kind: SearchKind,
    pub title: String,
    pub subtitle: String,
    #[serde(default)]
    pub score: i32,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub action: Option<ActionId>,
    #[serde(default)]
    pub clip_id: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub binding_type: Option<BindingType>,
}

#[derive(Debug, Clone)]
pub struct ClipNeedle {
    pub id: String,
    pub title: String,
    pub extra: String,
}

pub struct UnifiedSearchSource<'a> {
    pub apps: &'a [AppEntry],
    pub bindings: &'a [Binding],
    pub recents: &'a [RecentLaunch],
    pub favorites: &'a [RecentLaunch],
    pub clips: &'a [ClipNeedle],
}

const DEFAULT_LIMIT: usize = 24;
const EMPTY_RECENT_CAP: usize = 8;
const EMPTY_FAVORITE_CAP: usize = 12;

/// Ranked unified search. Empty query → recents then favorites (no alphabetical dump).
pub fn unified_search(src: UnifiedSearchSource<'_>, query: &str, limit: usize) -> Vec<SearchHit> {
    let limit = if limit == 0 {
        DEFAULT_LIMIT
    } else {
        limit.clamp(1, 100)
    };
    let q = query.trim();
    if q.is_empty() {
        return empty_query_hits(&src, limit);
    }

    let mut hits: Vec<SearchHit> = Vec::new();

    for fav in src.favorites {
        if let Some(mut hit) = hit_from_recent(fav, SearchKind::Favorite) {
            if let Some(score) = score_recent(fav, q) {
                hit.score = score + 150;
                hits.push(hit);
            }
        }
    }

    for recent in src.recents {
        if let Some(mut hit) = hit_from_recent(recent, SearchKind::Recent) {
            if let Some(score) = score_recent(recent, q) {
                hit.score = score
                    + recency_boost_index(
                        src.recents
                            .iter()
                            .position(|r| recent_identity(r) == recent_identity(recent)),
                    );
                hits.push(hit);
            }
        }
    }

    for b in src.bindings {
        if let Some(mut hit) = hit_from_binding(b, SearchKind::Binding) {
            if let Some(score) = score_binding(b, q) {
                hit.score = score + 40 + recency_boost_for(b, src.recents);
                if src.favorites.iter().any(|f| {
                    f.key
                        .as_deref()
                        .is_some_and(|k| k.eq_ignore_ascii_case(&b.key))
                }) {
                    hit.score += 80;
                }
                hits.push(hit);
            }
        }
    }

    for app in src.apps {
        if let Some(score) = score_fields(&app.name, &app.keywords, &app.path, q) {
            let mut hit = hit_from_app(app, SearchKind::App);
            hit.score = score
                + recency_boost_path(&app.path, src.recents)
                + if is_favorite_path(&app.path, src.favorites) {
                    80
                } else {
                    0
                };
            hits.push(hit);
        }
    }

    for meta in actions::all() {
        let keywords = format!("{} {}", build_keywords(meta.label), meta.aliases);
        if let Some(score) = score_fields(meta.label, &keywords, "", q) {
            hits.push(SearchHit {
                kind: SearchKind::Action,
                title: meta.label.to_string(),
                subtitle: "内置操作".into(),
                score: score + 20,
                path: None,
                key: None,
                action: Some(meta.id),
                clip_id: None,
                url: None,
                binding_type: Some(BindingType::Action),
            });
        }
    }

    for clip in src.clips {
        if let Some(score) = score_fields(&clip.title, "", &clip.extra, q) {
            let preview = clip_preview(&clip.title);
            hits.push(SearchHit {
                kind: SearchKind::Clip,
                title: preview,
                subtitle: "剪贴历史".into(),
                score: score.min(700),
                path: None,
                key: None,
                action: None,
                clip_id: Some(clip.id.clone()),
                url: None,
                binding_type: None,
            });
        }
    }

    merge_hits(hits, limit)
}

fn empty_query_hits(src: &UnifiedSearchSource<'_>, limit: usize) -> Vec<SearchHit> {
    let mut hits = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (i, item) in src.recents.iter().take(EMPTY_RECENT_CAP).enumerate() {
        let id = recent_identity(item);
        if !seen.insert(id) {
            continue;
        }
        if let Some(mut hit) = hit_from_recent(item, SearchKind::Recent) {
            hit.score = 1000 - i as i32;
            hits.push(hit);
        }
    }

    for (i, item) in src.favorites.iter().take(EMPTY_FAVORITE_CAP).enumerate() {
        let id = recent_identity(item);
        if !seen.insert(id) {
            continue;
        }
        if let Some(mut hit) = hit_from_recent(item, SearchKind::Favorite) {
            hit.score = 800 - i as i32;
            hits.push(hit);
        }
    }

    hits.truncate(limit);
    hits
}

fn merge_hits(hits: Vec<SearchHit>, limit: usize) -> Vec<SearchHit> {
    let mut best: Vec<SearchHit> = Vec::new();
    for hit in hits {
        let id = hit_identity(&hit);
        if let Some(existing) = best.iter_mut().find(|h| hit_identity(h) == id) {
            if hit.score > existing.score
                || (hit.score == existing.score && kind_rank(hit.kind) > kind_rank(existing.kind))
            {
                *existing = hit;
            }
        } else {
            best.push(hit);
        }
    }
    best.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| kind_rank(b.kind).cmp(&kind_rank(a.kind)))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    best.truncate(limit);
    best
}

fn kind_rank(kind: SearchKind) -> i32 {
    match kind {
        SearchKind::Favorite => 5,
        SearchKind::Recent => 4,
        SearchKind::Binding => 3,
        SearchKind::Action => 2,
        SearchKind::App => 1,
        SearchKind::Clip => 0,
    }
}

fn hit_identity(hit: &SearchHit) -> String {
    if let Some(id) = hit.clip_id.as_deref() {
        return format!("clip:{id}");
    }
    if let Some(key) = hit.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("binding:{}", key.to_uppercase());
    }
    if let Some(action) = hit.action {
        if hit.path.is_none() && hit.url.is_none() {
            return format!("action:{action:?}");
        }
    }
    if let Some(url) = hit.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("url:{}", url.to_lowercase());
    }
    if let Some(path) = hit.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("path:{}", path.to_lowercase());
    }
    format!("title:{}", hit.title.to_lowercase())
}

fn recent_identity(item: &RecentLaunch) -> String {
    if let Some(key) = item.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("binding:{}", key.to_uppercase());
    }
    if let Some(action) = item.action {
        if item.path.as_deref().map(str::trim).unwrap_or("").is_empty() {
            return format!("action:{action:?}");
        }
    }
    if let Some(path) = item
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("path:{}", path.to_lowercase());
    }
    format!("title:{}", item.title.to_lowercase())
}

fn hit_from_app(app: &AppEntry, kind: SearchKind) -> SearchHit {
    SearchHit {
        kind,
        title: app.name.clone(),
        subtitle: app.path.clone(),
        score: 0,
        path: Some(app.path.clone()),
        key: None,
        action: None,
        clip_id: None,
        url: None,
        binding_type: Some(BindingType::App),
    }
}

fn hit_from_binding(b: &Binding, kind: SearchKind) -> Option<SearchHit> {
    let subtitle = match b.binding_type {
        BindingType::App | BindingType::Folder => b
            .path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&b.key)
            .to_string(),
        BindingType::Url => b
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&b.key)
            .to_string(),
        BindingType::Action => b
            .action
            .map(|id| actions::label(&id).to_string())
            .unwrap_or_else(|| b.key.clone()),
    };
    Some(SearchHit {
        kind,
        title: if b.title.trim().is_empty() {
            b.key.clone()
        } else {
            b.title.clone()
        },
        subtitle: format!("{} · {subtitle}", b.key),
        score: 0,
        path: b.path.clone(),
        key: Some(b.key.clone()),
        action: b.action,
        clip_id: None,
        url: b.url.clone(),
        binding_type: Some(b.binding_type),
    })
}

fn hit_from_recent(item: &RecentLaunch, kind: SearchKind) -> Option<SearchHit> {
    let title = item.title.trim();
    if title.is_empty() && item.key.is_none() && item.path.is_none() {
        return None;
    }
    let subtitle = if !item.detail.trim().is_empty() {
        item.detail.clone()
    } else if let Some(key) = item.key.as_deref() {
        key.to_string()
    } else {
        item.path.clone().unwrap_or_default()
    };
    Some(SearchHit {
        kind,
        title: if title.is_empty() {
            subtitle.clone()
        } else {
            item.title.clone()
        },
        subtitle,
        score: 0,
        path: item.path.clone(),
        key: item.key.clone(),
        action: item.action,
        clip_id: None,
        url: if item.binding_type == Some(BindingType::Url) {
            Some(item.detail.clone())
        } else {
            None
        },
        binding_type: item.binding_type,
    })
}

fn score_binding(b: &Binding, query: &str) -> Option<i32> {
    let extra = match b.binding_type {
        BindingType::App | BindingType::Folder => b.path.clone().unwrap_or_default(),
        BindingType::Url => b.url.clone().unwrap_or_default(),
        BindingType::Action => b
            .action
            .map(|id| actions::label(&id).to_string())
            .unwrap_or_default(),
    };
    let keywords = format!("{} {}", build_keywords(&b.title), b.key);
    let mut best = score_fields(&b.title, &keywords, &extra, query).unwrap_or(0);
    let key_l = b.key.to_lowercase();
    let q = query.trim().to_lowercase();
    if key_l == q {
        best = best.max(1100);
    } else if key_l.starts_with(&q) {
        best = best.max(950);
    }
    if best == 0 {
        None
    } else {
        Some(best)
    }
}

fn score_recent(item: &RecentLaunch, query: &str) -> Option<i32> {
    let extra = format!("{} {}", item.detail, item.path.clone().unwrap_or_default());
    let keywords = format!(
        "{} {}",
        build_keywords(&item.title),
        item.key.clone().unwrap_or_default()
    );
    score_fields(&item.title, &keywords, &extra, query)
}

fn recency_boost_index(pos: Option<usize>) -> i32 {
    match pos {
        Some(i) if i < 10 => 180 - i as i32 * 16,
        _ => 0,
    }
}

fn recency_boost_path(path: &str, recents: &[RecentLaunch]) -> i32 {
    let p = path.trim();
    if p.is_empty() {
        return 0;
    }
    recency_boost_index(recents.iter().position(|r| {
        r.path
            .as_deref()
            .is_some_and(|rp| rp.eq_ignore_ascii_case(p))
    }))
}

fn recency_boost_for(b: &Binding, recents: &[RecentLaunch]) -> i32 {
    recency_boost_index(recents.iter().position(|r| {
        r.key
            .as_deref()
            .is_some_and(|k| k.eq_ignore_ascii_case(&b.key))
    }))
}

fn is_favorite_path(path: &str, favorites: &[RecentLaunch]) -> bool {
    let p = path.trim();
    if p.is_empty() {
        return false;
    }
    favorites.iter().any(|f| {
        f.path
            .as_deref()
            .is_some_and(|fp| fp.eq_ignore_ascii_case(p))
    })
}

fn clip_preview(text: &str) -> String {
    let t = text.replace('\n', " ").trim().to_string();
    if t.is_empty() {
        "（空文本）".into()
    } else if t.chars().count() > 80 {
        let s: String = t.chars().take(80).collect();
        format!("{s}…")
    } else {
        t
    }
}

/// Score `query` against a name + keyword blob + extra (path/url). `None` = no match.
pub fn score_fields(name: &str, keywords: &str, extra: &str, query: &str) -> Option<i32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let name_l = name.to_lowercase();
    let extra_l = extra.to_lowercase();
    let compact: String = name_l
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .collect();

    let mut best = 0i32;
    if name_l == q {
        best = best.max(1200);
    }
    if name_l.starts_with(&q) {
        best = best.max(1000);
    }
    if compact.starts_with(&q) {
        best = best.max(920);
    }
    if compact.contains(&q) {
        best = best.max(540);
    }
    if name_l.contains(&q) {
        best = best.max(500);
    }

    for token in keywords.split_whitespace() {
        let t = token.to_lowercase();
        if t == q {
            best = best.max(860);
        } else if t.starts_with(&q) {
            best = best.max(780);
        } else if t.contains(&q) {
            best = best.max(420);
        }
    }

    if extra_l.contains(&q) {
        best = best.max(180);
    }

    if q.len() >= 2 && is_subsequence(&q, &name_l) {
        best = best.max(300);
    }
    if q.len() >= 2 && is_subsequence(&q, &compact) {
        best = best.max(280);
    }

    if best == 0 {
        None
    } else {
        Some(best)
    }
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    for nc in needle.chars() {
        loop {
            match it.next() {
                Some(hc) if hc == nc => break,
                Some(_) => continue,
                None => return false,
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::RecentLaunchKind;

    fn app(name: &str, path: &str) -> AppEntry {
        AppEntry {
            keywords: build_keywords(name),
            name: name.into(),
            path: path.into(),
        }
    }

    fn recent_app(title: &str, path: &str) -> RecentLaunch {
        RecentLaunch {
            kind: RecentLaunchKind::App,
            title: title.into(),
            detail: path.into(),
            key: None,
            path: Some(path.into()),
            binding_type: Some(BindingType::App),
            action: None,
            launched_at: 1,
        }
    }

    #[test]
    fn empty_query_lists_recents_then_favorites() {
        let recents = vec![recent_app("Chrome", "C:/chrome.exe")];
        let favorites = vec![recent_app("Code", "C:/code.exe")];
        let apps = vec![app("Zed", "C:/zed.exe")];
        let hits = unified_search(
            UnifiedSearchSource {
                apps: &apps,
                bindings: &[],
                recents: &recents,
                favorites: &favorites,
                clips: &[],
            },
            "",
            20,
        );
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Chrome");
        assert_eq!(hits[0].kind, SearchKind::Recent);
        assert_eq!(hits[1].title, "Code");
        assert_eq!(hits[1].kind, SearchKind::Favorite);
        assert!(hits.iter().all(|h| h.title != "Zed"));
    }

    #[test]
    fn weixin_matches_pinyin() {
        let apps = vec![app("微信", "C:/WeChat.exe")];
        let wx = unified_search(
            UnifiedSearchSource {
                apps: &apps,
                bindings: &[],
                recents: &[],
                favorites: &[],
                clips: &[],
            },
            "wx",
            10,
        );
        assert_eq!(wx.len(), 1);
        let full = unified_search(
            UnifiedSearchSource {
                apps: &apps,
                bindings: &[],
                recents: &[],
                favorites: &[],
                clips: &[],
            },
            "weixin",
            10,
        );
        assert_eq!(full.len(), 1);
    }

    #[test]
    fn query_finds_binding_and_clip_and_action() {
        let bindings = vec![Binding {
            key: "G".into(),
            binding_type: BindingType::Url,
            path: None,
            url: Some("https://github.com".into()),
            action: None,
            title: "GitHub".into(),
        }];
        let clips = vec![ClipNeedle {
            id: "c1".into(),
            title: "deploy token abc".into(),
            extra: String::new(),
        }];
        let hits = unified_search(
            UnifiedSearchSource {
                apps: &[],
                bindings: &bindings,
                recents: &[],
                favorites: &[],
                clips: &clips,
            },
            "git",
            20,
        );
        assert!(hits
            .iter()
            .any(|h| h.kind == SearchKind::Binding && h.title == "GitHub"));

        let clip_hits = unified_search(
            UnifiedSearchSource {
                apps: &[],
                bindings: &[],
                recents: &[],
                favorites: &[],
                clips: &clips,
            },
            "deploy",
            20,
        );
        assert_eq!(clip_hits[0].kind, SearchKind::Clip);

        let action_hits = unified_search(
            UnifiedSearchSource {
                apps: &[],
                bindings: &[],
                recents: &[],
                favorites: &[],
                clips: &[],
            },
            "jietu",
            20,
        );
        assert!(
            action_hits
                .iter()
                .any(|h| h.action == Some(ActionId::Screenshot)),
            "截图 should match pinyin jietu: {:?}",
            action_hits.iter().map(|h| &h.title).collect::<Vec<_>>()
        );
    }

    #[test]
    fn recency_boosts_matching_app() {
        let apps = vec![
            app("Alpha Editor", "C:/alpha.exe"),
            app("Beta Editor", "C:/beta.exe"),
        ];
        let recents = vec![recent_app("Beta Editor", "C:/beta.exe")];
        let hits = unified_search(
            UnifiedSearchSource {
                apps: &apps,
                bindings: &[],
                recents: &recents,
                favorites: &[],
                clips: &[],
            },
            "editor",
            10,
        );
        assert_eq!(hits[0].title, "Beta Editor");
    }
}
