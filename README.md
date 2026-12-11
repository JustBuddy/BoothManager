<img src="web/icon.svg" width="64" height="64" alt="">

# BoothManager

A portable, standalone downloader and library manager for your [BOOTH](https://booth.pm) purchases. It's a successor to [BoothDownloader-web](https://github.com/JustBuddy/BoothDownloader-web) that no longer depends on BoothDownloader.

One `BoothManager.exe` reads your BOOTH library, downloads your files and keeps them up to date. It also gives you a fast local gallery to browse, search and organise everything.

```text
BoothManager.exe
Assets/<item id>/            one folder per item (same layout as BoothDownloader)
    _BoothPage.json          item details from BOOTH
    <gallery images>
    Binary/<your files>
database/
    library.db               index: items, files, relations, translations
    config.json              settings, incl. your BOOTH session cookie
    thumbs/                  generated thumbnails
```

Copy the folder anywhere: a USB stick, a NAS or another PC. Nothing is written outside it.

## Features

- **Sync your library.** Reads your purchases, gifts and free downloads from BOOTH. It fetches each item's details and gallery images, and copes with BOOTH's frequent markup changes.
- **Downloads.** Runs a parallel queue with resume (`.part` + HTTP Range) and retries. Signed links are refreshed automatically, and nothing is ever overwritten: same-name files get ` (1)`.
- **Update detection.** When a creator uploads a new version, the item is flagged **UPDATE**. Files that BOOTH no longer lists stay on disk and are marked "removed from Booth".
- **Auto-download.** After a sync it can fetch everything missing, only new purchases, or nothing.
- **Gallery.** Grid with thumbnails and accent colours, and an item view with image carousel, files, tags and description.
  - Full-text search, including Japanese, with operators: `shop:`, `tag:`, `rel:<id>`, `id:`, `is:avatar|asset|adult|fav|update|delisted|missing|free|manual`, and `-` to negate a term.
  - Filters for avatars/assets, download state, updates, favourites, delisted and custom items. Adult items can be shown, blurred, hidden or isolated. Once you scroll down, a **Filters** button in the top bar brings them back.
  - Right-click menus on cards, linked items, tags, files, images and download rows for the common actions (download, open folder, favourite, open on BOOTH, copy link, unlink, ...).
- **Add items by link.** Paste any BOOTH link (or item id) to add an item that isn't in your purchases, typically a free download. Its files are downloaded like everything else, and it can be removed again from its right-click menu (the folder goes to the Recycle Bin).
- **Avatar ↔ asset relations.** Clothing and accessories are linked to the avatars they're made for. The links come from BOOTH links in descriptions and from a name heuristic. You can link items yourself by searching for them by name (or pasting a link) in the item view, unlink them from the right-click menu, and add aliases. Renamed names and aliases feed the heuristic: an avatar's are looked for in asset titles, and an asset's count as part of its title.
  - Avatars are shown by their own name ("Luchika" instead of `オリジナル3Dモデル『ルチカ - Luchika』💎✨️`). The full title stays in the item view and the card tooltip. If a name comes out wrong, click it in the item view (or right-click → **Rename...**) to fix it; your name is searchable and used for linking.
- **Translation.** Optional. Translates names, shops and descriptions with Google (free), Langbly or DeepL, in the background after each sync and import, and when items are added. It waits and retries when the provider asks to slow down. **Settings → Translation** shows what is running, how much is still untranslated and why a run stopped, with a **Translate now** button.
- **Notes and favourites** per item.
- **Custom items.** **Add item → Custom item** walks you through name, creator, type, link, price, tags, description, images and files, then creates the item. Custom items can be edited (**Edit item** in the item view or right-click menu) and deleted at any time; deleting moves the folder to the Recycle Bin. A folder you make yourself with an `item_descriptor.json` (BoothDownloader-web format) shows up too.
- **Import from BoothDownloader.** Pick the folder with **Browse...** (or paste its path). It moves or copies the `BoothDownloaderOut` folder into `Assets/` and extracts AutoZip archives. It maps files to their BOOTH downloads using `_BoothDownloadCache.json`, and imports BoothDownloader-web's English translations and `alias.json`.

## Getting started

> **Alpha.** Early builds; expect rough edges and keep a backup of anything you can't download again.

1. Download `BoothManager.exe` from [Releases](https://github.com/JustBuddy/BoothManager/releases), put it in an empty folder and run it. It opens in its own window (Microsoft Edge WebView2, which ships with Windows 10 and 11). Close the window to quit; it asks first if downloads are still running. Starting it again while it runs brings the open window to the front.
2. Go to **Settings → Account** and paste your session cookie:
   1. Log in at booth.pm.
   2. Press F12, then open **Application** (Chrome/Edge) or **Storage** (Firefox) → **Cookies** → `https://accounts.booth.pm`.
   3. Copy the value of `_plaza_session_nktz7u`.
3. Press **Sync**.

Coming from BoothDownloader? Use **Settings → Import**. Put `BoothManager.exe` on the same drive as your BoothDownloader folder and the move is instant.

> The cookie is stored in plain text in `database/config.json` and is only ever sent to booth.pm. Treat that folder like a password.

## Command line

```text
BoothManager.exe                     open the app window
BoothManager.exe sync                sync + download new files, then exit (for Task Scheduler)
BoothManager.exe import <folder>     move a BoothDownloader folder into Assets (--copy keeps the original)
BoothManager.exe diagnose            check the login and how your library pages parse (--save-html keeps them)
Options: --root <folder> (default: the exe's folder), --port <n>,
         --browser (use your web browser instead of the window), --headless (serve the UI only)
```

Commands print to the terminal they are started from. The exe is a windowed app, so `cmd` returns to the prompt right away; use `start /wait BoothManager.exe sync` in batch files that need to wait.

## Building

Needs Rust (MSVC toolchain on Windows).

```sh
cargo build --release        # target/release/BoothManager.exe (UI and icon are embedded)
cargo test
```

The web UI is plain HTML/CSS/JS in `web/`, with no build step. During development, set `BM_WEB_DIR=web` to serve it from disk instead of the embedded copy. Open `web/index.html?mock=1` to run the UI against a fake backend. The local API is documented in [docs/API.md](docs/API.md).

The local server only listens on `127.0.0.1`. It rejects foreign `Host` headers, and requires an `X-BM` header on every state-changing request.

## Disclaimer

For managing items you legitimately own. Not affiliated with BOOTH or pixiv. Please don't hammer BOOTH: requests are throttled on purpose.
