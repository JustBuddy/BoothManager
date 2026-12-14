//! Custom labels: names with a color that the user attaches to items to organize them.
//!
//! Labels live only in `library.db` (tables `labels` and `item_labels`), so syncs never touch them.
//! An item can have any number of labels; the order of labels is the user's (`position`).
//! Rows in `item_labels` whose item disappeared are kept, so a custom or local folder that is moved
//! away and back gets its labels again; counts only include items that exist.

use crate::db::now;
use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

/// Default colors, handed out in turn to new labels.
pub const PALETTE: &[&str] = &[
    "#ef4444", "#f97316", "#eab308", "#84cc16", "#22c55e", "#14b8a6", "#0ea5e9", "#3b82f6", "#8b5cf6", "#d946ef",
    "#ec4899", "#78716c",
];
const MAX_NAME: usize = 40;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Label {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub position: i64,
    /// Items that carry the label.
    pub count: i64,
}

pub fn list(conn: &Connection) -> Result<Vec<Label>> {
    let mut st = conn.prepare(
        "SELECT l.id, l.name, l.color, l.position,
                (SELECT COUNT(*) FROM item_labels il JOIN items i ON i.id=il.item_id WHERE il.label_id=l.id AND i.hidden=0)
         FROM labels l ORDER BY l.position, l.id",
    )?;
    let v = st
        .query_map([], |r| Ok(Label { id: r.get(0)?, name: r.get(1)?, color: r.get(2)?, position: r.get(3)?, count: r.get(4)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Label id → position, for sorting.
pub fn positions(conn: &Connection) -> Result<HashMap<i64, i64>> {
    let mut st = conn.prepare("SELECT id, position FROM labels")?;
    let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(v)
}

fn clean_name(raw: &str) -> Result<String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        bail!("Give the label a name.");
    }
    if name.chars().count() > MAX_NAME {
        bail!("Label names can be at most {MAX_NAME} characters.");
    }
    // Quotes would break `label:"…"` searches.
    if name.contains('"') {
        bail!("Label names can't contain quotation marks.");
    }
    Ok(name)
}

fn clean_color(raw: &str) -> Result<String> {
    let c = raw.trim().to_ascii_lowercase();
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    if !ok {
        bail!("Colors are written as #rrggbb.");
    }
    Ok(c)
}

/// Fails when another label already has this name (ignoring case).
fn check_free(conn: &Connection, name: &str, except: Option<i64>) -> Result<()> {
    let other: Option<(i64, String)> = conn
        .query_row("SELECT id, name FROM labels WHERE name=? COLLATE NOCASE", [name], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    match other {
        Some((id, existing)) if Some(id) != except => bail!("There already is a label called \"{existing}\"."),
        _ => Ok(()),
    }
}

pub fn create(conn: &Connection, name: &str, color: Option<&str>) -> Result<Label> {
    let name = clean_name(name)?;
    check_free(conn, &name, None)?;
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM labels", [], |r| r.get(0))?;
    let color = match color.filter(|c| !c.trim().is_empty()) {
        Some(c) => clean_color(c)?,
        None => PALETTE[n as usize % PALETTE.len()].to_string(),
    };
    let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM labels", [], |r| r.get(0))?;
    conn.execute(
        "INSERT INTO labels(name, color, position, created_at) VALUES(?,?,?,?)",
        params![name, color, pos, now()],
    )?;
    Ok(Label { id: conn.last_insert_rowid(), name, color, position: pos, count: 0 })
}

/// Renames and/or recolors a label. Body keys: `name`, `color`.
pub fn update(conn: &Connection, id: i64, b: &Value) -> Result<()> {
    exists(conn, id)?;
    if let Some(n) = b.get("name").and_then(Value::as_str) {
        let name = clean_name(n)?;
        check_free(conn, &name, Some(id))?;
        conn.execute("UPDATE labels SET name=? WHERE id=?", params![name, id])?;
    }
    if let Some(c) = b.get("color").and_then(Value::as_str) {
        conn.execute("UPDATE labels SET color=? WHERE id=?", params![clean_color(c)?, id])?;
    }
    Ok(())
}

fn exists(conn: &Connection, id: i64) -> Result<()> {
    let found: Option<i64> = conn.query_row("SELECT id FROM labels WHERE id=?", [id], |r| r.get(0)).optional()?;
    if found.is_none() {
        bail!("label not found");
    }
    Ok(())
}

/// Deletes a label and takes it off every item. Returns how many items had it.
pub fn delete(conn: &Connection, id: i64) -> Result<usize> {
    exists(conn, id)?;
    let tx = conn.unchecked_transaction()?;
    let n = tx.execute("DELETE FROM item_labels WHERE label_id=?", [id])?;
    tx.execute("DELETE FROM labels WHERE id=?", [id])?;
    tx.commit()?;
    Ok(n)
}

/// Puts labels in the given order. Labels missing from `ids` keep their relative order after them.
pub fn reorder(conn: &Connection, ids: &[i64]) -> Result<()> {
    let all: Vec<i64> = list(conn)?.into_iter().map(|l| l.id).collect();
    let mut seen = std::collections::HashSet::new();
    // Keep the first occurrence of each id; `dedup` would only drop consecutive repeats.
    let mut order: Vec<i64> = ids.iter().copied().filter(|i| all.contains(i) && seen.insert(*i)).collect();
    order.extend(all.into_iter().filter(|i| !ids.contains(i)));
    let tx = conn.unchecked_transaction()?;
    for (pos, id) in order.iter().enumerate() {
        tx.execute("UPDATE labels SET position=? WHERE id=?", params![pos as i64, id])?;
    }
    tx.commit()?;
    Ok(())
}

/// Adds and removes labels on many items at once. Unknown items and labels are skipped.
/// Returns how many (item, label) pairs changed.
pub fn assign(conn: &Connection, items: &[String], add: &[i64], remove: &[i64]) -> Result<usize> {
    let known: HashMap<i64, ()> = list(conn)?.into_iter().map(|l| (l.id, ())).collect();
    let tx = conn.unchecked_transaction()?;
    let t = now();
    let mut n = 0;
    for item in items {
        let present: Option<String> = tx.query_row("SELECT id FROM items WHERE id=?", [item], |r| r.get(0)).optional()?;
        if present.is_none() {
            continue;
        }
        for l in add.iter().filter(|l| known.contains_key(l)) {
            n += tx.execute("INSERT OR IGNORE INTO item_labels(item_id, label_id, added_at) VALUES(?,?,?)", params![item, l, t])?;
        }
        for l in remove {
            n += tx.execute("DELETE FROM item_labels WHERE item_id=? AND label_id=?", params![item, l])?;
        }
    }
    tx.commit()?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Connection {
        let dir = std::env::temp_dir().join(format!("bm-labels-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.db");
        let _ = std::fs::remove_file(&p);
        let c = crate::db::open(&p).unwrap();
        for id in ["1", "2", "3"] {
            c.execute("INSERT INTO items(id, name, added_at) VALUES(?, 'x', 0)", [id]).unwrap();
        }
        c
    }

    #[test]
    fn lifecycle() {
        let c = setup();
        let a = create(&c, "  Winter   outfits ", None).unwrap();
        assert_eq!(a.name, "Winter outfits");
        assert_eq!(a.color, PALETTE[0]);
        let b = create(&c, "Favourites", Some("#ABCDEF")).unwrap();
        assert_eq!(b.color, "#abcdef");
        assert!(create(&c, "winter OUTFITS", None).is_err(), "names are unique, ignoring case");
        assert!(create(&c, "", None).is_err());
        assert!(create(&c, r#"say "hi""#, None).is_err());
        assert!(create(&c, "x", Some("red")).is_err());

        // Bulk assign, skipping unknown items and labels; repeats change nothing.
        let ids: Vec<String> = ["1", "2", "nope"].iter().map(|s| s.to_string()).collect();
        assert_eq!(assign(&c, &ids, &[a.id, 999], &[]).unwrap(), 2);
        assert_eq!(assign(&c, &ids, &[a.id], &[]).unwrap(), 0);
        assert_eq!(assign(&c, &["3".to_string()], &[b.id], &[]).unwrap(), 1);
        let counts: Vec<(String, i64)> = list(&c).unwrap().into_iter().map(|l| (l.name, l.count)).collect();
        assert_eq!(counts, vec![("Winter outfits".into(), 2), ("Favourites".into(), 1)]);

        // Rename onto another label's name is refused; recolor works.
        assert!(update(&c, b.id, &serde_json::json!({ "name": "WINTER outfits" })).is_err());
        update(&c, b.id, &serde_json::json!({ "name": "Keep", "color": "#000000" })).unwrap();

        reorder(&c, &[b.id]).unwrap();
        let order: Vec<String> = list(&c).unwrap().into_iter().map(|l| l.name).collect();
        assert_eq!(order, vec!["Keep", "Winter outfits"]);

        // Item summaries carry label ids in label order.
        assign(&c, &["1".to_string()], &[b.id], &[]).unwrap();
        let s = crate::query::summaries(&c, "en", &None, "WHERE i.id = ?2", &[&"1"]).unwrap();
        assert_eq!(s[0].labels, vec![b.id, a.id]);

        assert_eq!(assign(&c, &["1".to_string()], &[], &[a.id]).unwrap(), 1);
        assert_eq!(delete(&c, a.id).unwrap(), 1);
        assert_eq!(list(&c).unwrap().len(), 1);

        // A repeated id keeps its first position, even when the repeats aren't adjacent.
        let c1 = create(&c, "C1", None).unwrap();
        let c2 = create(&c, "C2", None).unwrap();
        reorder(&c, &[c2.id, c1.id, c2.id, 999]).unwrap();
        let order: Vec<String> = list(&c).unwrap().into_iter().map(|l| l.name).collect();
        assert_eq!(order, vec!["C2", "C1", "Keep"]);
    }

    #[test]
    fn filter_search_sort() {
        let root = std::env::temp_dir().join(format!("bm-labels-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paths = crate::config::Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        for (id, name) in [("1", "Alpha"), ("2", "Bravo"), ("3", "Charlie"), ("4", "Delta")] {
            conn.execute("INSERT INTO items(id, name, added_at) VALUES(?, ?, 0)", [id, name]).unwrap();
        }
        let x = create(&conn, "Outfits", None).unwrap();
        let y = create(&conn, "Hair", None).unwrap();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assign(&conn, &s(&["1", "3"]), &[x.id], &[]).unwrap();
        assign(&conn, &s(&["2", "3"]), &[y.id], &[]).unwrap();
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());

        let ids = |q: &[(&str, String)]| -> Vec<String> {
            let p = q.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
            crate::query::filter_items(&app, &p).unwrap().into_iter().map(|i| i.id).collect()
        };
        let sorted = |mut v: Vec<String>| { v.sort(); v };
        let both = format!("{},{}", x.id, y.id);
        assert_eq!(sorted(ids(&[("labels", both.clone())])), s(&["1", "2", "3"]));
        assert_eq!(ids(&[("labels", both), ("label_mode", "all".into())]), s(&["3"]));
        assert_eq!(ids(&[("labels", "none".into())]), s(&["4"]));
        assert_eq!(sorted(ids(&[("labels", format!("none,{}", y.id))])), s(&["2", "3", "4"]));
        assert_eq!(sorted(ids(&[("q", "label:outfits".into())])), s(&["1", "3"]));
        assert_eq!(sorted(ids(&[("q", "label:fit".into())])), s(&["1", "3"]));
        assert_eq!(ids(&[("q", "is:unlabeled".into())]), s(&["4"]));
        assert_eq!(sorted(ids(&[("q", "-label:hair".into())])), s(&["1", "4"]));
        // Label order (Outfits first), names A→Z inside, unlabeled last in both directions.
        assert_eq!(ids(&[("sort", "label".into())]), s(&["1", "3", "2", "4"]));
        assert_eq!(ids(&[("sort", "label".into()), ("order", "asc".into())]), s(&["2", "3", "1", "4"]));
        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }
}
