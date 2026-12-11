<div align="center">

<img src="web/icon.svg" width="96" height="96" alt="BoothManager icon">

# BoothManager

**Your BOOTH purchases, downloaded, organised and kept up to date. All in one little app.**

[![Latest release](https://img.shields.io/github/v/release/JustBuddy/BoothManager?include_prereleases&label=release)](https://github.com/JustBuddy/BoothManager/releases)
[![License: MIT](https://img.shields.io/github/license/JustBuddy/BoothManager)](LICENSE)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4)

[Download](https://github.com/JustBuddy/BoothManager/releases) · [Features](#features) · [Getting started](#getting-started) · [FAQ](#faq) · [Building](#building-from-source)

</div>

---

If you buy avatars and outfits on [BOOTH](https://booth.pm), you know how it goes: dozens of zip files, cryptic Japanese titles, and no idea which hoodie fits which avatar. BoothManager takes care of that for you.

It signs in with your BOOTH account, downloads everything you own, notices when creators push updates, and gives you a fast gallery to browse your whole collection. It even works out which assets belong to which avatar.

It's a single portable `.exe`. Drop it in a folder, run it, done. Everything it saves stays in that folder, so you can move it to a USB stick, a NAS or another PC whenever you like.

BoothManager is the successor to [BoothDownloader-web](https://github.com/JustBuddy/BoothDownloader-web), rebuilt from scratch so it no longer needs BoothDownloader.

> [!WARNING]
> This is an **alpha**. The main features work, but expect a few rough edges. Please keep a backup of anything you couldn't download again.

## Features

### 📥 Keeps your library in sync
- Picks up your **purchases, gifts and free downloads**, along with each item's details and gallery images.
- Downloads several files at once. Interrupted downloads **resume where they left off**, and nothing ever gets overwritten.
- When a creator uploads a new version, the item gets an **UPDATE** badge. If BOOTH stops listing a file, your copy stays on disk.
- After each sync it can grab everything you're missing, only new purchases, or nothing. Your call.

### 🖼️ A gallery that's actually nice to use
- A grid of thumbnails, and an item view with an image carousel, your files, tags and the full description.
- **Search that understands Japanese**, plus handy operators like `shop:`, `tag:` and `is:update` ([full list below](#search-tips)).
- Filter by avatars or assets, download state, updates, favourites and more. Adult items can be shown, blurred, hidden or shown on their own.
- **Right-click menus everywhere** for the things you do most: download, open the folder, favourite, open on BOOTH, copy the link…
- Favourites and personal notes on every item.

### 🔗 Knows which assets fit which avatar
- Outfits and accessories get linked to the avatars they're made for. BoothManager reads the links in the description and spots avatar names in titles, tags and variations.
- Avatars are shown by their actual name. You see **Luchika** instead of `オリジナル3Dモデル『ルチカ - Luchika』💎✨️`.
- Got a name wrong? Click it in the item view (or right-click → **Rename…**) to fix it. Your names and aliases are used for linking too.
- You can always link or unlink items yourself.

### 🌐 Translation, if you want it
- Translates names, shop names and descriptions with **Google** (free), **Langbly** or **DeepL**, quietly in the background.
- **Settings → Translation** shows what it's working on, how much is left, and why it stopped if something went wrong.

### ➕ Add anything, not just purchases
- **Paste a BOOTH link** to add an item you didn't buy, like a free download.
- **Create custom items** for things from outside BOOTH. A short wizard asks for a name, images and files. You can edit them later, and deleting one sends its folder to the Recycle Bin.

### 📦 Moving from BoothDownloader?
- **Settings → Import** brings over your existing BoothDownloader folder, including BoothDownloader-web's translations and aliases. If both are on the same drive, the move is instant.

## Getting started

1. **Download** `BoothManager.exe` from the [Releases page](https://github.com/JustBuddy/BoothManager/releases).
2. **Put it in an empty folder** and run it. It opens in its own window. Windows may warn you the first time because the app isn't code-signed; click **More info → Run anyway**.
3. **Connect your BOOTH account** in **Settings → Account** by pasting your session cookie:
   1. Log in at [booth.pm](https://booth.pm) in your browser.
   2. Press <kbd>F12</kbd> and open **Application** (Chrome/Edge) or **Storage** (Firefox) → **Cookies** → `https://accounts.booth.pm`.
   3. Copy the value of `_plaza_session_nktz7u` and paste it into BoothManager.
4. **Hit Sync** and watch your library fill up. ☕

> [!IMPORTANT]
> Your cookie is what keeps you logged in, so treat it like a password. BoothManager stores it in `database/config.json` and only ever sends it to booth.pm. Don't share that folder with anyone.

### What ends up in the folder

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
```

## Search tips

Type anything to search names, translations, shops, tags, descriptions and aliases. For more control, mix in these:

| Operator | Finds |
| --- | --- |
| `shop:<name>` (or `author:`) | items from a shop |
| `tag:<tag>` | items with a tag |
| `rel:<id>` | an item and everything linked to it |
| `id:<id>` | one item by its id |
| `is:avatar` · `is:asset` | avatars or assets |
| `is:fav` · `is:update` · `is:missing` · `is:downloaded` | favourites, updates, missing files, fully downloaded |
| `is:adult` · `is:delisted` · `is:free` · `is:gift` · `is:manual` · `is:custom` | and a few more |

Put `-` in front of a term to exclude it, and quote values with spaces: `shop:"foo bar" -is:adult`.

## Command line

Most people never need this, but it's handy for scheduled syncs:

```text
BoothManager.exe                     open the app
BoothManager.exe sync                sync and download new files, then exit (great for Task Scheduler)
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

Your cookie is only ever sent to booth.pm, and only used to read your library and download your files. It runs a small server for its own window, which only listens on your own PC (`127.0.0.1`) and refuses requests from websites. It's also deliberately gentle with BOOTH and spaces out its requests.
</details>

<details>
<summary><b>What does it need to run?</b></summary>

Windows 10 or 11. The window uses Microsoft Edge WebView2, which already comes with Windows. Nothing to install.
</details>

<details>
<summary><b>Can I move it somewhere else later?</b></summary>

Yes! Close the app and move the whole folder. Everything is relative to the exe, so it picks up right where it left off.
</details>

<details>
<summary><b>Starting it twice?</b></summary>

No problem. Opening it again while it's running just brings the open window to the front. If you close the window while downloads are running, it asks first.
</details>

## Building from source

You'll need [Rust](https://rustup.rs) with the MSVC toolchain.

```sh
cargo build --release   # → target/release/BoothManager.exe (UI and icon are embedded)
cargo test
```

The UI is plain HTML, CSS and JavaScript in [`web/`](web), with no build step. A few tips for hacking on it:

- Set `BM_WEB_DIR=web` to serve the UI straight from disk, so a refresh picks up your changes.
- Open `web/index.html?mock=1` to run the UI against a fake backend with made-up data.
- The local API is documented in [docs/API.md](docs/API.md).

Bug reports and pull requests are very welcome. 💛

## License

BoothManager is released under the [MIT License](LICENSE).

It's meant for managing items you've legitimately bought or been given. It isn't affiliated with BOOTH or pixiv in any way.
