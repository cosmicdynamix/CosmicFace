# CosmicFace — Design Language

Source language: `linear.app` (awesome-design-md). CosmicFace's own character: a
calm, deep "space" canvas, a single orange accent, hairline panels, and the
product itself (model cards, download flow) as the hero of the page. Not public
marketing, but a LAN tool one person uses daily: dense yet calm, minimal
technical jargon.

## Principles

- **The canvas is whitespace.** Sections are separated by surface steps +
  hairlines, not by white space.
- **Single chromatic accent:** orange (`--cf-primary`). Only on the primary CTA,
  active tab, focus ring, brand mark, and progress bar. Never as decoration.
- **Color carries meaning:** green = in store/done, blue = model, amber =
  update/warning, red = error/delete. No other colors.
- **The surface ladder** carries the hierarchy (canvas → surface-1 → surface-2 →
  surface-3); shadows are almost never used, only on dialogs and toasts.
- **Typography in one voice:** headings 600 / -0.02em, body 400. No uppercase
  outside display. Numbers use `tabular-nums`.
- **User language:** terms like "snapshot", "manifest", "ETag" never appear in
  the UI; "version", "file", "download" are used instead.

## Tokens

### Dark (default)

| Token | Value | Usage |
|---|---|---|
| `--cf-canvas` | `#08090c` | page background |
| `--cf-surface-1` | `#0e1015` | card, panel |
| `--cf-surface-2` | `#14171d` | inner panel, input |
| `--cf-surface-3` | `#1a1e26` | hover, chip, tab |
| `--cf-hairline` | `#22262f` | 1px border |
| `--cf-hairline-strong` | `#30353f` | input/focus edge |
| `--cf-ink` | `#f4f6f9` | heading, body |
| `--cf-ink-muted` | `#c3c9d4` | secondary text |
| `--cf-ink-subtle` | `#8b92a0` | meta, description |
| `--cf-ink-tertiary` | `#7a8292` | passive, hint |
| `--cf-primary` | `#ff7b39` | accent |
| `--cf-primary-hover` | `#ff9560` | hover |
| `--cf-on-primary` | `#1a1205` | text on accent |
| `--cf-success` | `#3fb950` | in store/done |
| `--cf-info` | `#58a6ff` | model/active |
| `--cf-warn` | `#d9a022` | update/warning |
| `--cf-danger` | `#f85149` | error/delete |

### Light

| Token | Value |
|---|---|
| `--cf-canvas` | `#fafaf8` |
| `--cf-surface-1` | `#ffffff` |
| `--cf-surface-2` | `#f4f4f1` |
| `--cf-surface-3` | `#ebebe7` |
| `--cf-hairline` | `#e4e4df` |
| `--cf-hairline-strong` | `#cfcfc8` |
| `--cf-ink` | `#1b1c1f` |
| `--cf-ink-muted` | `#4b4f57` |
| `--cf-ink-subtle` | `#6b7078` |
| `--cf-ink-tertiary` | `#757b84` |
| `--cf-primary` | `#c24a05` |
| `--cf-primary-hover` | `#a03c03` |
| `--cf-on-primary` | `#ffffff` |
| `--cf-success` | `#1a7f37` |
| `--cf-info` | `#1f6feb` |
| `--cf-warn` | `#9a6700` |
| `--cf-danger` | `#cf222e` |

Theme selection uses the `data-theme` attribute (`dark` / `light`) and is
remembered in `localStorage.cf-theme`; a small script in the head applies it
before the first paint (no FOUC).

### Typography

**Inter (variable, 100–900)** is served embedded in the binary:
`/assets/fonts/inter-latin.woff2` and `/assets/fonts/inter-latin-ext.woff2`
(split via `unicode-range`; the Turkish-specific glyphs live in latin-ext).
License SIL OFL 1.1 (`assets/fonts/OFL.txt`). No external CDN, works offline.
Stack: `"Inter", system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif`.
OpenType: `"cv11", "ss01"` on body text (single-story a, open figures); `tnum`
on numbers. Mono: `ui-monospace, "SF Mono", "JetBrains Mono", Menlo`.

| Role | Size / weight / letter-spacing |
|---|---|
| display | 32px / 650 / -0.035em (mobile 26px) |
| headline | 20px / 600 / -0.02em |
| stat-number | 26px / 600 / -0.03em, tabular |
| card-title | 15px / 600 / -0.01em |
| body | 14px / 400 / 0 |
| body-sm | 13px / 400 / 0 |
| caption | 12px / 400 / 0 |
| eyebrow | 11.5px / 600 / 0.06em, UPPERCASE |
| button | 13.5px / 500 / 0 |

### Spacing, radius

4px base: 4 · 8 · 12 · 16 · 24 · 32 · 48. Radius: `sm 6`, `md 8`
(button/input), `lg 12` (card), `xl 16` (dialog, hero), `pill 999`.

## Components

- **Top bar:** sticky, blurred canvas; on the left the logo + name, in the
  middle the nav (Catalog, Queue, Updates), on the right the connection point,
  theme button, user chip, sign-out.
- **Canvas texture:** the login page's dot grid (1px dots, 24px step, ink at 12%,
  `--cf-dots`) continues behind every page, in both themes. Cards, panels and the
  top bar stay solid/blurred surfaces above it; never put the dots inside a card
  (the hero's masked corner is the one exception).
- **Hero (add):** surface-1, light orange glow (radial, low opacity) and dot
  grid; one large single-line input + primary CTA.
- **Stat boxes:** 4 boxes; icon tile, label, big number, sub-description.
- **Repo cards:** grid (auto 1/2/3 columns). Square icon tile (model = cube,
  dataset = layers), repo name (org muted), badge row, size + fill bar, "Open".
  On hover: 1px lift + hairline strengthens. Cards, not a table: the product is
  the hero.
- **Recent downloads:** at most **3** rows; row = status dot + file + repo +
  thin progress + percentage. The link to all of them is in the panel header.
- **Model detail (dialog):** at the top icon + repo name + badges + meta row;
  below, a 3-item stat strip; segmented tabs (Files · Versions · Edit · Delete);
  files as selectable rows; usage snippet at the bottom of every tab.
- **Badge:** pill, 11px, semantic color + 12% opacity background; pulse when the
  status dot is live.
- **Button:** `md` radius, 8×14 padding; primary orange, secondary surface-3,
  ghost transparent.
- **Empty state:** centered icon + one sentence, never a bare "no data".
- **Toast:** bottom-right, semantic color on the left edge.

## Do / Don't

**Do**
- Build the canvas with the dark/light theme tokens; separate sections with the
  surface ladder.
- Use orange only for CTA, active tab, focus, brand.
- Use `font-variant-numeric: tabular-nums` on all numbers.
- Single column on narrow screens (≤640px); touch targets ≥40px.
- Write new text in both languages (EN default, TR) plainly and in user-facing
  language.

**Don't**
- Add a second accent color, atmospheric gradient, or spotlight cards.
- Make orange a card fill or a large surface color.
- Create depth with shadows (dialogs/toasts are the only exception).
- Put technical terms (snapshot, manifest, blob) into UI text.
- Use bare tables on grid surfaces (tables only in list/settings tables).

## Accessibility

- Body text 4.5:1, large text 3:1 (verified separately for light and dark themes).
- Focus ring: 2px `--cf-primary` at 45% + 1px edge.
- Status is never conveyed by color alone: badge text + dot together.

## Facelift v2 (2026-12-12)

The language stays the same (linear.app origin, single orange accent); this
round is polish and speed.

- **Brand mark:** **CF** everywhere (same as the favicon): orange square,
  `--cf-on-primary` letters, 7px radius (small) / 12px (large). A single letter
  "C" is not used.
- **Top bar:** 56px, blurred canvas, bottom hairline. Nav items are a pill
  segment group: passive ink-subtle, hover surface-2, active surface-3 + ink +
  1px hairline-strong inner edge. Orange on the active nav item only as a 2px
  underline.
- **Hero:** eyebrow ("LOCAL HUGGING FACE MIRROR") + display title + one-line
  description; 48px-tall input + primary CTA; below, 2–3 clickable example chips
  (they fill the input). Glow at the hero's top-right, opacity ≤ .10.
- **Stat boxes:** eyebrow label, stat-number, caption description; 32px icon tile.
- **Repo card:** 16px inner padding; at the top a 36px icon tile + (org muted on
  the upper line, name 15/600); badges; at the bottom size + 4px fill bar.
  Hover: hairline-strong + translateY(-1px), 160ms. `:focus-visible` ring.
- **Loading state:** skeleton cards/rows instead of a "Loading…" text
  (surface-2 → surface-3 slow pulse; static under `prefers-reduced-motion`).
- **Dialog:** max 880px, sticky title + tabs, scrolling body. At ≤640px a
  full-screen sub-page (sheet). Opening: 160ms opacity + 8px up.
- **Login/setup:** 400px card, large CF mark, the same glow as the hero behind.
- **Motion:** 120–200ms, `--cf-ease`. `prefers-reduced-motion: reduce` → all
  transitions/animations off.
- **Focus:** `:focus-visible` only; no ring on mouse click.
- **Scrollbars** thin, hairline colored; selection color `--cf-primary-soft`.

### Performance rules (front-end)
- CSS/JS/HTML/JSON are compressed with gzip+brotli; model files (resolve, blob,
  `/v2/.../blobs`) are never compressed.
- Fonts and assets get a `?v=` content digest, 1 year `immutable`. Latin font
  `<link rel=preload>`.
- SSE progress events update the DOM in place (per row/card), batched with
  `requestAnimationFrame`; the whole grid is not redrawn on every event.

## Settings page layout (2026-12-12)

Instead of one long grid, **left section menu + single-column content**:

- Left (≥960px): sticky vertical menu, 200px. Groups and order:
  1. **Account** — My account (password), API tokens
  2. **Access** — Client access (token mode), Client setup (snippets)
  3. **Server** *(admin only)* — Storage, Hugging Face (upstream), Downloads
  4. **Management** *(admin only)* — Users, Maintenance
  Menu item: 36px, icon + label; active = surface-3 + ink, 2px orange line on
  the left. Clicking scrolls to the related section; while scrolling, the active
  item updates via IntersectionObserver. The URL hash (`#tokens` etc.) selects
  the section.
- <960px: the menu becomes a horizontally scrolling pill strip above the
  content (sticky, under the top bar).
- Content column at most 760px. Every section is a panel: title (headline) +
  one-line description (ink-subtle) + content.
- **Form row:** at ≥720px two columns: label + help text on the left (240px),
  field on the right. Stacked on narrow screens. Field width follows the content
  (number input 120px, text full).
- Every form's actions are at the bottom of the panel, right-aligned, in a
  footer separated by a hairline. One primary button; secondary buttons to its
  left.
- Dangerous actions (clean up, delete user) use a danger-colored ghost button
  and require confirmation.
- Lists (tokens, users) are row lists inside the panel; when empty, an
  empty-state message.
- Non-admin users never see the "Server" and "Management" groups.

## Language (2026-12-12)

The default UI language is **English**; the **Turkish** option stays. The choice
is made with an `EN / TR` button on the top bar and the login page, and is
stored in the `cf_lang` cookie (1 year). Text rules are the same in both
languages: user-facing language, no technical jargon.

## Catalog structure: recent models, makers, all models (2026-12-12)

**Home page (Catalog `/`), top to bottom:** hero (add) → stat boxes →
**Recently downloaded** → **Makers** → Recent downloads (job list, at most 3
rows).

- **Recently downloaded:** the **3** most recently downloaded repos, with the
  existing repo card (3 columns). "Download date" = the time of the latest
  `done` download job for the repo; if there are no jobs, the catalog record
  time (`fetched_at`). On the right of the panel header, a non-primary button
  **"All models →"** (`/models`).
- **Makers:** a grid of repo owners (HF orgs), by repo count descending, ties
  broken by name. Maker tile (not a card, smaller): 40px initial tile
  (surface-3, ink, 600), display name, below "N models · size". Clicking goes to
  `/models/{org}`. Display name mapping (unknown orgs as-is): google→Google,
  openai→OpenAI, deepseek-ai→DeepSeek, Qwen→Alibaba · Qwen, meta-llama→Meta,
  mistralai→Mistral AI, nvidia→NVIDIA, microsoft→Microsoft,
  thinkingmachines→Thinking Machines, unsloth→Unsloth, ibm-granite→IBM,
  HuggingFaceTB→Hugging Face, Nanbeige→Nanbeige. Grid: ≥960px 4 columns, ≥640px
  3, narrow 2.
- **All models (`/models`) and the maker page (`/models/{org}`):** the same list
  view. Title (All models / the maker's display name + "N models"), on the maker
  page a "← All models" back link. Toolbar: search, kind (All/Model/Dataset),
  **sort** selector (Download date [default, newest first] · Name [A→Z] · Maker
  [A→Z, then by name]), "Check for updates", "Clean up". Repo card grid, **10**
  per page. Pagination at the bottom: "← Prev · 1 2 3 … · Next →", active page
  surface-3 + ink + hairline-strong; pagination hidden if there is a single
  page. Sort, page and filters live in the URL query
  (`?sort=recent|name|maker&page=2&q=&kind=`); back/forward keys and a shared
  link open the same view.
- **Downloaded versions on the repo card:** a multi-quant repo holds dozens of
  versions and the user downloads only some of them (Q4_K_M + Q6_K), so
  "107 / 208 files" with a half-full bar reads like a broken download. As soon as
  the catalog knows a version that is on disk (a GGUF quant, a safetensors
  sub-folder), the card foot replaces the file counts with a **chip row**: one pill
  per version (mono 12px, surface-3, hairline, pill radius, max 4 then "+N", the
  stored size as the tooltip); a version that is only partly downloaded gets a
  dashed border and its "stored/total" count, so the number carries the state and
  never colour alone. Below it: the stored size ("on disk") on the left, "N files
  in repo" muted on the right; below that row the last download date, muted
  12px, exact time as tooltip, omitted when nothing is on disk. The fill bar
  appears **only while a job runs**.
  Repos without versions (datasets, plain safetensors) keep the old
  "stored / total files" row and bar unchanged. The same chips sit above the file
  list in the detail dialog under "Downloaded versions".
- Empty states: if there are no makers, "No models yet — add one from above."

## Queue page: grouped by model (2026-12-12)

The Queue (`/queue`) shows **one card per model (repo)**, not one row per file:
a model with 257 files is a single group whose header aggregates the whole
download.

- **Group card:** surface-1, hairline border (hairline-strong on hover),
  `radius-lg`. Compact header: collapse toggle (chevron + bold model name +
  maker display name), a status badge (**Downloading / Queued / Failed (n) /
  Done / Cancelled** — the group's worst live state), "X / Y files",
  "downloaded / total bytes", one aggregate progress bar (done files count as
  full) and, while running, the total speed + ETA.
- **Header actions:** "Cancel all" when the group has active jobs and
  "Retry failed" when it has failed/cancelled ones; both run the existing
  per-job endpoints sequentially and show a single toast at the end.
- **Body:** the repo's file rows (the per-row markup keeps the status badge but
  drops the now-redundant repo name), ordered running → queued →
  failed/cancelled → done, at most 8 rows then a "Show N more" button.
  Collapsible via a button with `aria-expanded`; default expanded while
  anything is running/queued/failed, collapsed when everything is done. Open,
  collapsed and "show more" states survive re-renders (keyed by repo).
- **Filter tabs** filter groups: active = any queued/running, done = all jobs
  done, failed = any failed/cancelled. **Pagination:** 10 groups per page with
  the standard pager; the current page is kept across re-renders and clamped
  when the count shrinks.
- **Live updates:** SSE progress events patch the file rows *and* the affected
  group header (bytes, percent, bar width, speed/ETA) in place via
  `data-gj-*` attributes keyed by repo — never a full re-render.
- **Mobile (≤640px):** the header stacks (toggle, badge, stats, progress,
  actions) and every touch target stays ≥40px.