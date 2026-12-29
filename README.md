<div align="center">

<img src="web/icon.svg" width="96" height="96" alt="BoothManager icon">

# BoothManager

A portable downloader and library manager for your BOOTH purchases.

[![Latest release](https://img.shields.io/github/v/release/JustBuddy/BoothManager?include_prereleases&sort=semver&label=release)](https://github.com/JustBuddy/BoothManager/releases/latest)
[![License: MIT](https://img.shields.io/github/license/JustBuddy/BoothManager)](LICENSE)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4)

[Download](https://github.com/JustBuddy/BoothManager/releases/latest) · [Features](#features) · [Getting started](#getting-started) · [FAQ](#faq) · [Building](#building-from-source)

</div>

---

<p align="center">
  <img src="docs/screenshots/gallery.png" alt="The BoothManager gallery showing a grid of avatars, each labelled with just the avatar's name" width="900">
</p>

Once you own a few dozen avatars and outfits from [BOOTH](https://booth.pm), keeping track of them gets tedious. There are zip files to download and re-download, titles that are hard to read, and no easy way to tell which outfit was made for which avatar.

BoothManager handles that for you. It connects to your BOOTH account, downloads everything you own and notices when creators publish updates. It also gives you a searchable gallery of your collection, with assets linked to the avatars they fit.

The whole app is a single `.exe`. Everything it stores lives in the folder next to it, so you can move that folder to another drive or PC at any time.

BoothManager brings two ideas together in one package: downloading your library, as [BoothDownloader](https://github.com/Myrkie/BoothDownloader) does, and browsing it in a local gallery, as [BoothDownloader-web](https://github.com/JustBuddy/BoothDownloader-web) does. It uses the same folder layout as both, so an existing BoothDownloader library can be imported directly.

> [!WARNING]
> This is an alpha release. The main features work, but there will be rough edges. Keep a backup of anything you couldn't download again.

## Screenshots

<table>
  <tr>
    <td colspan="2"><img src="docs/screenshots/item-view.png" alt="Item view of an avatar with its image carousel and a list of compatible assets"></td>
  </tr>
  <tr>
    <td colspan="2" align="center">An avatar and the assets in your library that fit it</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/search.png" alt="Search results for hairstyle, filtered to assets"></td>
    <td width="50%"><img src="docs/screenshots/custom-item.png" alt="The custom item wizard with name, creator, link, tags and description filled in"></td>
  </tr>
  <tr>
    <td align="center">Searching your assets</td>
    <td align="center">Adding a custom item</td>
  </tr>
</table>

## Features

### Library sync and downloads
- Reads your purchases, gifts and free downloads, along with each item's details and gallery images.
- Downloads several files in parallel. Interrupted downloads resume where they stopped, and existing files are never overwritten.
- Marks items with an **UPDATE** badge when a creator uploads a new version. If BOOTH stops listing a file, your local copy is kept.
- After a sync, it can download everything that's missing, only new purchases, or nothing.

### Gallery
- A thumbnail grid, and an item view with an image carousel, your files, tags and the full description.
- Search that handles Japanese, with operators such as `shop:`, `tag:` and `is:update` (see [Search tips](#search-tips)).
- Filters for avatars and assets, download state, updates, favourites and more. Adult items can be shown, blurred, hidden or shown on their own.
- Right-click menus for common actions: download, open the folder, favourite, open on BOOTH, copy the link.
- Favourites and personal notes on every item.

### Labels
- Your own coloured labels, such as *Outfits*, *To try* or *Winter*. An item can have as many as you like.
- Label items from the right-click menu or the item view. Ctrl+click or Shift+click cards to label many at once.
- Filter by one or more labels, sort the gallery by label, or search with `label:` and `is:unlabeled`.
- Rename, recolour, reorder and delete labels under **Settings → Labels**.

### Avatar and asset links
- Outfits and accessories are linked to the avatars they're made for, based on links in the description and avatar names found in titles, tags and variations.
- Avatars are shown by their name, for example **Luchika** instead of `オリジナル3Dモデル『ルチカ - Luchika』💎✨️`.
- If a name is wrong, click it in the item view or use **Rename…** from the right-click menu. Your names and aliases are also used for linking.
- You can link and unlink items by hand.

### Translation
- Optionally translates names, shop names and descriptions with Google (free), Langbly or DeepL, in the background.
- **Local LLM** translates on your own PC, free and offline after a one-time download. Pick Fast, Balanced or Best quality (Tencent's Hy-MT3 translation model, 1.3 to 5.1 GB); the model and its llama.cpp runtime download in the background the first time it translates. It uses any graphics card through Vulkan and falls back to the processor.
- **Settings → Translation** shows progress, how much is left, and the reason if a run stopped. Re-translate names or descriptions with the current provider at any time; descriptions show their character count first, since they can use up a paid quota.

### Adding items
- Paste a BOOTH link to add an item you didn't buy, such as a free download.
- Paste a Gumroad, Jinxxy, or Payhip link to fetch the item's details and preview images straight into the custom item wizard, then attach your downloaded files.
- Create custom items for things from elsewhere. A short wizard asks for a name, images and files. Custom items can be edited later, and deleting one moves its folder to the Recycle Bin.

### Importing from BoothDownloader
- **Settings → Import** brings over an existing BoothDownloader folder, including BoothDownloader-web's translations and aliases. On the same drive, the move is instant.

## Getting started

1. Download `BoothManager.exe` from the [Releases page](https://github.com/JustBuddy/BoothManager/releases/latest).
2. Put it in an empty folder and run it. The app isn't code-signed yet, so Windows may show a warning the first time; choose **More info → Run anyway**.
3. In **Settings → Account**, paste your BOOTH session cookie:
   1. Log in at [booth.pm](https://booth.pm) in your browser.
   2. Press <kbd>F12</kbd> and open **Application** (Chrome/Edge) or **Storage** (Firefox) → **Cookies** → `https://accounts.booth.pm`.
   3. Copy the value of `_plaza_session_nktz7u` and paste it into BoothManager.
4. Press **Sync**.

> [!IMPORTANT]
> The session cookie keeps you logged in, so treat it like a password. BoothManager stores it in `database/config.json` and only sends it to booth.pm. Don't share that folder.

### Folder layout

```text
BoothManager.exe
Assets/
  <item id>/              one folder per item (same layout as BoothDownloader)
    _BoothPage.json       item details from BOOTH
    <gallery images>
    Binary/               your downloaded files
database/
  library.db              the index: items, files, links, translations
  config.json             your settings and BOOTH session cookie
  thumbs/                 generated thumbnails
  local-translation/      Local LLM runtime and models (only once you use it)
```

For a library on a network drive, the Local LLM files go to `%LOCALAPPDATA%\BoothManager\local-translation\` on each PC instead: models are gigabytes, and Windows may refuse to run the downloaded runtime from a share. All libraries on network drives share that one folder.

## Search tips

Plain text searches names, translations, shops, tags, descriptions and aliases. You can narrow it down with these operators:

| Operator | Finds |
| --- | --- |
| `shop:<name>` (or `author:`) | items from a shop |
| `tag:<tag>` | items with a tag |
| `rel:<id>` | an item and everything linked to it |
| `id:<id>` | one item by its id |
| `label:<name>` | items with one of your labels |
| `is:avatar` · `is:asset` | avatars or assets |
| `is:fav` · `is:update` · `is:missing` · `is:downloaded` | favourites, updates, missing files, fully downloaded |
| `is:adult` · `is:delisted` · `is:free` · `is:gift` · `is:manual` · `is:custom` · `is:unlabeled` | and a few more |

Put `-` in front of a term to exclude it, and quote values that contain spaces: `shop:"foo bar" -is:adult`.

## Command line

The app doesn't need any arguments, but a few commands are available, for example for scheduled syncs:

```text
BoothManager.exe                     open the app
BoothManager.exe sync                sync and download new files, then exit (for Task Scheduler)
BoothManager.exe import <folder>     move a BoothDownloader folder into Assets (--copy keeps the original)
BoothManager.exe diagnose            check your login and how BOOTH's pages parse (--save-html keeps them)

Options:
  --root <folder>   where to keep Assets/ and database/ (default: next to the exe)
  --port <n>        port for the local UI server
  --browser         open in your web browser instead of the app window
  --headless        only serve the UI, no window
```

BoothManager is a windowed app, so `cmd` returns to the prompt right away. In batch files that need to wait for it, use `start /wait BoothManager.exe sync`.

## FAQ

<details>
<summary><b>Is my BOOTH account safe?</b></summary>

Your cookie is only sent to booth.pm, and only used to read your library and download your files. The app's window talks to a small local server that only listens on your own PC (`127.0.0.1`) and rejects requests from websites. Requests to BOOTH are spaced out on purpose so the app doesn't put load on the site.
</details>

<details>
<summary><b>What does it need to run?</b></summary>

Windows 10 or 11. The window uses Microsoft Edge WebView2, which is already part of Windows, so there's nothing to install.
</details>

<details>
<summary><b>Can I move it somewhere else later?</b></summary>

Yes. Close the app and move the whole folder. All paths are relative to the exe, so it continues where it left off.
</details>

<details>
<summary><b>How do updates work?</b></summary>

BoothManager checks GitHub Releases on startup and every 12 hours, and shows a banner when a newer version is out. You can also check manually or turn automatic checks off in **Settings → About**. To update, close the app and replace `BoothManager.exe` with the new one; your `Assets/` and `database/` folders stay untouched.
</details>

<details>
<summary><b>What happens if I start it twice?</b></summary>

The second start brings the existing window to the front. If you close the window while downloads are running, the app asks before quitting.
</details>

## Building from source

You'll need [Rust](https://rustup.rs) with the MSVC toolchain.

```sh
cargo build --release   # → target/release/BoothManager.exe (UI and icon are embedded)
cargo test
node --test tests/frontend.test.mjs
```

The UI is plain HTML, CSS and native ES modules in [`web/`](web), with no build step. When working on it:

- Set `BM_WEB_DIR=web` to serve the UI from disk, so a page refresh picks up your changes.
- Open `http://127.0.0.1:4170/?mock=1` (with `BM_WEB_DIR=web`, or via any local static server like `python -m http.server -d web`) to run the UI against a fake backend with sample data.
- The local API is documented in [docs/API.md](docs/API.md).

Bug reports and pull requests are welcome.

## License

BoothManager is released under the [MIT License](LICENSE).

It's intended for managing items you've bought or been given. It isn't affiliated with BOOTH or pixiv.
