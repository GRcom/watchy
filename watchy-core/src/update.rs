//! Updates from GitHub releases: the newest release of `REPO`, its Windows zip, a version check and SHA-256 of the
//! download. Pure part; the network, the files and the processes are in the window (`watchy/src/update.rs`).
//!
//! Two kinds of release JSON are read: the REST API (`GET /repos/{REPO}/releases/latest`: `tag_name`, `body`,
//! `assets[].browser_download_url`, `size`, `digest = "sha256:…"`) and `gh release view --json tagName,body,assets`
//! (`tagName`, `assets[].url`). The asset is the one whose name ends with `ASSET_SUFFIX`.
//! Without the API (a network that blocks or misroutes api.github.com) the tag comes from the redirect of
//! `https://github.com/{REPO}/releases/latest`, the asset is `watchy-<version>-windows-x64.zip` of that tag and its
//! SHA-256 a side file `<asset>.sha256`. A release without a SHA-256 is not installed.

use serde_json::Value;

pub const REPO: &str = "GRcom/watchy";
pub const ASSET_SUFFIX: &str = "-windows-x64.zip";
/// Time between two automatic checks while the window is open.
pub const CHECK_EVERY_MS: i64 = 6 * 3_600_000;

/// «v0.3.0», «0.3», «0.3.0-beta.1» -> (0, 3, 0); a pre-release part is ignored.
pub fn version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next().map(str::parse).transpose().ok()?.unwrap_or(0);
    let c = it.next().map(str::parse).transpose().ok()?.unwrap_or(0);
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c))
}

/// `tag` is a later version than `current`.
pub fn newer(tag: &str, current: &str) -> bool {
    matches!((version(tag), version(current)), (Some(a), Some(b)) if a > b)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    /// release notes (Markdown as written on GitHub)
    pub notes: String,
    pub asset: String,
    /// download URL of the asset (REST: browser_download_url; gh: its url)
    pub url: String,
    pub size: u64,
    /// lower-case hex SHA-256 when GitHub gives one
    pub sha256: Option<String>,
    /// read through the gh CLI (a private repository): download with gh too
    pub via_gh: bool,
}

/// The release in `json` with its Windows asset, or why not.
pub fn parse_release(json: &str, via_gh: bool) -> Result<Release, String> {
    let v: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| format!("ответ не JSON: {e}"))?;
    let s = |o: &Value, keys: &[&str]| keys.iter().find_map(|k| o.get(*k).and_then(Value::as_str)).unwrap_or("").to_string();
    let tag = s(&v, &["tag_name", "tagName"]);
    if tag.is_empty() {
        let msg = s(&v, &["message"]);
        return Err(if msg.is_empty() { "в ответе нет номера версии".into() } else { format!("GitHub: {msg}") });
    }
    let assets = v.get("assets").and_then(Value::as_array).cloned().unwrap_or_default();
    let a = assets.iter().find(|a| s(a, &["name"]).to_lowercase().ends_with(ASSET_SUFFIX))
        .ok_or_else(|| format!("в релизе {tag} нет файла *{ASSET_SUFFIX}"))?;
    let sha256 = s(a, &["digest"]).strip_prefix("sha256:").map(|h| h.to_ascii_lowercase())
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()));
    Ok(Release { tag, notes: s(&v, &["body"]), asset: s(a, &["name"]), url: s(a, &["browser_download_url", "url"]),
                 size: a.get("size").and_then(Value::as_u64).unwrap_or(0), sha256, via_gh })
}

/// Tag in the redirect target of `/releases/latest` (`…/releases/tag/v0.3.0`); None when the repository has no release
/// (the redirect then goes to `/releases`).
pub fn tag_from_redirect(url: &str) -> Option<String> {
    let rest = url.trim().split_once("/releases/tag/")?.1;
    let tag = rest.split(['?', '#', '/']).next()?.trim();
    (!tag.is_empty()).then(|| tag.to_string())
}

/// The release of `tag` as the web pages give it: the asset by the naming rule, no size, no notes.
pub fn release_from_tag(tag: &str) -> Release {
    let asset = format!("watchy-{}{ASSET_SUFFIX}", tag.trim_start_matches(['v', 'V']));
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/{asset}");
    Release { tag: tag.to_string(), notes: String::new(), asset, url, size: 0, sha256: None, via_gh: false }
}

/// First word of a `.sha256` file (`<hex>  <name>` as sha256sum writes it) when it is a SHA-256.
pub fn parse_sha256_file(text: &str) -> Option<String> {
    let h = text.trim_start_matches('\u{feff}').split_whitespace().next()?.to_ascii_lowercase();
    (h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).then_some(h)
}

// ---------------- SHA-256 (FIPS 180-4) ----------------

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
    0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
    0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
    0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut x = h;
        for i in 0..64 {
            let s1 = x[4].rotate_right(6) ^ x[4].rotate_right(11) ^ x[4].rotate_right(25);
            let ch = (x[4] & x[5]) ^ (!x[4] & x[6]);
            let t1 = x[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = x[0].rotate_right(2) ^ x[0].rotate_right(13) ^ x[0].rotate_right(22);
            let maj = (x[0] & x[1]) ^ (x[0] & x[2]) ^ (x[1] & x[2]);
            let t2 = s0.wrapping_add(maj);
            x = [t1.wrapping_add(t2), x[0], x[1], x[2], x[3].wrapping_add(t1), x[4], x[5], x[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(x[i]);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    sha256(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Name of the event that asks the watcher of one install folder to stop (an update replaces it). Per folder, so an
/// update of one copy never stops the watcher of another.
pub fn stop_event_name(dir: &std::path::Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in dir.to_string_lossy().to_lowercase().trim_end_matches(['\\', '/']).bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("Local\\watchy-watcher-stop-{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(version("v0.3.0"), Some((0, 3, 0)));
        assert_eq!(version("0.3"), Some((0, 3, 0)));
        assert_eq!(version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(version("v1.2.3.4"), None);
        assert_eq!(version("latest"), None);
        assert!(newer("v0.3.0", "0.2.0"));
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(!newer("v0.2.0", "0.2.0"));
        assert!(!newer("v0.1.9", "0.2.0"));
        assert!(!newer("nightly", "0.2.0"));
    }

    #[test]
    fn release_json() {
        let rest = r#"{"tag_name": "v0.3.0", "body": "Что нового", "assets": [
            {"name": "notes.txt", "browser_download_url": "https://x/notes.txt", "size": 3},
            {"name": "watchy-0.3.0-windows-x64.zip", "browser_download_url": "https://x/w.zip", "size": 4096,
             "digest": "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789"}]}"#;
        let r = parse_release(rest, false).unwrap();
        assert_eq!((r.tag.as_str(), r.asset.as_str(), r.url.as_str(), r.size), ("v0.3.0", "watchy-0.3.0-windows-x64.zip",
                                                                               "https://x/w.zip", 4096));
        assert_eq!(r.sha256.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"));
        assert_eq!(r.notes, "Что нового");
        let gh = r#"{"tagName": "v0.3.1", "body": "", "assets": [{"name": "watchy-0.3.1-windows-x64.zip",
                     "url": "https://github.com/a/b/releases/download/v0.3.1/w.zip", "size": 10}]}"#;
        let r = parse_release(gh, true).unwrap();
        assert_eq!((r.tag.as_str(), r.sha256.is_none(), r.via_gh), ("v0.3.1", true, true));
        assert!(parse_release(r#"{"message": "Not Found"}"#, false).unwrap_err().contains("Not Found"));
        assert!(parse_release(r#"{"tag_name": "v1.0.0", "assets": []}"#, false).unwrap_err().contains("windows-x64"));
        assert!(parse_release("<html>", false).is_err());
    }

    #[test]
    fn release_from_web_pages() {
        assert_eq!(tag_from_redirect("https://github.com/GRcom/watchy/releases/tag/v0.3.0\n").as_deref(), Some("v0.3.0"));
        assert_eq!(tag_from_redirect("https://github.com/GRcom/watchy/releases/tag/v1.0.0?x=1").as_deref(), Some("v1.0.0"));
        assert_eq!(tag_from_redirect("https://github.com/GRcom/watchy/releases"), None);
        assert_eq!(tag_from_redirect(""), None);
        let r = release_from_tag("v0.3.0");
        assert_eq!(r.asset, "watchy-0.3.0-windows-x64.zip");
        assert_eq!(r.url, "https://github.com/GRcom/watchy/releases/download/v0.3.0/watchy-0.3.0-windows-x64.zip");
        assert!(r.sha256.is_none() && r.size == 0 && !r.via_gh);
        let h = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(parse_sha256_file(&format!("{}  watchy-0.3.0-windows-x64.zip\n", h.to_uppercase())).as_deref(), Some(h));
        assert_eq!(parse_sha256_file("Not Found"), None);
    }

    #[test]
    fn sha256_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
                   "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
        assert_eq!(sha256_hex(&vec![b'a'; 1_000_000]),
                   "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    fn stop_event_per_folder() {
        use std::path::Path;
        let a = stop_event_name(Path::new("C:\\Users\\X\\Watchy"));
        assert_eq!(a, stop_event_name(Path::new("c:\\users\\x\\watchy\\")));
        assert_ne!(a, stop_event_name(Path::new("C:\\Temp\\Watchy")));
        assert!(a.starts_with("Local\\watchy-watcher-stop-"));
    }
}
