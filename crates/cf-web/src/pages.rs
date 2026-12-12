//! Dashboard pages (SSR skeleton). Content is drawn by `app.js` via the JSON API + SSE:
//! a single source of truth, live updates without page reloads.
//!
//! Design language: DESIGN.md (origin: linear.app). Dark by default, the light theme is
//! derived from the same tokens; the choice is applied before first paint by a small
//! script in the head.
//!
//! Language: the `cf_lang` cookie (`en` default, `tr`); all page strings come through
//! `crate::i18n`. The EN/TR button writes the cookie client-side and reloads the page.

use crate::i18n::{t, Lang, Msg};

/// Applies the theme before first paint (no FOUC).
const THEME_BOOT: &str = r#"<script>(function(){try{var t=localStorage.getItem("cf-theme");if(t!=="light"&&t!=="dark")t=window.matchMedia&&matchMedia("(prefers-color-scheme: light)").matches?"light":"dark";document.documentElement.dataset.theme=t;}catch(e){document.documentElement.dataset.theme="dark";}})();</script>"#;

/// Theme button: two icons, CSS shows one depending on the active theme.
fn theme_btn(lang: Lang) -> String {
    format!(
        r#"<button type="button" class="theme-toggle" id="theme-toggle" title="{}" aria-label="{}">
  <svg class="icon-sun" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>
  <svg class="icon-moon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.8A8.5 8.5 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z"/></svg>
</button>"#,
        esc(t(Msg::ThemeTip, lang)),
        esc(t(Msg::ThemeAria, lang))
    )
}

/// EN / TR segmented button (DESIGN.md language section): the active segment gets surface-3 + ink.
/// app.js/login.js catches the click: writes the `cf_lang` cookie, reloads the page.
fn lang_toggle(lang: Lang) -> String {
    let seg = |l: Lang| {
        let on = l == lang;
        format!(
            r#"<button type="button" class="lang-seg{}" data-lang="{}" aria-pressed="{}">{}</button>"#,
            if on { " on" } else { "" },
            l.code(),
            if on { "true" } else { "false" },
            l.code().to_uppercase()
        )
    };
    format!(
        r#"<div class="lang-toggle" id="lang-toggle" role="group" aria-label="{}">{}{}</div>"#,
        esc(t(Msg::LangAria, lang)),
        seg(Lang::En),
        seg(Lang::Tr)
    )
}

const ICON_CATALOG: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7.5" height="7.5" rx="1.6"/><rect x="13.5" y="3" width="7.5" height="7.5" rx="1.6"/><rect x="3" y="13.5" width="7.5" height="7.5" rx="1.6"/><rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.6"/></svg>"#;
const ICON_QUEUE: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v11"/><path d="m8 10 4 4 4-4"/><path d="M5 21h14"/></svg>"#;
const ICON_UPDATES: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20V9"/><path d="m7 14 5-5 5 5"/><path d="M4 4h16"/></svg>"#;
const ICON_SETTINGS: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 6h9"/><path d="M17 6h3"/><circle cx="15" cy="6" r="2"/><path d="M4 12h3"/><path d="M11 12h9"/><circle cx="9" cy="12" r="2"/><path d="M4 18h9"/><path d="M17 18h3"/><circle cx="15" cy="18" r="2"/></svg>"#;
// Settings section menu icons (same drawing language: 24 viewBox, thin stroke).
const ICON_USER: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4 21c.8-3.8 3.9-6 8-6s7.2 2.2 8 6"/></svg>"#;
const ICON_KEY: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="7.5" cy="15.5" r="4"/><path d="m10.4 12.6 8.1-8.1"/><path d="m15.5 7.5 2.5 2.5"/><path d="m18.5 4.5 2 2"/></svg>"#;
const ICON_GLOBE: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3a13.5 13.5 0 0 1 0 18 13.5 13.5 0 0 1 0-18"/></svg>"#;
const ICON_TERMINAL: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="m7 9.5 3 2.5-3 2.5"/><path d="M13 15h4"/></svg>"#;
const ICON_DISK: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5.5" rx="8" ry="3"/><path d="M4 5.5v13c0 1.7 3.6 3 8 3s8-1.3 8-3v-13"/><path d="M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3"/></svg>"#;
const ICON_CLOUD: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 19A4.5 4.5 0 1 1 7.4 10a6 6 0 0 1 11.6 1.9A4 4 0 0 1 18 19Z"/></svg>"#;
const ICON_DOWNLOAD: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v11"/><path d="m8 10 4 4 4-4"/><path d="M5 21h14"/></svg>"#;
const ICON_USERS: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c.7-3.3 3.4-5 6.5-5s5.8 1.7 6.5 5"/><path d="M16 4.7a3.5 3.5 0 0 1 0 6.6"/><path d="M17.8 15.2c2.1.7 3.5 2.3 3.7 4.8"/></svg>"#;
const ICON_TOOL: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/></svg>"#;

/// General HTML skeleton. `active`: top bar Nav highlight; `page`: `body[data-page]`
/// (app.js picks the page boot from it — on `/models` pages the Nav stays on "Catalog"
/// active while JS boots the `models` page).
fn shell(title: &str, body: &str, active: &str, page: &str, lang: Lang) -> String {
    let nav = |id: &str| if active == id { "active" } else { "" };
    format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark light">
<title>{title} · CosmicFace</title>
<link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='9' fill='%23ff7b39'/%3E%3Cpath d='M15.2 10.4A5.8 5.8 0 1 0 15.2 21.6M19 22V10h6M19 16h5' stroke='%231a1205' stroke-width='3' fill='none' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E">
{theme_boot}
<link rel="preload" href="/assets/fonts/inter-latin.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/assets/app.css?v={ver}">
</head>
<body data-page="{page}">
<header class="topbar">
  <a class="brand" href="/"><span class="logo" aria-hidden="true">CF</span><b>CosmicFace</b><span class="tag">{brand_tag}</span></a>
  <nav>
    <a href="/" class="{c}" title="{nav_catalog}">{i_cat}<span class="nav-label">{nav_catalog}</span></a>
    <a href="/queue" class="{q}" title="{nav_queue}">{i_q}<span class="nav-label">{nav_queue}</span> <span id="nav-active" class="count hidden"></span></a>
    <a href="/?updates=1" id="nav-updates" class="hidden" title="{nav_upd_tip}">{i_u}<span class="nav-label">{nav_updates}</span> <span id="nav-upd" class="count"></span></a>
    <a href="/settings" class="{s}" title="{nav_settings}">{i_s}<span class="nav-label">{nav_settings}</span></a>
  </nav>
  <span id="conn" class="conn" title="{conn_live}"></span>
  {lang_toggle}
  {theme_btn}
  <span id="me-chip" class="me-chip" title="{session_tip}"></span>
  <form method="post" action="/logout" class="inline-form"><button type="submit" class="btn small ghost">{logout}</button></form>
</header>
<main>
{body}
</main>
<div id="toasts" aria-live="polite"></div>
<script src="/assets/app.js?v={ver}" defer></script>
</body>
</html>"#,
        lang = lang.code(),
        title = title,
        page = page,
        c = nav("catalog"),
        q = nav("queue"),
        s = nav("settings"),
        body = body,
        ver = crate::assets::version(),
        theme_boot = THEME_BOOT,
        brand_tag = t(Msg::BrandTag, lang),
        nav_catalog = t(Msg::NavCatalog, lang),
        nav_queue = t(Msg::NavQueue, lang),
        nav_updates = t(Msg::NavUpdates, lang),
        nav_upd_tip = t(Msg::NavUpdatesTip, lang),
        nav_settings = t(Msg::NavSettings, lang),
        conn_live = t(Msg::ConnLive, lang),
        session_tip = t(Msg::SessionTip, lang),
        logout = t(Msg::LogOut, lang),
        lang_toggle = lang_toggle(lang),
        theme_btn = theme_btn(lang),
        i_cat = ICON_CATALOG,
        i_q = ICON_QUEUE,
        i_u = ICON_UPDATES,
        i_s = ICON_SETTINGS,
    )
}
/// Repo card skeletons (loading state): two pulsing cards (DESIGN.md).
fn repo_skeletons() -> String {
    r#"<div class="repo-card skel-card" aria-hidden="true">
      <div class="repo-card-head">
        <div class="skel skel-icon"></div>
        <div class="skel-lines">
          <div class="skel" style="height:12px;width:62%"></div>
          <div class="skel" style="height:9px;width:38%"></div>
        </div>
      </div>
      <div class="skel" style="height:16px;width:84%;border-radius:999px"></div>
      <div class="repo-foot">
        <div class="skel" style="height:9px;width:48%"></div>
        <div class="skel" style="height:4px;width:100%"></div>
      </div>
    </div>
    <div class="repo-card skel-card" aria-hidden="true">
      <div class="repo-card-head">
        <div class="skel skel-icon"></div>
        <div class="skel-lines">
          <div class="skel" style="height:12px;width:48%"></div>
          <div class="skel" style="height:9px;width:30%"></div>
        </div>
      </div>
      <div class="skel" style="height:16px;width:64%;border-radius:999px"></div>
      <div class="repo-foot">
        <div class="skel" style="height:9px;width:40%"></div>
        <div class="skel" style="height:4px;width:100%"></div>
      </div>
    </div>"#
        .to_string()
}

/// Maker tile skeletons (home page grid).
fn maker_skeletons() -> String {
    let tile = r#"<div class="maker-tile skel-card" aria-hidden="true">
      <div class="skel" style="width:40px;height:40px;border-radius:10px;flex:none"></div>
      <div class="skel-lines">
        <div class="skel" style="height:11px;width:64%"></div>
        <div class="skel" style="height:8px;width:40%"></div>
      </div>
    </div>"#;
    tile.repeat(4)
}

/// Model detail dialog: shared by the catalog, `/models` and maker pages
/// (cards open the dialog on every page).
fn detail_dialog(lang: Lang) -> String {
    format!(
        r#"<dialog id="detail" class="dialog">
  <div class="dialog-head">
    <div id="detail-icon" class="repo-icon"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2 3 7v10l9 5 9-5V7Z"/><path d="M3 7l9 5 9-5"/><path d="M12 12v10"/></svg></div>
    <div>
      <h3 id="detail-title">…</h3>
      <div id="detail-sub" class="sub"></div>
    </div>
    <button class="icon-btn close-x" data-action="close-detail" aria-label="{close}">×</button>
  </div>
  <div id="detail-stats" class="detail-stats"></div>
  <div id="detail-tabs" class="dialog-tabs"></div>
  <div id="detail-body" class="dialog-body"></div>
</dialog>"#,
        close = t(Msg::Close, lang)
    )
}

/// List page toolbar: search, kind, sorting, update check, cleanup.
/// (The old home page toolbar; behaviors and confirm dialogs unchanged.)
fn models_toolbar(lang: Lang) -> String {
    format!(
        r#"<div class="repo-toolbar">
      <input type="search" id="repo-filter" class="filter" placeholder="{repo_filter_ph}" aria-label="{repo_filter_aria}">
      <select id="repo-kind" class="filter" aria-label="{kind_aria}">
        <option value="">{kind_all}</option>
        <option value="model">{kind_models}</option>
        <option value="dataset">{kind_datasets}</option>
      </select>
      <select id="repo-sort" class="filter" aria-label="{sort_aria}">
        <option value="recent">{sort_recent}</option>
        <option value="name">{sort_name}</option>
        <option value="maker">{sort_maker}</option>
      </select>
      <button class="btn small" id="btn-check-updates" title="{check_updates_tip}">{check_updates}</button>
      <button class="btn small ghost" id="btn-prune" title="{cleanup_tip}">{cleanup}</button>
    </div>"#,
        repo_filter_ph = t(Msg::RepoFilterPh, lang),
        repo_filter_aria = t(Msg::RepoFilterAria, lang),
        kind_aria = t(Msg::KindAria, lang),
        kind_all = t(Msg::KindAll, lang),
        kind_models = t(Msg::KindModels, lang),
        kind_datasets = t(Msg::KindDatasets, lang),
        sort_aria = t(Msg::SortAria, lang),
        sort_recent = t(Msg::SortRecent, lang),
        sort_name = t(Msg::SortName, lang),
        sort_maker = t(Msg::SortMaker, lang),
        check_updates_tip = t(Msg::CheckUpdatesTip, lang),
        check_updates = t(Msg::CheckUpdates, lang),
        cleanup_tip = t(Msg::CleanupTip, lang),
        cleanup = t(Msg::Cleanup, lang),
    )
}

/// Shared body of `/models` and `/models/{org}`. `head`: content before the title
/// (the back link on the maker page); `title_html`: h1 content (caller escapes).
fn models_body(lang: Lang, head: &str, title_html: &str) -> String {
    format!(
        r#"
<div class="page-head">
  {head}
  <h1 id="models-title"><span id="models-title-text">{title}</span> <span class="count soft hidden" id="repo-count"></span></h1>
</div>
<section class="panel models-panel">
  {toolbar}
  <div id="repo-cards" class="repo-grid" aria-busy="true">
    {skeletons}
  </div>
  <nav id="pager" class="pager" aria-label="{pager_aria}"></nav>
</section>
{dialog}"#,
        head = head,
        title = title_html,
        toolbar = models_toolbar(lang),
        skeletons = repo_skeletons(),
        pager_aria = t(Msg::PagerAria, lang),
        dialog = detail_dialog(lang),
    )
}

/// All models (`/models`): search/kind/sorting + pagination (state in the URL query).
pub fn models(lang: Lang) -> String {
    let body = models_body(lang, "", &t(Msg::ModelsTitle, lang).to_string());
    shell(&t(Msg::NavCatalog, lang), &body, "catalog", "models", lang)
}

/// Maker page (`/models/{org}`): the same list view; the org arrives validated
/// server-side (app.rs); the title text is mapped to the display name client-side (app.js).
pub fn maker(lang: Lang, org: &str) -> String {
    let head = format!(r#"<a class="back-link" href="/models">{}</a>"#, esc(t(Msg::BackToModels, lang)));
    let body = models_body(lang, &head, &esc(org));
    shell(&t(Msg::NavCatalog, lang), &body, "catalog", "models", lang)
}

/// Catalog: add an HF link (preview + file selection), recently downloaded, makers,
/// recent downloads (job list). The full repo list moved to the `/models` pages
/// (DESIGN.md catalog structure, 2026-12-12).
pub fn catalog(lang: Lang) -> String {
    let body = format!(
        r#"
<section class="hero">
  <div class="eyebrow">{hero_eyebrow}</div>
  <div class="hero-text">
    <h1>{hero_h1}</h1>
    <p>{hero_sub}</p>
  </div>
  <form id="add-form" class="add-form" autocomplete="off">
    <input type="text" id="hf-url" placeholder="https://huggingface.co/unsloth/Qwen3-8B-GGUF" aria-label="{hero_input_aria}" required spellcheck="false">
    <button type="submit" class="btn primary" id="preview-btn">{preview}</button>
  </form>
  <div id="hero-examples" class="hero-examples" aria-label="{examples_aria}"></div>
  <div id="preview" class="hidden"></div>
</section>

<section class="stats" id="stats" aria-label="{stats_aria}">
  <div class="stat ok">
    <span class="stat-icon"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14c0 1.7 3.6 3 8 3s8-1.3 8-3V5"/><path d="M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3"/></svg></span>
    <span class="stat-label">{stat_stored}</span><b class="stat-num" id="st-stored">—</b>
    <span class="stat-cap">{stat_stored_cap}</span>
  </div>
  <div class="stat">
    <span class="stat-icon"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 10h18"/><circle cx="7" cy="16" r="1"/></svg></span>
    <span class="stat-label">{stat_free}</span><b class="stat-num" id="st-free">—</b>
    <span class="stat-cap">{stat_free_cap}</span>
  </div>
  <div class="stat">
    <span class="stat-icon"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/></svg></span>
    <span class="stat-label">{stat_repos}</span><b class="stat-num" id="st-repos">—</b>
    <span class="stat-cap">{stat_repos_cap}</span>
  </div>
  <div class="stat accent">
    <span class="stat-icon"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v11"/><path d="m8 10 4 4 4-4"/><path d="M5 21h14"/></svg></span>
    <span class="stat-label">{stat_active}</span><b class="stat-num" id="st-active">—</b>
    <span class="stat-cap" id="st-active-cap" data-idle="{stat_active_cap}">{stat_active_cap}</span>
  </div>
</section>

<section>
  <div class="panel-head">
    <div class="section-title"><h2>{recent_repos}</h2></div>
    <a href="/models" class="btn small">{all_models} →</a>
  </div>
  <div id="recent-cards" class="repo-grid" aria-busy="true">
    {skeletons}
  </div>
</section>

<section>
  <div class="panel-head">
    <div class="section-title"><h2>{makers}</h2></div>
  </div>
  <div id="makers-grid" class="makers-grid" aria-busy="true">
    {maker_skel}
  </div>
</section>

<section class="panel">
  <div class="panel-head">
    <div>
      <h2>{recent_downloads}</h2>
      <div class="sub">{recent_sub}</div>
    </div>
    <a href="/queue" class="link">{full_queue}</a>
  </div>
  <div id="recent-jobs" class="job-list" aria-busy="true">
    <div class="skel-rows" aria-hidden="true">
      <div class="skel-row"><div class="skel" style="height:11px;width:44%"></div><div class="skel" style="height:8px;width:100%"></div></div>
      <div class="skel-row"><div class="skel" style="height:11px;width:56%"></div><div class="skel" style="height:8px;width:100%"></div></div>
      <div class="skel-row"><div class="skel" style="height:11px;width:38%"></div><div class="skel" style="height:8px;width:100%"></div></div>
    </div>
  </div>
</section>

{dialog}"#,
        hero_eyebrow = t(Msg::HeroEyebrow, lang),
        hero_h1 = t(Msg::HeroH1, lang),
        hero_sub = t(Msg::HeroSub, lang),
        hero_input_aria = t(Msg::HeroInputAria, lang),
        preview = t(Msg::Preview, lang),
        examples_aria = t(Msg::ExamplesAria, lang),
        stats_aria = t(Msg::StatsAria, lang),
        stat_stored = t(Msg::StatStored, lang),
        stat_stored_cap = t(Msg::StatStoredCap, lang),
        stat_free = t(Msg::StatFree, lang),
        stat_free_cap = t(Msg::StatFreeCap, lang),
        stat_repos = t(Msg::StatRepos, lang),
        stat_repos_cap = t(Msg::StatReposCap, lang),
        stat_active = t(Msg::StatActive, lang),
        stat_active_cap = t(Msg::StatActiveCap, lang),
        recent_repos = t(Msg::RecentRepos, lang),
        all_models = t(Msg::AllModels, lang),
        skeletons = repo_skeletons(),
        makers = t(Msg::Makers, lang),
        maker_skel = maker_skeletons(),
        recent_downloads = t(Msg::RecentDownloads, lang),
        recent_sub = t(Msg::RecentSub, lang),
        full_queue = t(Msg::FullQueue, lang),
        dialog = detail_dialog(lang),
    );
    shell(&t(Msg::NavCatalog, lang), &body, "catalog", "catalog", lang)
}

/// Queue: all jobs, filter tabs, live progress.
pub fn queue(lang: Lang) -> String {
    let body = format!(
        r#"
<section class="panel">
  <div class="panel-head">
    <div>
      <h2>{queue_title}</h2>
      <div class="sub" id="queue-summary"></div>
    </div>
    <div class="tabs" id="job-tabs">
      <button class="tab active" data-filter="all">{kind_all}</button>
      <button class="tab" data-filter="active">{filter_active}</button>
      <button class="tab" data-filter="done">{filter_done}</button>
      <button class="tab" data-filter="failed">{filter_failed}</button>
    </div>
  </div>
  <div id="job-rows" class="job-list queue-groups" aria-busy="true">
    <div class="skel-rows" aria-hidden="true">
      <div class="skel-row"><div class="skel" style="height:11px;width:46%"></div><div class="skel" style="height:8px;width:100%"></div></div>
      <div class="skel-row"><div class="skel" style="height:11px;width:58%"></div><div class="skel" style="height:8px;width:100%"></div></div>
      <div class="skel-row"><div class="skel" style="height:11px;width:40%"></div><div class="skel" style="height:8px;width:100%"></div></div>
      <div class="skel-row"><div class="skel" style="height:11px;width:52%"></div><div class="skel" style="height:8px;width:100%"></div></div>
    </div>
  </div>
  <nav id="job-pager" class="pager" aria-label="{pager_aria}"></nav>
</section>"#,
        queue_title = t(Msg::QueueTitle, lang),
        kind_all = t(Msg::KindAll, lang),
        filter_active = t(Msg::FilterActive, lang),
        filter_done = t(Msg::FilterDone, lang),
        filter_failed = t(Msg::FilterFailed, lang),
        pager_aria = t(Msg::PagerAria, lang),
    );
    shell(&t(Msg::NavQueue, lang), &body, "queue", "queue", lang)
}

/// Masks a sensitive value: "••••" + last 4 characters (only "••••" when 4 or fewer).
/// Pages and JSON endpoints never return the plain value (STATUS #9).
pub fn mask_secret(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= 4 {
        "••••".to_string()
    } else {
        format!("••••{}", c[c.len() - 4..].iter().collect::<String>())
    }
}

/// Settings section menu item: 36px row, icon + label (DESIGN.md settings-page layout).
fn sm_item(id: &str, label: &str, icon: &str) -> String {
    // r##: so the `="{id}"` sequence in the href does not close the r#" raw string early.
    format!(r##"<a class="sm-item" href="#{id}" data-target="{id}">{icon}<span>{label}</span></a>"##,
        id = id, icon = icon, label = label)
}

/// Menu group: small header label + items.
fn sm_group(title: &str, items: &str) -> String {
    format!(r#"<div class="sm-group"><div class="sm-title">{title}</div>{items}</div>"#)
}

/// "Access" — Client access (admin only; `/dash/settings` is already `needs_admin`).
fn access_section(lang: Lang) -> String {
    format!(
        r#"
<section class="panel settings-panel" id="access">
  <h2>{title}</h2>
  <p class="section-desc">{desc}</p>
  <div class="form-row">
    <div class="fr-label">
      <label for="client-auth-mode">{label}</label>
      <div class="fr-help">{help}</div>
    </div>
    <div class="fr-field fr-narrow">
      <select id="client-auth-mode">
        <option value="off">{mode_off}</option>
        <option value="lan">{mode_lan}</option>
        <option value="all">{mode_all}</option>
      </select>
    </div>
  </div>
  <div id="client-auth-result" class="result hidden"></div>
</section>"#,
        title = t(Msg::AccessTitle, lang),
        desc = t(Msg::AccessDesc, lang),
        label = t(Msg::AccessLabel, lang),
        help = t(Msg::AccessHelp, lang),
        mode_off = t(Msg::ModeOff, lang),
        mode_lan = t(Msg::ModeLan, lang),
        mode_all = t(Msg::ModeAll, lang),
    )
}

/// "Management" — Users (admin only).
fn users_section(lang: Lang) -> String {
    format!(
        r#"
<section class="panel settings-panel" id="users">
  <h2>{title}</h2>
  <p class="section-desc">{desc}</p>
  <form id="user-form" class="form-rows">
    <div class="form-row">
      <div class="fr-label"><label for="nu-name">{username_label}</label></div>
      <div class="fr-field"><input type="text" id="nu-name" placeholder="{username_ph}" maxlength="32" required></div>
    </div>
    <div class="form-row">
      <div class="fr-label"><label for="nu-pass">{pass_label}</label><div class="fr-help">{pass_help}</div></div>
      <div class="fr-field"><input type="password" id="nu-pass" autocomplete="new-password" minlength="8" required></div>
    </div>
    <div class="form-row">
      <div class="fr-label"><label for="nu-role">{role_label}</label></div>
      <div class="fr-field fr-narrow">
        <select id="nu-role">
          <option value="user">{role_user}</option>
          <option value="admin">{role_admin}</option>
        </select>
      </div>
    </div>
    <div class="panel-foot"><button type="submit" class="btn primary">{add_user}</button></div>
  </form>
  <div id="user-result" class="result hidden"></div>
  <div class="row-list" id="user-list" aria-busy="true">
    <div class="skel-rows" aria-hidden="true">
      <div class="skel-row"><div class="skel" style="height:11px;width:48%"></div><div class="skel" style="height:8px;width:30%"></div></div>
      <div class="skel-row"><div class="skel" style="height:11px;width:56%"></div><div class="skel" style="height:8px;width:34%"></div></div>
    </div>
  </div>
</section>"#,
        title = t(Msg::UsersTitle, lang),
        desc = t(Msg::UsersDesc, lang),
        username_label = t(Msg::UsernameLabel, lang),
        username_ph = t(Msg::UsernamePh, lang),
        pass_label = t(Msg::PassLabel, lang),
        pass_help = t(Msg::PassHelp8, lang),
        role_label = t(Msg::RoleLabel, lang),
        role_user = t(Msg::RoleUserOpt, lang),
        role_admin = t(Msg::RoleAdminOpt, lang),
        add_user = t(Msg::AddUser, lang),
    )
}

/// "Management" — Maintenance (admin only; the prune endpoint is `needs_admin`).
fn maintenance_section(lang: Lang) -> String {
    format!(
        r#"
<section class="panel settings-panel" id="maintenance">
  <h2>{title}</h2>
  <p class="section-desc">{desc}</p>
  <div class="panel-foot">
    <button type="button" id="btn-notify" class="btn">{notify_btn}</button>
    <button type="button" id="btn-prune-settings" class="btn ghost danger">{prune_btn}</button>
  </div>
  <div id="prune-result" class="result hidden"></div>
</section>"#,
        title = t(Msg::MaintTitle, lang),
        desc = t(Msg::MaintDesc, lang),
        notify_btn = t(Msg::NotifyBtn, lang),
        prune_btn = t(Msg::PruneBtn, lang),
    )
}

/// Settings page: left section menu + single-column panel content (DESIGN.md
/// settings-page layout). The "Server" (Storage, Hugging Face, Downloads) and
/// "Management" (Users, Maintenance) sections are drawn for admins only; the API
/// endpoints are already protected by `needs_admin` (app.rs) — the filtering here
/// is visibility only and does not loosen authorization.
pub fn settings(cfg: &cf_core::Config, me: &cf_auth::Principal, lang: Lang) -> String {
    let admin = me.is_admin();
    // NAS host/user and proxy are shown masked: fields are left empty, the stored
    // value appears as a placeholder; saving empty means "no change" (STATUS #9).
    let (storage_kind, storage_path, nas_host_ph, nas_share, nas_user_ph) = match &cfg.storage {
        cf_core::config::StorageCfg::Local { path } => (
            crate::i18n::fmt1(Msg::StorageLocalKind, lang, path.display()),
            path.display().to_string(),
            t(Msg::HostPhLan, lang).to_string(),
            String::new(),
            String::new(),
        ),
        cf_core::config::StorageCfg::Smb { host, share, mount, username, .. } => (
            crate::i18n::fmt2(Msg::StorageNasKind, lang, mask_secret(host), mount.display()),
            mount.display().to_string(),
            crate::i18n::fmt1(Msg::SavedPh, lang, mask_secret(host)),
            share.clone(),
            crate::i18n::fmt1(Msg::SavedPh, lang, mask_secret(username)),
        ),
    };
    let proxy_ph = match cfg.upstream.proxy.as_deref() {
        Some(p) => crate::i18n::fmt1(Msg::SavedPh, lang, mask_secret(p)),
        None => "http://proxy:3128".to_string(),
    };
    let (backend_local_sel, backend_smb_sel) = match &cfg.storage {
        cf_core::config::StorageCfg::Local { .. } => ("selected", ""),
        cf_core::config::StorageCfg::Smb { .. } => ("", "selected"),
    };

    // ---- left menu: groups and order as specified in DESIGN.md.
    let mut menu = sm_group(
        t(Msg::GroupAccount, lang),
        &(sm_item("account", t(Msg::MenuAccount, lang), ICON_USER)
            + &sm_item("tokens", t(Msg::MenuTokens, lang), ICON_KEY)),
    );
    let mut access_items = String::new();
    if admin {
        access_items += &sm_item("access", t(Msg::MenuClientAccess, lang), ICON_GLOBE);
    }
    access_items += &sm_item("clients", t(Msg::MenuClientSetup, lang), ICON_TERMINAL);
    menu += &sm_group(t(Msg::GroupAccess, lang), &access_items);
    if admin {
        menu += &sm_group(
            t(Msg::GroupServer, lang),
            &(sm_item("storage", t(Msg::MenuStorage, lang), ICON_DISK)
                + &sm_item("upstream", t(Msg::MenuHf, lang), ICON_CLOUD)
                + &sm_item("jobs", t(Msg::MenuDownloads, lang), ICON_DOWNLOAD)),
        );
        menu += &sm_group(
            t(Msg::GroupManage, lang),
            &(sm_item("users", t(Msg::MenuUsers, lang), ICON_USERS)
                + &sm_item("maintenance", t(Msg::MenuMaintenance, lang), ICON_TOOL)),
        );
    }

    // ---- "Server" sections (admin only).
    let server_sections = if admin {
        format!(
            r#"
<section class="panel settings-panel" id="storage">
  <h2>{storage_title}</h2>
  <p class="section-desc">{storage_kind}</p>
  <form id="storage-form" class="form-rows">
    <div class="form-row">
      <div class="fr-label"><label for="backend">Backend</label><div class="fr-help">{backend_help}</div></div>
      <div class="fr-field fr-narrow">
        <select id="backend">
          <option value="local" {backend_local_sel}>{backend_local_opt}</option>
          <option value="smb" {backend_smb_sel}>{backend_smb_opt}</option>
        </select>
      </div>
    </div>
    <div class="form-row">
      <div class="fr-label"><label for="storage-path">{storage_path_label}</label></div>
      <div class="fr-field"><input type="text" id="storage-path" value="{storage_path}" placeholder="/mnt/nas"></div>
    </div>
    <div class="smb-fields" id="smb-fields" style="display:contents">
      <div class="form-row">
        <div class="fr-label"><label for="nas-host">{nas_host_label}</label><div class="fr-help">{nas_host_help}</div></div>
        <div class="fr-field"><input type="text" id="nas-host" value="" placeholder="{nas_host_ph}"></div>
      </div>
      <div class="form-row">
        <div class="fr-label"><label for="nas-share">{share_label}</label></div>
        <div class="fr-field"><input type="text" id="nas-share" value="{nas_share}" placeholder="models"></div>
      </div>
      <div class="form-row">
        <div class="fr-label"><label for="nas-user">{nas_user_label}</label><div class="fr-help">{nas_user_help}</div></div>
        <div class="fr-field"><input type="text" id="nas-user" value="" autocomplete="username" placeholder="{nas_user_ph}"></div>
      </div>
      <div class="form-row">
        <div class="fr-label"><label for="nas-pass">{pass_label}</label><div class="fr-help">{nas_pass_help}</div></div>
        <div class="fr-field"><input type="password" id="nas-pass" autocomplete="current-password" placeholder="{saved_change_ph}"></div>
      </div>
    </div>
    <div class="panel-foot">
      <button type="submit" class="btn">{test_connection}</button>
      <button type="submit" class="btn primary" id="storage-apply" value="1">{test_and_save}</button>
    </div>
  </form>
  <div id="storage-result" class="result hidden"></div>
  <p class="note">{storage_note}</p>
</section>

<section class="panel settings-panel" id="upstream">
  <h2>Hugging Face</h2>
  <p class="section-desc">{upstream_desc}</p>
  <form id="upstream-form" class="form-rows">
    <div class="form-row">
      <div class="fr-label"><label for="hf-endpoint">{endpoint_label}</label></div>
      <div class="fr-field"><input type="text" id="hf-endpoint" value="{endpoint}"></div>
    </div>
    <div class="form-row">
      <div class="fr-label"><label for="hf-proxy">{proxy_label}</label><div class="fr-help">{proxy_help}</div></div>
      <div class="fr-field"><input type="text" id="hf-proxy" value="" placeholder="{proxy_ph}"></div>
    </div>
    <div class="form-row">
      <div class="fr-label"><label for="hf-token">{hf_token_label}</label><div class="fr-help">{hf_token_help}</div></div>
      <div class="fr-field"><input type="password" id="hf-token" autocomplete="off" placeholder="{token_ph}"></div>
    </div>
    <div class="panel-foot"><button type="submit" class="btn primary">{save_btn}</button></div>
  </form>
  <div id="upstream-result" class="result hidden"></div>
</section>

<section class="panel settings-panel" id="jobs">
  <h2>{jobs_title}</h2>
  <p class="section-desc">{jobs_desc}</p>
  <form id="jobs-form" class="form-rows">
    <div class="form-row">
      <div class="fr-label"><label for="concurrency">{concurrency_label}</label><div class="fr-help">{concurrency_help}</div></div>
      <div class="fr-field"><input type="number" id="concurrency" value="{concurrency}" min="1" max="8"></div>
    </div>
    <div class="form-row">
      <div class="fr-label"><label for="segments">{segments_label}</label><div class="fr-help">{segments_help}</div></div>
      <div class="fr-field"><input type="number" id="segments" value="{segments}" min="1" max="16"></div>
    </div>
    <div class="panel-foot"><button type="submit" class="btn primary">{save_btn}</button></div>
  </form>
  <div id="jobs-result" class="result hidden"></div>
  <p class="note">{jobs_note}</p>
</section>"#,
            storage_title = t(Msg::StorageTitle, lang),
            storage_kind = esc(&storage_kind),
            backend_help = t(Msg::BackendHelp, lang),
            backend_local_opt = t(Msg::BackendLocalOpt, lang),
            backend_smb_opt = t(Msg::BackendSmbOpt, lang),
            storage_path_label = t(Msg::StoragePathLabel, lang),
            storage_path = esc(&storage_path),
            nas_host_label = t(Msg::NasHostLabel, lang),
            nas_host_help = t(Msg::NasHostHelp, lang),
            nas_host_ph = esc(&nas_host_ph),
            share_label = t(Msg::ShareLabel, lang),
            nas_share = esc(&nas_share),
            nas_user_label = t(Msg::NasUserLabel, lang),
            nas_user_help = t(Msg::NasUserHelp, lang),
            nas_user_ph = esc(&nas_user_ph),
            pass_label = t(Msg::PassLabel, lang),
            nas_pass_help = t(Msg::NasPassHelp, lang),
            saved_change_ph = t(Msg::SavedChangePh, lang),
            test_connection = t(Msg::TestConnection, lang),
            test_and_save = t(Msg::TestAndSave, lang),
            storage_note = t(Msg::StorageNote, lang),
            upstream_desc = t(Msg::UpstreamDesc, lang),
            endpoint_label = t(Msg::EndpointLabel, lang),
            proxy_label = t(Msg::ProxyLabel, lang),
            proxy_help = t(Msg::ProxyHelp, lang),
            proxy_ph = esc(&proxy_ph),
            hf_token_label = t(Msg::HfTokenLabel, lang),
            hf_token_help = t(Msg::HfTokenHelp, lang),
            token_ph = if cfg.upstream.token.is_some() { t(Msg::TokenPhSet, lang) } else { t(Msg::TokenPhGated, lang) },
            save_btn = t(Msg::SaveBtn, lang),
            jobs_title = t(Msg::JobsTitle, lang),
            jobs_desc = t(Msg::JobsDesc, lang),
            concurrency_label = t(Msg::ConcurrencyLabel, lang),
            concurrency_help = t(Msg::ConcurrencyHelp, lang),
            segments_label = t(Msg::SegmentsLabel, lang),
            segments_help = t(Msg::SegmentsHelp, lang),
            jobs_note = t(Msg::JobsNote, lang),
            backend_local_sel = backend_local_sel,
            backend_smb_sel = backend_smb_sel,
            endpoint = esc(&cfg.upstream.endpoint),
            concurrency = cfg.jobs.concurrency,
            segments = cfg.jobs.segments,
        )
    } else {
        String::new()
    };

    let body = format!(
        r#"
<div class="settings-layout">
  <nav class="settings-menu" id="settings-menu" aria-label="{menu_aria}">{menu}</nav>
  <div class="settings-content">

    <section class="panel settings-panel" id="account">
      <h2>{account_title}</h2>
      <p class="section-desc">{account_desc_pre} <b id="me-username">{me_name}</b> · {account_role_pre} <span id="me-role">{me_role}</span></p>
      <form id="password-form" class="form-rows">
        <div class="form-row">
          <div class="fr-label"><label for="pw-current">{current_pass}</label></div>
          <div class="fr-field"><input type="password" id="pw-current" autocomplete="current-password"></div>
        </div>
        <div class="form-row">
          <div class="fr-label"><label for="pw-new">{new_pass}</label><div class="fr-help">{pass_help}</div></div>
          <div class="fr-field"><input type="password" id="pw-new" autocomplete="new-password"></div>
        </div>
        <div class="form-row">
          <div class="fr-label"><label for="pw-new2">{new_pass2}</label></div>
          <div class="fr-field"><input type="password" id="pw-new2" autocomplete="new-password"></div>
        </div>
        <div class="panel-foot"><button type="submit" class="btn primary">{change_pass}</button></div>
      </form>
      <div id="password-result" class="result hidden"></div>
    </section>

    <section class="panel settings-panel" id="tokens">
      <h2>{tokens_title}</h2>
      <p class="section-desc">{tokens_desc}</p>
      <form id="token-form" class="form-rows">
        <div class="form-row">
          <div class="fr-label"><label for="token-name">{token_name_label}</label><div class="fr-help">{token_name_help}</div></div>
          <div class="fr-field"><input type="text" id="token-name" maxlength="40" required></div>
        </div>
        <div class="form-row">
          <div class="fr-label"><label for="token-days">{token_days_label}</label></div>
          <div class="fr-field fr-narrow">
            <select id="token-days">
              <option value="0">{days_none}</option>
              <option value="30">{days_30}</option>
              <option value="90">{days_90}</option>
              <option value="365">{days_365}</option>
            </select>
          </div>
        </div>
        <div class="panel-foot"><button type="submit" class="btn primary">{create_token}</button></div>
      </form>
      <div id="token-new" class="result hidden"></div>
      <div class="row-list" id="token-list" aria-busy="true">
        <div class="skel-rows" aria-hidden="true">
          <div class="skel-row"><div class="skel" style="height:11px;width:64%"></div><div class="skel" style="height:8px;width:38%"></div></div>
          <div class="skel-row"><div class="skel" style="height:11px;width:52%"></div><div class="skel" style="height:8px;width:30%"></div></div>
        </div>
      </div>
    </section>

    {access_section}

    <section class="panel settings-panel" id="clients">
      <h2>{clients_title}</h2>
      <p class="section-desc">{clients_desc}</p>
      <pre class="snippet" id="client-snippet"></pre>
    </section>

    {server_sections}

    {manage_sections}
  </div>
</div>"#,
        menu_aria = t(Msg::MenuAria, lang),
        menu = menu,
        account_title = t(Msg::AccountTitle, lang),
        account_desc_pre = t(Msg::AccountDescPre, lang),
        account_role_pre = t(Msg::AccountRolePre, lang),
        me_name = esc(&me.username),
        me_role = if me.is_admin() { t(Msg::RoleWordAdmin, lang) } else { t(Msg::RoleWordUser, lang) },
        current_pass = t(Msg::CurrentPassLabel, lang),
        new_pass = t(Msg::NewPassLabel, lang),
        new_pass2 = t(Msg::NewPass2Label, lang),
        pass_help = t(Msg::PassHelp8, lang),
        change_pass = t(Msg::ChangePassBtn, lang),
        tokens_title = t(Msg::TokensTitle, lang),
        tokens_desc = t(Msg::TokensDesc, lang),
        token_name_label = t(Msg::TokenNameLabel, lang),
        token_name_help = t(Msg::TokenNameHelp, lang),
        token_days_label = t(Msg::TokenDaysLabel, lang),
        days_none = t(Msg::DaysNoExpiry, lang),
        days_30 = t(Msg::Days30, lang),
        days_90 = t(Msg::Days90, lang),
        days_365 = t(Msg::Days365, lang),
        create_token = t(Msg::CreateTokenBtn, lang),
        access_section = if admin { access_section(lang) } else { String::new() },
        clients_title = t(Msg::ClientsTitle, lang),
        clients_desc = t(Msg::ClientsDesc, lang),
        server_sections = server_sections,
        manage_sections = if admin {
            users_section(lang) + &maintenance_section(lang)
        } else {
            String::new()
        },
    );
    shell(&t(Msg::NavSettings, lang), &body, "settings", "settings", lang)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Login page. `setup`: no password yet — the first one is being set.
/// `failed`: the last login attempt was wrong.
pub fn login(enabled: bool, next: Option<&str>, failed: bool, lang: Lang) -> String {
    let _ = enabled;
    let action_next = esc(next.unwrap_or("/"));
    let failed_html = match failed {
        true => format!(r#"<div class="login-err">{}</div>"#, esc(t(Msg::LoginFailed, lang))),
        false => String::new(),
    };
    let body = format!(
        r#"
<section class="panel login-panel">
  <div class="login-head">
    <span class="logo big" aria-hidden="true">CF</span>
    <div><h1>CosmicFace</h1><p class="muted small">{login_sub}</p></div>
  </div>
  {failed_html}
  <form id="login-form" method="post" action="/login" class="grid-form login-form">
    <input type="hidden" name="next" value="{action_next}">
    <label>{username_label} <input type="text" id="username" name="username" autocomplete="username" autocapitalize="none" autofocus required></label>
    <label>{pass_label} <input type="password" id="password" name="password" autocomplete="current-password" required></label>
    <div id="pw-err" class="login-err"></div>
    <button type="submit" class="btn primary">{login_title}</button>
  </form>
  <div class="login-foot">
    <span class="muted small">{clients_note}</span>
    <span class="login-foot-actions">{lang_toggle}{theme_btn}</span>
  </div>
</section>"#,
        login_sub = t(Msg::LoginSub, lang),
        username_label = t(Msg::UsernameLabel, lang),
        pass_label = t(Msg::PassLabel, lang),
        login_title = t(Msg::LoginTitle, lang),
        clients_note = t(Msg::ClientsNote, lang),
        lang_toggle = lang_toggle(lang),
        theme_btn = theme_btn(lang),
    );
    shell_plain(&t(Msg::LoginTitle, lang), &body, lang)
}

/// First-password setup page (while the dashboard is still unprotected).
pub fn setup(next: Option<&str>, lang: Lang) -> String {
    setup_with_err(next, false, lang)
}

pub fn setup_with_err(next: Option<&str>, bad_name: bool, lang: Lang) -> String {
    let action_next = esc(next.unwrap_or("/"));
    let err_html = if bad_name {
        format!(r#"<div class="login-err">{}</div>"#, esc(t(Msg::SetupNameErr, lang)))
    } else {
        String::new()
    };
    let body = format!(
        r#"
<section class="panel login-panel">
  <div class="login-head">
    <span class="logo big" aria-hidden="true">CF</span>
    <div><h1>CosmicFace</h1><p class="muted small">{setup_title}</p></div>
  </div>
  <p>{setup_intro}</p>
  {err_html}
  <form id="login-form" method="post" action="/setup" class="grid-form login-form">
    <input type="hidden" name="next" value="{action_next}">
    <label>{username_label} <input type="text" id="username" name="username" autocomplete="username" autocapitalize="none" placeholder="admin" value="admin" autofocus required></label>
    <label>{pass_label} <input type="password" id="password" name="password" autocomplete="new-password" minlength="8" required></label>
    <label>{pass_repeat} <input type="password" id="password2" autocomplete="new-password" minlength="8" required></label>
    <div id="pw-err" class="login-err"></div>
    <button type="submit" class="btn primary">{create_admin}</button>
  </form>
  <div class="login-foot"><span></span><span class="login-foot-actions">{lang_toggle}{theme_btn}</span></div>
</section>"#,
        setup_title = t(Msg::SetupTitle, lang),
        setup_intro = t(Msg::SetupIntro, lang),
        username_label = t(Msg::UsernameLabel, lang),
        pass_label = t(Msg::PassLabel, lang),
        pass_repeat = t(Msg::PassRepeatLabel, lang),
        create_admin = t(Msg::CreateAdminBtn, lang),
        err_html = err_html,
        lang_toggle = lang_toggle(lang),
        theme_btn = theme_btn(lang),
    );
    shell_plain(&t(Msg::SetupTitle, lang), &body, lang)
}

/// Short page shown to first-time-setup visitors coming from the internet (STATUS #8):
/// setup is LAN-only; use `COSMICFACE_ADMIN_PASSWORD` over the internet.
pub fn setup_remote(lang: Lang) -> String {
    let body = format!(
        r#"
<section class="panel login-panel">
  <div class="login-head">
    <span class="logo big" aria-hidden="true">CF</span>
    <div><h1>CosmicFace</h1><p class="muted small">{setup_title}</p></div>
  </div>
  <p>{remote_lan}</p>
  <p class="muted small">{remote_hint}</p>
  <div class="login-foot"><span></span><span class="login-foot-actions">{lang_toggle}{theme_btn}</span></div>
</section>"#,
        setup_title = t(Msg::SetupTitle, lang),
        remote_lan = t(Msg::RemoteLanOnly, lang),
        remote_hint = t(Msg::RemoteHint, lang),
        lang_toggle = lang_toggle(lang),
        theme_btn = theme_btn(lang),
    );
    shell_plain(&t(Msg::SetupTitle, lang), &body, lang)
}

/// Plain skeleton for login/setup (no top bar or navigation).
fn shell_plain(title: &str, body: &str, lang: Lang) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark light">
<title>{title} · CosmicFace</title>
<link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='9' fill='%23ff7b39'/%3E%3Cpath d='M15.2 10.4A5.8 5.8 0 1 0 15.2 21.6M19 22V10h6M19 16h5' stroke='%231a1205' stroke-width='3' fill='none' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E">
{theme_boot}
<link rel="preload" href="/assets/fonts/inter-latin.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/assets/app.css?v={ver}">
</head>
<body class="login-body">
<main class="login-main">
{body}
</main>
<script src="/assets/login.js?v={ver}" defer></script>
</body>
</html>"#,
        lang = lang.code(),
        title = title,
        body = body,
        ver = crate::assets::version(),
        theme_boot = THEME_BOOT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn principal(admin: bool) -> cf_auth::Principal {
        cf_auth::Principal {
            user_id: 1,
            username: "test".to_string(),
            role: if admin { cf_core::model::Role::Admin } else { cf_core::model::Role::User },
        }
    }

    /// Admin sees all sections and menu items (DESIGN.md order and ids).
    #[test]
    fn settings_admin_sees_all_sections() {
        let cfg = cf_core::config::Config::default();
        let html = settings(&cfg, &principal(true), Lang::En);
        for id in [
            "account", "tokens", "access", "clients",
            "storage", "upstream", "jobs", "users", "maintenance",
        ] {
            assert!(html.contains(&format!("id=\"{}\"", id)), "missing section: {}", id);
            assert!(html.contains(&format!("data-target=\"{}\"", id)), "missing menu item: {}", id);
        }
        // Menu order check: Account → Access → Server → Management.
        let order = ["data-target=\"account\"", "data-target=\"tokens\"", "data-target=\"access\"",
                     "data-target=\"clients\"", "data-target=\"storage\"", "data-target=\"upstream\"",
                     "data-target=\"jobs\"", "data-target=\"users\"", "data-target=\"maintenance\""];
        let mut pos = 0usize;
        for t in order {
            let found = html[pos..].find(t).map(|p| pos + p).unwrap_or_else(|| panic!("not in menu: {}", t));
            pos = found + t.len();
        }
    }

    /// A non-admin never sees the "Server" and "Management" groups (or the Client
    /// access panel): neither sections nor menu items (API endpoints are already
    /// protected by `needs_admin`).
    #[test]
    fn settings_plain_user_hides_server_and_admin_sections() {
        let cfg = cf_core::config::Config::default();
        let html = settings(&cfg, &principal(false), Lang::En);
        for id in ["account", "tokens", "clients"] {
            assert!(html.contains(&format!("id=\"{}\"", id)), "missing section: {}", id);
        }
        for id in ["access", "storage", "upstream", "jobs", "users", "maintenance"] {
            assert!(!html.contains(&format!("id=\"{}\"", id)), "must not see without rights: {}", id);
            assert!(!html.contains(&format!("data-target=\"{}\"", id)), "must not be in the menu: {}", id);
        }
        // Sensitive field ids must not leak either.
        for id in ["backend", "nas-host", "hf-token", "nu-name", "btn-prune-settings"] {
            assert!(!html.contains(&format!("id=\"{}\"", id)), "sensitive field leaked: {}", id);
        }
    }

    /// Default language is EN: `<html lang="en">` + English nav labels.
    #[test]
    fn default_lang_is_english() {
        let html = catalog(Lang::En);
        assert!(html.contains("<html lang=\"en\">"), "html lang must be en");
        assert!(html.contains(">Catalog</span>"), "no EN nav label");
        assert!(!html.contains(">Katalog</span>"), "no TR label on the EN page");
        let login_html = login(true, None, false, Lang::En);
        assert!(login_html.contains("<html lang=\"en\">"));
        assert!(login_html.contains("Sign in"));
    }

    /// `cf_lang=tr` renders Turkish nav labels.
    #[test]
    fn tr_lang_renders_turkish() {
        let html = catalog(Lang::Tr);
        assert!(html.contains("<html lang=\"tr\">"), "html lang must be tr");
        assert!(html.contains(">Katalog</span>"), "no TR nav label");
        assert!(html.contains(">Kuyruk</span>"));
        assert!(html.contains(">Ayarlar</span>"));
        assert!(!html.contains(">Catalog</span>"), "no EN label on the TR page");
        let settings_html = settings(&cf_core::config::Config::default(), &principal(true), Lang::Tr);
        assert!(settings_html.contains("İstemci erişimi"));
        assert!(settings_html.contains("Kullanıcılar"));
        let en_settings = settings(&cf_core::config::Config::default(), &principal(true), Lang::En);
        assert!(en_settings.contains("Client access"));
        assert!(en_settings.contains("Users"));
    }

    /// The language toggle exists in every skeleton; the active segment marks the selected language.
    #[test]
    fn lang_toggle_rendered() {
        let html = catalog(Lang::Tr);
        assert!(html.contains("id=\"lang-toggle\""));
        assert!(html.contains("class=\"lang-seg on\" data-lang=\"tr\""));
        assert!(html.contains("class=\"lang-seg\" data-lang=\"en\""));
        let login_html = login(true, None, false, Lang::En);
        assert!(login_html.contains("id=\"lang-toggle\""));
        assert!(login_html.contains("class=\"lang-seg on\" data-lang=\"en\""));
    }

    /// `/models`: toolbar (search/kind/sorting), card grid, pagination and the
    /// detail dialog present; "Catalog" active in the nav; body[data-page]="models".
    #[test]
    fn models_page_renders_list_ui() {
        let en = models(Lang::En);
        assert!(en.contains("data-page=\"models\""));
        assert!(en.contains("href=\"/\" class=\"active\""), "Catalog nav must be active");
        assert!(en.contains(">All models<"), "no EN title");
        for id in ["repo-filter", "repo-kind", "repo-sort", "repo-cards", "pager", "detail",
                   "btn-check-updates", "btn-prune", "repo-count"] {
            assert!(en.contains(&format!("id=\"{}\"", id)), "missing: {}", id);
        }
        for v in ["value=\"recent\"", "value=\"name\"", "value=\"maker\""] {
            assert!(en.contains(v), "missing sort option: {}", v);
        }
        assert!(en.contains(">Download date<") && en.contains(">Name (A→Z)<") && en.contains(">Maker (A→Z)<"));
        let tr = models(Lang::Tr);
        assert!(tr.contains(">Tüm modeller<"), "no TR title");
        assert!(tr.contains(">İndirme tarihi<") && tr.contains(">Üretici (A→Z)<"));
    }

    /// `/models/{org}`: back link + escaped org text (closed to XSS); dialog present.
    #[test]
    fn maker_page_back_link_and_escaping() {
        let html = maker(Lang::En, "google");
        assert!(html.contains("<a class=\"back-link\" href=\"/models\">"));
        assert!(html.contains(">google<"), "org must be in the title");
        assert!(html.contains("id=\"detail\""), "the detail dialog must exist on list pages");
        let evil = maker(Lang::Tr, "<img src=x onerror=alert(1)>");
        assert!(!evil.contains("<img"), "org must not be unescaped");
        assert!(evil.contains("&lt;img"), "unescaped org leaking");
        assert!(!evil.contains(">← All models<"), "no EN text on the TR page");
        assert!(evil.contains(">← Tüm modeller<"));
    }

    /// Home page new layout: recent downloads + makers + job list; the toolbar moved
    /// to the list pages (no search/kind selector on home).
    #[test]
    fn catalog_home_restructured() {
        let en = catalog(Lang::En);
        assert!(en.contains("id=\"recent-cards\""));
        assert!(en.contains("id=\"makers-grid\""));
        assert!(en.contains("id=\"recent-jobs\""));
        assert!(en.contains("href=\"/models\" class=\"btn small\">All models →</a>"));
        assert!(en.contains(">Recently downloaded<") && en.contains(">Makers<"));
        assert!(en.contains("id=\"detail\""), "home cards must open the dialog too");
        for gone in ["repo-filter", "repo-kind", "tag-filter", "btn-check-updates", "btn-prune"] {
            assert!(!en.contains(&format!("id=\"{}\"", gone)), "toolbar must have moved off home: {}", gone);
        }
        let tr = catalog(Lang::Tr);
        assert!(tr.contains(">Son indirilenler<") && tr.contains(">Üreticiler<"));
        assert!(tr.contains(">Tüm modeller →</a>"));
    }

    /// Parameterized settings strings build in both languages (formatting must not panic).
    #[test]
    fn settings_parameterized_strings() {
        let cfg = cf_core::config::Config::default();
        let en = settings(&cfg, &principal(true), Lang::En);
        let tr = settings(&cfg, &principal(true), Lang::Tr);
        assert!(en.contains("Local folder:"), "no EN storage kind");
        assert!(tr.contains("Yerel klasör:"), "no TR storage kind");
    }
}
