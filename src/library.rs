//! Parsing of the logged-in library pages (`accounts.booth.pm/library`, `/library/gifts`).
//!
//! BOOTH's Tailwind class names change often, so this relies on structural anchors only:
//! the `l-library-item-thumbnail` image (one per card), item links (`booth.pm/<lang>/items/<id>`)
//! and downloadable URLs (`booth.pm/downloadables/<id>`) in any attribute (`href`, `data-href`, …).

use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

static ITEM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"booth\.pm(?:/[\w-]+)?/items/(\d+)").unwrap());
static DL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"booth\.pm/downloadables/(\d+)").unwrap());
static THUMB_ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/i/(\d+)/").unwrap());
static PAGE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&](?:amp;)?page=(\d+)").unwrap());
static FILENAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^[^\s/\\:*?"<>|][^/\\:*?"<>|\n]{0,250}\.[A-Za-z0-9]{1,16}$"#).unwrap());

const THUMB_CLASS: &str = "l-library-item-thumbnail";

static SEL_A_HREF: LazyLock<Selector> = LazyLock::new(|| Selector::parse("a[href]").unwrap());
static SEL_THUMB_IMG: LazyLock<Selector> = LazyLock::new(|| Selector::parse("img.l-library-item-thumbnail").unwrap());
static SEL_IMG: LazyLock<Selector> = LazyLock::new(|| Selector::parse("img").unwrap());
static SEL_BOLD: LazyLock<Selector> = LazyLock::new(|| Selector::parse(".font-bold, b, strong").unwrap());
static SEL_GRAY: LazyLock<Selector> = LazyLock::new(|| Selector::parse(".text-text-gray600").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub item_id: u64,
    pub name: Option<String>,
    pub shop: Option<String>,
    pub thumb: Option<String>,
    /// (downloadable id, file name shown in the library)
    pub downloads: Vec<(i64, Option<String>)>,
}

#[derive(Debug, Default)]
pub struct Page {
    pub cards: Vec<Card>,
    pub max_page: Option<u32>,
    pub has_next: bool,
}

/// Text of an element with whitespace collapsed; text nodes are joined without separators
/// when they are adjacent inline fragments (e.g. `<span>name</span><span>.zip</span>`).
fn text_of(el: &ElementRef) -> String {
    let parts: Vec<&str> = el.text().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
    parts.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_tight(el: &ElementRef) -> String {
    el.text().map(|t| t.trim()).collect::<String>()
}

fn attr_values<'a>(el: &'a ElementRef) -> impl Iterator<Item = &'a str> {
    el.value().attrs().map(|(_, v)| v)
}

fn dl_ids_in(html: &str) -> BTreeSet<i64> {
    DL_RE.captures_iter(html).filter_map(|c| c[1].parse().ok()).collect()
}

/// Counts distinct downloadable IDs in an element's attributes/descendants, stopping once `limit` is reached.
fn count_dl_ids_in_el(root: &ElementRef, limit: usize) -> usize {
    let mut found = HashSet::new();
    for el in std::iter::once(*root).chain(root.descendants().filter_map(ElementRef::wrap)) {
        for v in attr_values(&el) {
            if !v.contains("downloadables/") {
                continue;
            }
            for c in DL_RE.captures_iter(v) {
                if let Ok(id) = c[1].parse::<i64>() {
                    found.insert(id);
                    if found.len() >= limit {
                        return found.len();
                    }
                }
            }
        }
    }
    found.len()
}

pub fn parse_page(html: &str) -> Page {
    let doc = Html::parse_document(html);
    let mut page = Page::default();

    // Pagination: highest ?page=N linked anywhere, plus rel=next.
    for a in doc.select(&SEL_A_HREF) {
        let href = a.value().attr("href").unwrap_or("");
        if let Some(c) = PAGE_RE.captures(href) {
            if let Ok(n) = c[1].parse::<u32>() {
                page.max_page = Some(page.max_page.map_or(n, |m| m.max(n)));
            }
        }
        if a.value().attr("rel").is_some_and(|r| r.split_whitespace().any(|x| x == "next")) {
            page.has_next = true;
        }
    }

    for c in find_containers(&doc) {
        if let Some(card) = parse_card(&c) {
            merge_card(&mut page.cards, card);
        }
    }
    page
}

/// The same item can appear on several cards (bought twice, e.g. different variations): merge their files.
pub fn merge_card(cards: &mut Vec<Card>, card: Card) {
    if let Some(existing) = cards.iter_mut().find(|c| c.item_id == card.item_id) {
        for d in card.downloads {
            match existing.downloads.iter_mut().find(|e| e.0 == d.0) {
                Some(e) if e.1.is_none() => e.1 = d.1,
                Some(_) => {}
                None => existing.downloads.push(d),
            }
        }
        existing.name = existing.name.take().or(card.name);
        existing.shop = existing.shop.take().or(card.shop);
        existing.thumb = existing.thumb.take().or(card.thumb);
    } else {
        cards.push(card);
    }
}

/// Walks up from each anchor while the ancestor still belongs to exactly one card.
fn find_containers(doc: &Html) -> Vec<ElementRef<'_>> {
    let mut out: Vec<ElementRef> = Vec::new();
    let mut seen = HashSet::new();
    let thumbs: Vec<ElementRef> = doc.select(&SEL_THUMB_IMG).collect();

    if !thumbs.is_empty() {
        for t in thumbs {
            let mut best = None;
            for anc in t.ancestors().filter_map(ElementRef::wrap) {
                if matches!(anc.value().name(), "body" | "html") {
                    break;
                }
                let thumb_n = anc
                    .descendants()
                    .filter_map(ElementRef::wrap)
                    .filter(|e| e.value().classes().any(|c| c == THUMB_CLASS))
                    .take(2)
                    .count();
                if thumb_n == 1 {
                    best = Some(anc);
                } else {
                    break;
                }
            }
            if let Some(b) = best {
                if seen.insert(b.id()) {
                    out.push(b);
                }
            }
        }
        return out;
    }

    // Fallback (layout without the thumbnail class): BoothDownloader's approach from item links.
    for a in doc.select(&SEL_A_HREF) {
        let Some(id) = a.value().attr("href").and_then(|h| ITEM_RE.captures(h)).map(|c| c[1].to_string()) else {
            continue;
        };
        let mut best = None;
        for anc in a.ancestors().filter_map(ElementRef::wrap) {
            if matches!(anc.value().name(), "body" | "html") {
                break;
            }
            let mut only_this = true;
            let mut has_this = false;
            for el in anc.descendants().filter_map(ElementRef::wrap) {
                for v in attr_values(&el) {
                    if !v.contains("/items/") {
                        continue;
                    }
                    for c in ITEM_RE.captures_iter(v) {
                        if &c[1] == id {
                            has_this = true;
                        } else {
                            only_this = false;
                            break;
                        }
                    }
                    if !only_this {
                        break;
                    }
                }
                if !only_this {
                    break;
                }
            }
            if has_this && only_this {
                best = Some(anc);
            } else {
                break;
            }
        }
        if let Some(b) = best {
            if seen.insert(b.id()) {
                out.push(b);
            }
        }
    }
    out
}

fn parse_card(card: &ElementRef) -> Option<Card> {
    let html = card.html();
    let thumb = card
        .select(&SEL_IMG)
        .find(|i| i.value().classes().any(|c| c == THUMB_CLASS))
        .or_else(|| card.select(&SEL_IMG).next())
        .and_then(|i| {
            i.value()
                .attr("src")
                .or_else(|| i.value().attr("data-src"))
                .or_else(|| i.value().attr("data-original"))
                .map(str::to_string)
        });

    let item_id = ITEM_RE
        .captures(&html)
        .and_then(|c| c[1].parse::<u64>().ok())
        // Delisted items have no link, but the thumbnail URL contains /i/<item id>/.
        .or_else(|| thumb.as_deref().and_then(|t| THUMB_ID_RE.captures(t)).and_then(|c| c[1].parse().ok()))?;

    // Name: longest text among the item links, else the first bold block.
    let mut name: Option<String> = None;
    for a in card.select(&SEL_A_HREF) {
        if a.value().attr("href").is_some_and(|h| ITEM_RE.is_match(h)) {
            let t = text_of(&a);
            if !t.is_empty() && name.as_ref().is_none_or(|n| t.len() > n.len()) {
                name = Some(t);
            }
        }
    }
    if name.is_none() {
        name = card
            .select(&SEL_BOLD)
            .map(|e| text_of(&e))
            .find(|t| !t.is_empty() && !DL_RE.is_match(t));
    }

    // Shop: a link to <shop>.booth.pm.
    let mut shop = None;
    for a in card.select(&SEL_A_HREF) {
        let href = a.value().attr("href").unwrap_or("");
        if let Ok(u) = url::Url::parse(href) {
            if let Some(h) = u.host_str() {
                if h.ends_with(".booth.pm") && !matches!(h, "accounts.booth.pm" | "www.booth.pm" | "manage.booth.pm") {
                    let t = text_of(&a);
                    if !t.is_empty() {
                        shop = Some(t);
                        break;
                    }
                }
            }
        }
    }
    if shop.is_none() {
        shop = card
            .select(&SEL_GRAY)
            .map(|e| text_of(&e))
            .find(|t| !t.is_empty());
    }

    // Downloadables, in document order.
    let mut downloads: Vec<(i64, Option<String>)> = Vec::new();
    let mut seen = HashSet::new();
    for el in card.descendants().filter_map(ElementRef::wrap) {
        let Some(id) = attr_values(&el)
            .filter(|v| !v.contains("/deeplink"))
            .find_map(|v| DL_RE.captures(v).and_then(|c| c[1].parse::<i64>().ok()))
        else {
            continue;
        };
        if seen.insert(id) {
            downloads.push((id, file_label(&el, id, card)));
        }
    }
    // Anything only mentioned in embedded JSON attributes etc.
    for id in dl_ids_in(&html) {
        if seen.insert(id) {
            downloads.push((id, None));
        }
    }

    Some(Card { item_id, name, shop, thumb, downloads })
}

const UI_WORDS: &[&str] = &["ダウンロード", "download", "Download", "ブラウザで開く", "Open in browser"];

fn is_filename(t: &str) -> bool {
    let t = t.trim();
    FILENAME_RE.is_match(t) && !t.starts_with("http") && !UI_WORDS.contains(&t)
}

/// Finds the file name shown next to a download button.
fn file_label(anchor: &ElementRef, id: i64, card: &ElementRef) -> Option<String> {
    let mut prev = *anchor;
    for anc in anchor.ancestors().filter_map(ElementRef::wrap) {
        if count_dl_ids_in_el(&anc, 2) <= 1 {
            if let Some(n) = filename_within(&anc, anchor) {
                return Some(n);
            }
        } else {
            // The row's wrapper holds other files too: look at preceding siblings of our branch.
            for sib in prev.prev_siblings().filter_map(ElementRef::wrap) {
                if count_dl_ids_in_el(&sib, 1) > 0 {
                    break;
                }
                if let Some(n) = filename_within(&sib, anchor) {
                    return Some(n);
                }
            }
            break;
        }
        if anc.id() == card.id() {
            break;
        }
        prev = anc;
    }
    let _ = id;
    None
}

fn filename_within(root: &ElementRef, anchor: &ElementRef) -> Option<String> {
    let mut best: Option<String> = None;
    for el in std::iter::once(*root).chain(root.descendants().filter_map(ElementRef::wrap)) {
        if el.id() == anchor.id() || el.ancestors().any(|a| a.id() == anchor.id()) {
            continue;
        }
        if matches!(el.value().name(), "button" | "script" | "style") {
            continue;
        }
        // Only consider elements whose children are text/inline fragments.
        if el.children().any(|c| matches!(c.value(), Node::Element(e) if matches!(e.name(), "div" | "p" | "li" | "ul" | "a" | "button"))) {
            continue;
        }
        for cand in [text_tight(&el), text_of(&el)] {
            if is_filename(&cand) && best.as_ref().is_none_or(|b| cand.len() < b.len()) {
                best = Some(cand);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW_LAYOUT: &str = r#"
    <html><body><main>
      <div class="mb-16 bg-white">
        <div class="gap-8 border-b pb-16">
          <a href="https://booth.pm/ja/items/424242"><img class="l-library-item-thumbnail" src="https://booth.pximg.net/c/72x72/x/i/424242/a.jpg"></a>
          <div><a class="text-text-default font-bold" href="https://booth.pm/ja/items/424242">サンプル商品 [v2]</a></div>
          <a href="https://someshop.booth.pm/"><div class="typography-14">Some Shop</div></a>
        </div>
        <div class="mt-16">
          <div class="text-14">Sample_Body_v2.0.zip</div>
          <div class="mt-8"><div class="js-download-button" data-test="downloadable" data-href="https://booth.pm/downloadables/111"><button>ダウンロード</button></div>
            <div class="js-download-button" data-dropdown-items="[{&quot;deeplinkDownloadableUrl&quot;:&quot;https://booth.pm/downloadables/111/deeplink?client=x&quot;}]"></div></div>
          <div class="text-14">Readme.txt</div>
          <div class="mt-8"><div class="js-download-button" data-href="https://booth.pm/downloadables/112"><button>ダウンロード</button></div></div>
        </div>
      </div>
      <div class="mb-16 bg-white">
        <div><img class="l-library-item-thumbnail opacity-50" src="https://booth.pximg.net/c/72x72/y/i/555/b.jpg"><div class="font-bold">Delisted thing</div></div>
        <div class="flex items-center justify-between"><div class="truncate"><span>body</span><span>.unitypackage</span></div>
          <a href="https://booth.pm/downloadables/200">Download</a></div>
      </div>
      <a class="nav-item last-page" href="/library?page=3">last</a><a rel="next" href="/library?page=2">next</a>
    </main></body></html>"#;

    #[test]
    fn parses_cards() {
        let p = parse_page(NEW_LAYOUT);
        assert_eq!(p.max_page, Some(3));
        assert!(p.has_next);
        assert_eq!(p.cards.len(), 2);
        let a = &p.cards[0];
        assert_eq!(a.item_id, 424242);
        assert_eq!(a.name.as_deref(), Some("サンプル商品 [v2]"));
        assert_eq!(a.shop.as_deref(), Some("Some Shop"));
        assert_eq!(
            a.downloads,
            vec![(111, Some("Sample_Body_v2.0.zip".into())), (112, Some("Readme.txt".into()))]
        );
        let b = &p.cards[1];
        assert_eq!(b.item_id, 555);
        assert_eq!(b.name.as_deref(), Some("Delisted thing"));
        assert_eq!(b.downloads, vec![(200, Some("body.unitypackage".into()))]);
    }

    /// Structure of a real 2024/25 library card (names replaced).
    const OLD_LAYOUT: &str = r#"<div class="mb-16 bg-white"><div class="flex gap-8 desktop:gap-16 border-b border-border300 pb-16"><a target="_blank" rel="noopener" href="https://booth.pm/ja/items/4000001"><img class="l-library-item-thumbnail" src="https://booth.pximg.net/c/300x300_a2_g5/abc/i/4000001/def_base_resized.jpg" width="80" height="80"></a><div><a target="_blank" class="no-underline" rel="noopener" href="https://booth.pm/ja/items/4000001"><div class="text-text-default font-bold text-16 mb-8 break-all">Example Item for Somebody</div></a><a target="_blank" class="no-underline" rel="noopener" href="https://exampleshop.booth.pm/"><div class="flex items-center gap-4"><img alt="ExampleShop" class="rounded-[50%] w-24 h-24" src="https://booth.pximg.net/c/48x48/users/1/icon_image/x.jpg"><div class="text-14 text-text-gray600 break-all">ExampleShop</div></div></a></div></div><div class="mt-16"><div class="mt-16 desktop:flex desktop:justify-between desktop:items-center"><div class="min-w-0 break-words whitespace-pre-line"><div class="text-14">Example_Item_v1.zip</div></div><div class="mt-8 desktop:mt-0 shrink-0 flex items-center gap-16"><div></div><div><a class="no-underline flex items-center flex gap-4" href="https://booth.pm/downloadables/2950001"><pixiv-icon name="16/Download"></pixiv-icon><div class="text-14 text-text-link">ダウンロード</div></a></div></div></div><div class="mt-16 desktop:flex desktop:justify-between desktop:items-center"><div class="min-w-0 break-words whitespace-pre-line"><div class="text-14">Example_Item_v2.unitypackage</div></div><div class="mt-8 desktop:mt-0 shrink-0 flex items-center gap-16"><div></div><div><a class="no-underline flex items-center flex gap-4" href="https://booth.pm/downloadables/2950002"><pixiv-icon name="16/Download"></pixiv-icon><div class="text-14 text-text-link">ダウンロード</div></a></div></div></div></div></div>"#;

    #[test]
    fn parses_old_layout() {
        let p = parse_page(&format!("<html><body><main>{OLD_LAYOUT}</main></body></html>"));
        assert_eq!(p.cards.len(), 1);
        let c = &p.cards[0];
        assert_eq!(c.item_id, 4000001);
        assert_eq!(c.name.as_deref(), Some("Example Item for Somebody"));
        assert_eq!(c.shop.as_deref(), Some("ExampleShop"));
        assert_eq!(
            c.downloads,
            vec![(2950001, Some("Example_Item_v1.zip".into())), (2950002, Some("Example_Item_v2.unitypackage".into()))]
        );
    }

    #[test]
    fn empty_page() {
        let p = parse_page("<html><body><div class='bg-white text-center'>No items</div></body></html>");
        assert!(p.cards.is_empty());
    }
}
