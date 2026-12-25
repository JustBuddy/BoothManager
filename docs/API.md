# BoothManager local API

`BoothManager.exe` serves the web UI and this API on `http://127.0.0.1:<port>` (default 4170).
All responses are JSON unless noted. Every non-GET request **must** send the header `X-BM: 1`
(CSRF guard: a custom header forces a CORS preflight that the server never approves).
Errors: HTTP 4xx/5xx with `{"error": "message"}`.

Timestamps are unix seconds. Sizes are bytes. `null` means unknown.

## Types

```ts
type DlState = "available" | "queued" | "downloading" | "done" | "failed" | "ignored";
// Aggregate download state of an item:
type ItemDlState = "no_files" | "none" | "partial" | "complete" | "downloading";

interface ItemSummary {
  id: string;              // Booth item id ("5541093") or custom folder name
  booth_id: number | null; // null for custom items
  source: "library" | "gift" | "free" | "local" | "custom" | "manual"; // manual = added by link
  name: string;            // original (usually Japanese) name
  name_en: string | null;  // translated name, if translation is enabled and done
  display_name: string | null; // name the user set with Rename; the UI shows it instead of everything else
  labels: number[];        // ids of the user's labels on the item, in label order (see Labels)
  short_name?: string;     // avatars only (not custom): the avatar's own name pulled out of the title, Latin script preferred
  short_name_ja?: string;  // the same, native script preferred. Both absent when no name could be isolated
  shop_name: string | null;
  shop_name_en: string | null;
  thumb_url: string | null;  // "/thumbs/<id>.jpg?v=..", null when no image at all
  thumb_anim_url?: string;   // "/media/<id>/<file>.gif?v=.." when the cover is a GIF (for hover animation)
  accent: string | null;     // "#aabbcc" accent colour from the thumbnail
  is_avatar: boolean;
  is_adult: boolean;
  price: string | null;      // display string, e.g. "1,250 JPY", "FREE"
  wish_count: number | null;
  published_at: string | null; // ISO date
  added_at: number;          // first time BoothManager saw the item
  library_order: number | null; // 0 = most recent purchase
  size_bytes: number;        // total size of downloaded files
  file_count: number;        // downloadables + local extra files
  dl_state: ItemDlState;
  has_update: boolean;       // a new downloadable appeared after the item was first downloaded
  favorite: boolean;
  hidden: boolean;           // hidden items only appear under status=hidden and are omitted from relations
  delisted: boolean;         // item page no longer available on Booth
  related_count: number;
}

type ItemMini = ItemSummary; // related and same-shop tiles carry the full summary

interface Downloadable {
  id: number;              // Booth downloadable id
  label: string | null;    // file name as shown in the Booth library
  filename: string | null; // actual file name on disk / from the signed URL
  size: number | null;     // total bytes if known
  bytes_done: number;
  state: DlState;
  error: string | null;
  removed: boolean;        // no longer listed in the Booth library (kept locally)
  is_new: boolean;         // part of an update
  first_seen: number;
  downloaded_at: number | null;
  url: string | null;      // "/media/<id>/Binary/<file>" when done
}

interface LocalFile { name: string; path: string; size: number; url: string; } // files in Binary/ not tied to a downloadable

interface ItemDetail extends ItemSummary {
  description: string | null;
  description_en: string | null;
  url: string | null;        // Booth page
  shop_url: string | null;
  category: string | null;
  tags: string[];
  images: string[];          // local "/media/..." urls first, remote urls for missing ones
  downloadables: Downloadable[];
  local_files: LocalFile[];
  avatars: ItemMini[];       // for assets: avatars it is designed for
  assets: ItemMini[];        // for avatars: compatible assets in the library
  more_by_shop: ItemMini[];  // up to 24
  vrc_avatar: string | null; // https://vrchat.com/home/avatar/avtr_...
  vrc_world: string | null;
  features: { face_tracking: boolean; quest: boolean; mochi: boolean; };
  note: string;
  aliases: string[];
  folder: string;            // "Assets/5541093"
}
```

## Endpoints

### Status & live events
- `GET /api/status` →
  ```ts
  {
    version: string,
    instance_id: string,         // identifies this data folder; a second launch uses it to tell "same instance" from "other app on the port"
    logged_in: boolean | null,   // null = not checked yet / no cookie
    has_cookie: boolean,
    onboarding_done: boolean,    // false on a fresh start until the user completes or skips initial setup
    sync: { running: boolean, phase: string, message: string, done: number, total: number,
            last_finished: number | null, last_error: string | null },  // last_error also reports a startup scan error or a broken config.json (kept as config.json.bad)
    downloads: { active: number, queued: number, failed: number, speed_bps: number, paused: boolean },
    counts: { items: number, updates: number, not_downloaded: number, hidden: number },  // the last known counts while the database is busy; refreshed on the next status
    translate: TranslateStatus,
    update: UpdateStatus
  }
  interface TranslateStatus {
    running: boolean,
    phase: string,               // "names" | "descriptions" while running
    done: number, total: number, failed: number,
    waiting: string | null,      // set while the provider asks to slow down, e.g. "Langbly asks to slow down. Continuing in 20 s."
    last_error: string | null,   // why the last run stopped, null when it finished
    last_finished: number | null, last_count: number
  }
  interface UpdateStatus {
    checking: boolean,
    available: boolean,
    latest: string | null,       // normalized version, e.g. "0.1.0-alpha.2"
    tag: string | null,          // GitHub tag, e.g. "v0.1.0-alpha.2"
    name: string | null,
    url: string | null,          // GitHub release page
    notes: string | null,
    published_at: string | null,
    prerelease: boolean,
    checked_at: number | null,
    last_error: string | null
  }
  ```
  `phase` is one of `idle, library, metadata, images, scan, relations, downloads, translate, import`.
- `POST /api/window/focus` → `{ ok: boolean }`: brings the app window to the front; `ok` is false when the instance has no window (browser or headless mode). Used by a second launch.
- `POST /api/pick-folder` body `{title?: string, start?: string}` → `{ path: string | null }`: shows the Windows folder picker
  (owned by the app window, if there is one) and returns the chosen folder, or `null` on cancel. 409 while a picker is already open,
  501 on other platforms. Used by Settings → Import.
- `POST /api/update/check` → `UpdateStatus`. Checks GitHub Releases now, even when automatic checks are off.
  Automatic checks run on every start and every 12 hours; until one finishes, `update` holds the last saved result.
- `POST /api/quit` → `{ ok: true }`: exits the app shortly after answering.
- `GET /api/events`: Server-Sent Events. Event names:
  - `status`: same payload as `/api/status` (pushed on change, at most ~4/s)
  - `download`: `{id, item_id, state, bytes_done, size, filename, error, speed_bps}` (progress, at most ~4/s per file)
  - `item`: `{id}`. The item changed (refetch if it's open). `{id: "*"}` means the whole library changed (refetch the list)
  - `labels`: `{labels: Label[]}`. The label list or its counts changed (see Labels)
  - `toast`: `{level: "info"|"success"|"warn"|"error", message}`

### Library
- `GET /api/items?q=&type=&status=&adult=&labels=&label_mode=&sort=&order=` → `{ total: number, items: ItemSummary[] }` (whole result, no paging)
  - `type`: `all` (default), `avatar`, `asset`
  - `status`: `all` (default), `downloaded` (complete), `not_downloaded` (none/partial), `updates`, `favorites`, `delisted`, `custom`, `hidden` (hidden items only appear here)
  - `adult`: `show` (default), `hide`, `only`
  - `labels`: comma-separated label ids, plus `none` for items without labels. `label_mode=all` keeps items that have every
    listed label; otherwise (`any`, default) items with at least one of them, or no labels at all when `none` is listed.
  - `sort`: `library` (default, purchase order), `added`, `name`, `published`, `size`, `price`, `wishes`, `shop`, `label`. `order`: `desc` | `asc`.
    `label` groups items by their first label in label order (`desc`, the default, puts the first label first), by name inside a
    group; items without labels come last in both directions.
  - `q` free text (full text search over names, translations, shop, tags, description, aliases) plus operators:
    `shop:<text>` (alias `author:`), `tag:<text>`, `rel:<id>` (item + its related items), `id:<id>`,
    `label:<name>` (the label with exactly that name, else every label whose name contains it),
    `is:avatar|asset|adult|fav|update|delisted|missing|downloaded|custom|gift|free|manual|labeled|unlabeled`. Unknown `is:` values are ignored (also when negated). Quote values with spaces: `shop:"foo bar"`. `-` negates a term.
- `GET /api/items/:id` → `ItemDetail`
- `POST /api/items/:id` body `{favorite?, hidden?, note?, aliases?: string[], display_name?: string | null, dismiss_update?: true}` → `ItemDetail`.
  `display_name` renames the item (`null` or `""` goes back to the automatic name, max 200 characters). Changing it or `aliases`
  re-indexes the item for search and recomputes relations: an avatar's name and aliases are looked for in assets, and an asset's
  name and aliases count as part of its text. Other items' links can change, so an `item` event with `id: "*"` follows.
- `POST /api/items/:id/download` body `{ids?: number[]}` → `{queued: number}`. Queues all available/failed downloadables (or just `ids`).
- `POST /api/items/:id/refresh` → `{ok: true, delisted: boolean}`. Refetches metadata and images from Booth (items with a Booth id only),
  then rescans the item folder. `delisted` is true when Booth no longer offers the item (a warning toast is shown as well). 404 for unknown items.
- `POST /api/items/add` body `{url: string}` → `ItemDetail & {queued?: number, existing?: true}`. Adds a Booth item by link or bare id
  (source `manual`, e.g. a free item or unowned item outside the purchase library): fetches details and images, creates an empty `Binary/`
  folder for local extra files, links relations and, when logged in and auto-download is on, queues its files. An item that is already in
  the library comes back with `existing: true` and is left unchanged.
  Once started, the add runs to completion even if the request is dropped.
  400 for input that is not a Booth item link, 404 when Booth has no such item.
- `POST /api/items/:id/remove` → `{ok: true}`. Deletes a `custom`, `manual` or `local` item: its folder in `Assets/` goes to the
  Recycle Bin first, then the database rows and thumbnail are removed. 404 for unknown items; 400 for other sources (purchases, gifts and free items; sync would bring them back),
  while the item has queued or running downloads, and when the Recycle Bin operation was cancelled (the item stays).
- `POST /api/items/:id/upload?kind=image|file&name=<file name>&index=<n>` body: raw file bytes → `{name: string, size: number}`.
  Custom items only, no size limit. Images (JPG, PNG, WebP, GIF) are saved as `image<index>.<ext>` in the item folder, files go to
  `Binary/` with a sanitized name (an existing name gets " (1)" appended, nothing is overwritten).
- `POST /api/items/:id/scan` → `ItemDetail`. Re-reads the item folder (descriptor, images, files), then rebuilds the thumbnail and relations.

### Labels
The user's own groups. They live only in `library.db` (tables `labels` and `item_labels`) and are never sent anywhere.
`Label = { id: number, name: string, color: string /* "#rrggbb" */, position: number, count: number /* items that have it */ }`.
Names are 1–40 characters, unique ignoring case, without `"`. Validation errors are 400 with a readable `error`, unknown ids 404.
Every change sends a `labels` event (`{labels: Label[]}`); changes that affect items also send `item` events.
- `GET /api/labels` → `{labels: Label[], palette: string[]}`, labels in their order. `palette` holds the default colors.
- `POST /api/labels` body `{name, color?, items?: string[]}` → `{label: Label}`. Without `color` the next palette color is used.
  `items` puts the new label on those items right away.
- `POST /api/labels/:id` body `{name?, color?}` → `{labels, palette}`. Renames and/or recolors.
- `POST /api/labels/:id/delete` → `{labels, palette}`. Takes the label off every item, then deletes it.
- `POST /api/labels/reorder` body `{ids: number[]}` → `{labels, palette}`. Labels left out keep their order after the listed ones.
- `POST /api/labels/assign` body `{items: string[], add?: number[], remove?: number[]}` → `{changed: number}`.
  Unknown items and labels are skipped; adding a label an item already has changes nothing.

### Custom items
Custom items live in `Assets/<id>/` with an `item_descriptor.json` (BoothDownloader format), images in the folder root and files in `Binary/`.
- `POST /api/custom/fetch` body `{url: string}` → fetched store metadata `{store: "gumroad" | "jinxxy" | "payhip", store_name, url, name, author, shop_url, description, tags, is_avatar, is_adult, price, images: string[], warning?: string}`, or `ItemDetail & {existing: true}` when an item with the same URL is already in the library.
  Fetches product details and preview image URLs from Gumroad, Jinxxy, or Payhip to pre-fill the custom item wizard. On Windows desktop mode, if a store responds with a Cloudflare verification page, opens a visible WebView2 window so the user can complete verification; in browser/headless mode returns a pre-filled `url` with `warning`. 400 for unsupported URLs or cancelled verification, 404 when the store has no such item.
- `POST /api/custom` body `{name: string, author?, shop_url?, description?, tags?: string[], is_avatar?, is_adult?, url?, price?}` → `ItemDetail`.
  Creates the folder and descriptor; the id is `<creator>.<asset>` (or `custom.<asset>` without a creator), with `-2`, `-3`, … appended on collision. 400 without a name or for a `url`/`shop_url` that isn't http(s).
- `POST /api/custom/:id` body: same fields, any subset → `ItemDetail`. Updates the descriptor (other descriptor keys are kept).
- `POST /api/custom/:id/fetch-image` body `{url: string, index?: number}` → `{name: string, size: number}`. Downloads one remote image into the custom item's folder as `image<index>.<ext>` (format detected from file header / Content-Type, max 30 MB).
- `POST /api/custom/:id/remove-file` body `{kind: "image" | "file", name: string}` → `{ok: true}`. Moves one image (folder root)
  or file (`Binary/`, may include sub folders) to the Recycle Bin. Path traversal is rejected.
- `POST /api/items/:id/open` → `{ok: true}`. Opens the item folder in the file manager.
- `POST /api/items/:id/relations` body `{action: "add" | "remove", target: string}` → `ItemDetail`. Manual relation pin or unpin.
- `POST /api/downloadables/:id/:action` with action `download | cancel | ignore | unignore | reveal | delete` → `Downloadable`.
  `reveal` shows the file in Explorer; `delete` deletes the local file (state goes back to `available`). When Booth no longer
  offers the file (`removed`), `delete` also drops its row and answers `{id: number, deleted: true}` instead of a `Downloadable`.
  `download` needs a login cookie (400 otherwise); `delete` is refused with 400 while the file is queued or downloading. 404 for unknown ids, 400 for other actions.
- `GET /api/facets` → `{ shops: {name, count}[], tags: {name, count}[] }` (top 300 tags)
- `GET /api/shops/lookup?name=<text>` → the profile of the shop a `shop:` search names, or `null` when there is none (also for an empty `name`).
  An exact shop name (or translated name) wins, otherwise the one shop whose name contains the text. For a Booth shop:
  `{name, name_en: string | null, url, subdomain: string | null, verified: boolean, icon: string | null, items: number}`;
  `icon` is a `/shops/icon/<subdomain>?v=<hash>` URL. A shop known only from its items (Gumroad etc.) comes back as `{name, url: string | null, items}` without an icon.
- `GET /shops/icon/:subdomain` → the cached shop icon image (the stored `Content-Type`, default JPEG; cached for a year, the `?v=` hash versions it).
  404 for an unknown or invalid subdomain, or a shop without a cached icon.
- `GET /api/stats` →
  `{items, avatars, assets, custom, total_bytes, image_bytes, file_count, downloaded_files, spent: {[currency]: number}, shops, top_shops: {name,count}[], top_tags: {name,count}[], oldest_purchase_order: number|null}`

### Downloads
- `GET /api/downloads` → `{ paused: boolean, active: DlRow[], queued: DlRow[], failed: DlRow[], recent: DlRow[] }`
  where `DlRow = Downloadable & { item_id: string, item_name: string, item_name_en: string|null, item_display_name: string|null, thumb_url: string|null, speed_bps: number }`.
  `recent` = last 50 completed.
- `POST /api/downloads/pause`, `POST /api/downloads/resume`, `POST /api/downloads/cancel-all` → `{ok: true}`
- When the Booth session expires mid-download, the queue pauses itself (`paused: true`) and the file goes back in the queue instead of failing.
  A successful `POST /api/login` resumes a queue that was paused this way.
- `POST /api/downloads/retry-failed` → `{ok: true, queued: number}`. Requeues every failed download. No login cookie needed.
- `POST /api/downloads/all` → `{queued: number}`. Queues every available downloadable in the library. 400 without a login cookie.

### Sync
- `POST /api/sync` body `{full?: boolean}` → `{started: boolean}`. A full sync refetches metadata for every item; otherwise only new, free and manually added items and the 20 most outdated ones (older than 30 days) are refetched.
  `BoothManager.exe sync` uses this to hand its sync to an app that already has the library open (one instance per library).
- `POST /api/sync/cancel` → `{ok: true}`

### Import
Moves or copies a BoothDownloader library into BoothManager's `Assets/`. Shares the sync slot, so it never runs together with a sync.
- `POST /api/import/inspect` body `{path: string}` → what an import from that folder would do. Always 200:
  `{ok: true, folder, folders: number, zips: number, existing: number, has_cache: boolean, has_web_data: boolean, same_drive: boolean}`,
  or `{ok: false, error: string}` (folder not found, a UNC path, or BoothManager's own `Assets/`). `path` may be the BoothDownloader folder or its
  `BoothDownloaderOut` subfolder; `existing` counts entries whose item folder already exists in `Assets/`.
- `POST /api/import` body `{path: string, mode?: "move" | "copy"}` (default `move`) → `{started: true}`. Runs in the background, progress shows as sync
  phase `import` (see `/api/status` and `status` events). 400 with a readable `error` for an invalid folder or when a sync or import is already running.
  Nothing in `Assets/` is overwritten: with `move`, a source file is only deleted once `Assets/` holds identical bytes, and a zip only once every
  entry arrived. Files that stayed in the import folder because `Assets/` has a different file of the same name are counted in the result message.

### Settings & login
- `GET /api/settings` →
  ```ts
  {
    has_cookie: boolean, cookie_hint: string | null,   // e.g. "…a1b2" (last 4 chars)
    logged_in: boolean | null,
    auto_download: "all" | "new_items" | "off",       // after sync: all missing files / only items never downloaded before / nothing
    max_downloads: number,                              // parallel downloads, 1..8
    sync_on_start: boolean,
    sync_interval_hours: number,                        // 0 = off
    translate: { enabled: boolean, provider: "google" | "langbly" | "deepl" | "local", target_lang: string, deepl_key_set: boolean, langbly_key_set: boolean,
                 local_quality: "fast" | "balanced" | "best", local_gpu: boolean },  // local_*: the "local" provider (model on this PC)
    adult_keywords: string[],
    check_updates: boolean,                             // check GitHub Releases automatically
    onboarding_done: boolean,                           // false on a fresh start until setup is completed or skipped
    data_dir: string, assets_dir: string, port: number
  }
  ```
- `POST /api/settings` body: any subset of the writable fields above, plus `deepl_key?: string`, `langbly_key?: string` (empty string removes the key) → settings
- `GET /api/translate` → `{enabled: boolean, provider: string, status: TranslateStatus, missing: {names: number, names_redo: number,
  descriptions: number, descriptions_redo: number, redo_descriptions_texts: number, redo_descriptions_chars: number}}`.
  `missing` counts texts that still have no translation in the target language; `names_redo` and `descriptions_redo` count
  translated texts queued by a re-translate. `redo_descriptions_texts` / `redo_descriptions_chars` say what
  `redo-descriptions` would add on top: the translated descriptions not queued yet and their length in characters (what
  DeepL and Langbly bill), so the UI can warn before sending them.
  `local: {tiers: [{id, label, note, size, downloaded}], runtime_size: number, runtime_downloaded: boolean, disk_bytes: number}`
  describes the local provider: its quality tiers (model download size in bytes, whether it is downloaded), the llama.cpp
  runtime, and how much the model folder holds (`database/local-translation`, or `%LOCALAPPDATA%\BoothManager\local-translation`
  for a library on a network drive, shared by all such libraries on the PC). The runtime and the selected model download when a run
  first needs them; meanwhile the status has `running: true`, an empty `phase` and the progress in `waiting`.
- `POST /api/translate/start` → `{ok: true}`. Starts a translation run; if one is running, it picks up new texts when done.
  400 while translation is off.
- `POST /api/translate/redo-names` → `{ok: true, names: number}`. Queues every item and shop name for translation again with the
  current provider and starts a run. Old translations stay until replaced. Descriptions are not touched. 400 while translation is off.
- `POST /api/translate/redo-descriptions` → `{ok: true, descriptions: number}`. The same for descriptions (`descriptions` counts
  everything queued, untranslated ones included); names are not touched. 400 while translation is off.
- `POST /api/translate/local/delete` → `{ok: true}`. Stops the local translation server and deletes the downloaded runtime and
  models. 400 during a translation run.
- `POST /api/login` body `{cookie: string}` → `{ok: boolean, logged_in: boolean, error?: string}`
  (validates against Booth and stores it; accepts the raw `_plaza_session_nktz7u` value or a whole `Cookie:` header string).
  If the settings file can't be written, the login still works for this session and a warning toast says it will be lost on restart.
- `POST /api/logout` → `{ok: true}`

### Static
- `/` → UI. `/media/<item_id>/<path>` → files under `Assets/<item_id>/` (Range supported).
  `/thumbs/<item_id>.jpg` → generated square thumbnail (404 if none).
  `/thumbs/img/<item_id>/<file>?s=mini|view` → cached 128×128 square JPEG (`mini`, default) or <=1600px JPEG (`view`, passes through GIFs and files <= 2 MB as-is) for carousel strips and large images.
