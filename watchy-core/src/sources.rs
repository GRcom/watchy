//! Sources of known numbers for «groups by number»:
//! - `folder`: every subfolder of a folder (names starting with `_` or `.` skipped) is one group; all numbers in its name
//!   are names of that group; the folder name is the group's label.
//! - `json`: a list of items in a JSON file. `items` is a dot path to the list (`*` walks every key of an object or
//!   every element of an array); `id` is the field with the group name; `aliases` are fields with more names (a value or
//!   an array); `tag` is a field shown next to the group (`*` = the key matched by the first `*` in `items`); `prefer`
//!   {field: value} gives such items priority when two items claim the same number.
//!
//! JSON sources are read first, then folders (a folder joins the group of a number already known).

use crate::numbers::NumberIndex;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct JsonSource {
    pub path: String,
    pub items: String,
    pub id: String,
    pub aliases: Vec<String>,
    pub tag: String,
    pub prefer_field: String,
    pub prefer_value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Folder(String),
    Json(JsonSource),
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn texts(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(text).collect(),
        Some(x) => text(x).into_iter().collect(),
        None => Vec::new(),
    }
}

/// Items at a dot path with `*` wildcards: (keys matched by the wildcards, item). A list at the end is expanded.
pub fn walk<'a>(root: &'a Value, path: &str) -> Vec<(Vec<String>, &'a Value)> {
    let mut cur: Vec<(Vec<String>, &Value)> = vec![(Vec::new(), root)];
    for seg in path.split('.').map(str::trim).filter(|s| !s.is_empty()) {
        let mut next = Vec::new();
        for (keys, v) in cur {
            if seg == "*" {
                match v {
                    Value::Object(m) => {
                        for (k, x) in m {
                            let mut kk = keys.clone();
                            kk.push(k.clone());
                            next.push((kk, x));
                        }
                    }
                    Value::Array(a) => {
                        for (i, x) in a.iter().enumerate() {
                            let mut kk = keys.clone();
                            kk.push(i.to_string());
                            next.push((kk, x));
                        }
                    }
                    _ => {}
                }
            } else if let Some(x) = v.get(seg) {
                next.push((keys, x));
            }
        }
        cur = next;
    }
    let mut out = Vec::new();
    for (keys, v) in cur {
        match v {
            Value::Array(a) => out.extend(a.iter().map(|x| (keys.clone(), x))),
            _ => out.push((keys, v)),
        }
    }
    out
}

fn load_json(src: &JsonSource, idx: &mut NumberIndex) -> Result<usize, String> {
    let t = std::fs::read_to_string(&src.path).map_err(|e| format!("{}: {e}", src.path))?;
    let root: Value = serde_json::from_str(&t).map_err(|e| format!("{}: {e}", src.path))?;
    let mut n = 0;
    for (keys, item) in walk(&root, &src.items) {
        let Some(id) = item.get(&src.id).and_then(text) else { continue };
        let tag = match src.tag.as_str() {
            "" => String::new(),
            "*" | "*1" => keys.first().cloned().unwrap_or_default(),
            f => item.get(f).and_then(text).unwrap_or_default(),
        };
        let prio = if !src.prefer_field.is_empty()
            && item.get(&src.prefer_field).and_then(text).as_deref() == Some(src.prefer_value.as_str()) { 2 } else { 1 };
        let mut toks = vec![id.clone()];
        for a in &src.aliases {
            toks.extend(texts(item.get(a)));
        }
        for t in toks {
            idx.add(&t, &id, &tag, prio);
        }
        n += 1;
    }
    Ok(n)
}

fn load_folder(path: &str, idx: &mut NumberIndex) -> Result<usize, String> {
    let rd = std::fs::read_dir(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    let mut names: Vec<String> = rd.filter_map(|e| e.ok()).filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('_') && !n.starts_with('.')).collect();
    names.sort();
    for n in &names {
        idx.add_folder(n);
    }
    Ok(names.len())
}

/// Builds the index of known numbers. Errors (missing file etc.) go to `idx.warnings`.
pub fn build_index(sources: &[Source]) -> NumberIndex {
    let mut idx = NumberIndex::default();
    for s in sources {
        if let Source::Json(j) = s {
            if let Err(e) = load_json(j, &mut idx) {
                idx.warnings.push(e);
            }
        }
    }
    for s in sources {
        if let Source::Folder(p) = s {
            if let Err(e) = load_folder(p, &mut idx) {
                idx.warnings.push(e);
            }
        }
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_and_folder_sources() {
        let t = std::env::temp_dir().join(format!("watchy-src-{}", std::process::id()));
        std::fs::create_dir_all(t.join("work")).unwrap();
        for f in ["12. 100200300_Musterstadt_Nord", "34. QR0707-2003004", "_incoming", "56. 8008008 Neu"] {
            std::fs::create_dir_all(t.join("work").join(f)).unwrap();
        }
        let list = r#"{"formats": {"A": {"examples": [
            {"site_id": "100200300", "ids": ["100200300", "556677", "KL0042"], "status": "active"},
            {"site_id": 400500, "status": "archive"}]},
            "B": {"examples": [{"site_id": "2003004", "code": "QR0707", "status": "active"}]}}}"#;
        std::fs::write(t.join("list.json"), list).unwrap();
        let src = vec![
            Source::Folder(t.join("work").display().to_string()),
            Source::Json(JsonSource { path: t.join("list.json").display().to_string(), items: "formats.*.examples".into(),
                                      id: "site_id".into(), aliases: vec!["ids".into(), "code".into()], tag: "*".into(),
                                      prefer_field: "status".into(), prefer_value: "active".into() }),
            Source::Folder(t.join("missing").display().to_string()),
        ];
        let idx = build_index(&src);
        assert_eq!(idx.match_title("556677_20261116_Plan_AA.dwg").map(|x| x.0).as_deref(), Some("100200300"));
        assert_eq!(idx.match_title("400500.pdf").map(|x| x.0).as_deref(), Some("400500"));
        assert_eq!(idx.resolve("qr0707").as_deref(), Some("2003004"));
        assert_eq!(idx.tag_of("100200300").as_deref(), Some("A"));
        assert_eq!(idx.tag_of("2003004").as_deref(), Some("B"));
        assert_eq!(idx.resolve("8008008").as_deref(), Some("8008008"));
        assert_eq!(idx.names.get("100200300").map(String::as_str), Some("12. 100200300_Musterstadt_Nord"));
        assert_eq!(idx.warnings.len(), 1); // the missing folder
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn example_sites_config() {
        // examples/sites.json with its paths pointed at examples/projects.json and a missing folder
        let mut c = crate::config::Config::from_json(include_str!("../../examples/sites.json")).unwrap();
        assert!(c.numbers.enabled && c.numbers.known_only && c.groups.is_empty());
        assert_eq!(c.numbers.sources.len(), 2);
        let ex = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        for s in c.numbers.sources.iter_mut() {
            match s {
                Source::Json(j) => j.path = ex.join("projects.json").display().to_string(),
                Source::Folder(f) => *f = ex.join("no-such-folder").display().to_string(),
            }
        }
        let idx = build_index(&c.numbers.sources);
        assert_eq!(idx.match_title("4711001_Plan.dwg").map(|x| x.0).as_deref(), Some("100200300"));
        assert_eq!(idx.resolve("ab0002").as_deref(), Some("100200301"));
        assert_eq!(idx.tag_of("200300400").as_deref(), Some("BETA"));
        assert_eq!(idx.warnings.len(), 1); // the folder
    }
}
