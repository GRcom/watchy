//! Updates of an installed Watchy from GitHub releases (`watchy_core::update`): check, download, verify, replace.
//! Everything runs on a background thread; the window reads `Updater::phase` each frame.
//!
//! Network without crates: `curl.exe` of Windows (public repository, REST API), else the GitHub CLI `gh` with the
//! user's own login (private repository). Only the release JSON and the zip are fetched; nothing about the user is
//! sent (fixed User-Agent «watchy-updater»).
//! Install: the zip is unpacked with `tar.exe` of Windows into `<install>\update`; `watchy.exe` is renamed to
//! `watchy.old.exe` (an open window and the timer keep running the old program) and the new one is copied in; a changed
//! watcher is asked to stop (event per install folder, it writes its open spans first; an old watcher without the
//! event is ended after 5 s), replaced and started again through Explorer — only if it was running. The new window is
//! used after a restart. Works only in an installed copy, never in `target\`.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use watchy_core::update::{self, Release, REPO};
use watchy_core::{time, win32};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    /// the newest release is not newer (time of the check)
    UpToDate(i64),
    /// a newer release: waits for «Обновить» (or installs at once in the auto mode)
    Found(Release),
    Installing(String),
    /// installed: tag and what happened to the watcher
    Installed(String, String),
    Failed(String),
}

pub struct Updater {
    phase: Arc<Mutex<Phase>>,
    /// time of the last check started (ms), 0 = none yet
    last_check: i64,
}

impl Updater {
    pub fn new() -> Updater {
        Updater { phase: Arc::new(Mutex::new(Phase::Idle)), last_check: 0 }
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().map(|p| p.clone()).unwrap_or(Phase::Idle)
    }

    fn busy(&self) -> bool {
        matches!(self.phase(), Phase::Checking | Phase::Installing(_))
    }

    /// Asks GitHub now (button «Проверить»).
    pub fn check(&mut self) {
        if self.busy() {
            return;
        }
        self.last_check = time::now_ms();
        let ph = self.phase.clone();
        set(&ph, Phase::Checking);
        std::thread::spawn(move || {
            let p = match find_newer() {
                Ok(Some(r)) => Phase::Found(r),
                Ok(None) => Phase::UpToDate(time::now_ms()),
                Err(e) => Phase::Failed(format!("Обновления не проверены: {e}")),
            };
            set(&ph, p);
        });
    }

    /// Downloads and installs `r` into the folder of the running program.
    pub fn install(&mut self, r: Release) {
        if self.busy() {
            return;
        }
        let ph = self.phase.clone();
        set(&ph, Phase::Installing(r.tag.clone()));
        std::thread::spawn(move || {
            let p = match install_dir().and_then(|d| install_into(&r, &d, true)) {
                Ok(w) => Phase::Installed(r.tag.clone(), w),
                Err(e) => Phase::Failed(format!("Обновление {} не установлено: {e}", r.tag)),
            };
            set(&ph, p);
        });
    }

    /// Each frame: the first check a few seconds after the start, then every `CHECK_EVERY_MS`; in the auto mode a found
    /// release is installed at once.
    pub fn tick(&mut self, mode: watchy_core::prefs::Updates, started: i64) {
        use watchy_core::prefs::Updates;
        if mode == Updates::Off || install_dir().is_err() {
            return;
        }
        let now = time::now_ms();
        let due = if self.last_check == 0 { now - started > 5_000 } else { now - self.last_check > update::CHECK_EVERY_MS };
        if due && !self.busy() && !matches!(self.phase(), Phase::Installed(..)) {
            self.check();
        }
        if mode == Updates::Auto {
            if let Phase::Found(r) = self.phase() {
                self.install(r);
            }
        }
    }
}

fn set(ph: &Arc<Mutex<Phase>>, p: Phase) {
    if let Ok(mut g) = ph.lock() {
        *g = p;
    }
}

/// Folder of the running program when it is an installed copy (not a build in `target\`).
pub fn install_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("нет папки программы")?.to_path_buf();
    let low = dir.to_string_lossy().to_lowercase();
    if low.contains("\\target\\") || low.ends_with("\\target") {
        return Err("это сборка в target, а не установленная копия".into());
    }
    Ok(dir)
}

fn system32(exe: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    root.join("System32").join(exe)
}

/// Runs a program without a console window; stdout on success, else the first line of stderr.
fn run(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let out = cmd.creation_flags(CREATE_NO_WINDOW).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
    Err(if line.is_empty() { format!("код выхода {}", out.status.code().unwrap_or(-1)) } else { line })
}

fn gh() -> Option<PathBuf> {
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Program Files"));
    let fixed = pf.join("GitHub CLI").join("gh.exe");
    if fixed.is_file() {
        return Some(fixed);
    }
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("gh.exe")).find(|f| f.is_file()))
}

fn curl() -> Command {
    let mut c = Command::new(system32("curl.exe"));
    c.args(["-sS", "--connect-timeout", "8", "--max-time", "20", "-A", "watchy-updater"]);
    c
}

/// The latest release through the REST API.
fn latest_via_api() -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    run(curl().args(["-L", "--fail", "-H", "Accept: application/vnd.github+json", &url]))
        .and_then(|b| update::parse_release(&String::from_utf8_lossy(&b), false))
}

/// The latest release through the web pages of github.com (when api.github.com does not answer): the tag from the
/// redirect of `/releases/latest`, the checksum from `<asset>.sha256` (without it `install_into` refuses the release).
fn latest_via_web() -> Result<Release, String> {
    // github.com keeps serving an old redirect for the bare URL for a while after a release (seen 2026-12-16, despite
    // `Cache-Control: no-cache`); a changing query string gets the current one
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let url = format!("https://github.com/{REPO}/releases/latest?t={t}");
    let out = run(curl().args(["-o", "NUL", "-w", "%{redirect_url}", &url]))?;
    let tag = update::tag_from_redirect(&String::from_utf8_lossy(&out)).ok_or("на GitHub нет ни одного релиза")?;
    let mut r = update::release_from_tag(&tag);
    if let Ok(b) = run(curl().args(["-L", "--fail", "--retry", "2", &format!("{}.sha256", r.url)])) {
        r.sha256 = update::parse_sha256_file(&String::from_utf8_lossy(&b));
    }
    Ok(r)
}

/// The latest release: the REST API, else the web pages of github.com, else the user's gh login (a private
/// repository).
fn latest() -> Result<Release, String> {
    let e1 = match latest_via_api() {
        Ok(r) => return Ok(r),
        Err(e) => e,
    };
    let e2 = match latest_via_web() {
        Ok(r) => return Ok(r),
        Err(e) => e,
    };
    let Some(gh) = gh() else {
        return Err(format!("GitHub не ответил (API: {e1}; github.com: {e2})"));
    };
    run(Command::new(gh).args(["release", "view", "--repo", REPO, "--json", "tagName,body,assets"]))
        .and_then(|b| update::parse_release(&String::from_utf8_lossy(&b), true))
        .map_err(|e3| format!("GitHub не ответил (API: {e1}; github.com: {e2}; gh: {e3})"))
}

/// The newest release if it is newer than this program.
fn find_newer() -> Result<Option<Release>, String> {
    let r = latest()?;
    Ok(update::newer(&r.tag, CURRENT).then_some(r))
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::read(a), std::fs::read(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// `name` in `dir` or one folder below.
fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir())
        .map(|p| p.join(name)).find(|p| p.is_file())
}

/// Downloads, checks and puts the release into `dir`; a release without a SHA-256 is refused. `restart_watcher`: stop
/// the running watcher of `dir` and start the new one (tests: false). Returns a line about the watcher.
pub fn install_into(r: &Release, dir: &Path, restart_watcher: bool) -> Result<String, String> {
    let want = r.sha256.as_ref().ok_or("нет контрольной суммы файла (её нет в релизе или она не скачалась), файл не установлен")?;
    let work = dir.join("update");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("папка {}: {e}", work.display()))?;
    let zip = work.join(&r.asset);
    if r.via_gh {
        let gh = gh().ok_or("GitHub CLI (gh) не найден")?;
        run(Command::new(gh).args(["release", "download", &r.tag, "--repo", REPO, "--pattern", &r.asset, "--dir"])
            .arg(&work).arg("--clobber")).map_err(|e| format!("загрузка через gh: {e}"))?;
    } else {
        run(Command::new(system32("curl.exe")).args(["-sS", "-L", "--fail", "--max-time", "600", "-H",
            "User-Agent: watchy-updater", "-o"]).arg(&zip).arg(&r.url)).map_err(|e| format!("загрузка: {e}"))?;
    }
    let bytes = std::fs::read(&zip).map_err(|e| format!("файл не скачался: {e}"))?;
    if r.size > 0 && bytes.len() as u64 != r.size {
        return Err(format!("файл скачался не целиком: {} из {} байт", bytes.len(), r.size));
    }
    if &update::sha256_hex(&bytes) != want {
        return Err("контрольная сумма файла не совпала с GitHub, файл не установлен".into());
    }
    let x = work.join("x");
    std::fs::create_dir_all(&x).map_err(|e| e.to_string())?;
    run(Command::new(system32("tar.exe")).arg("-xf").arg(&zip).arg("-C").arg(&x)).map_err(|e| format!("распаковка: {e}"))?;
    let new_main = find_in(&x, "watchy.exe").ok_or("в архиве нет watchy.exe")?;
    let new_watch = find_in(&x, "watchy-watcher.exe").ok_or("в архиве нет watchy-watcher.exe")?;

    // the window program: the running one is renamed, the new one copied in
    let cur = dir.join("watchy.exe");
    if !same_file(&new_main, &cur) {
        let old = dir.join("watchy.old.exe");
        if old.exists() && std::fs::remove_file(&old).is_err() {
            return Err("watchy.old.exe ещё занят: закройте окно таймера и прошлые окна Watchy и повторите".into());
        }
        if cur.exists() {
            std::fs::rename(&cur, &old).map_err(|e| format!("watchy.exe не переименован: {e}"))?;
        }
        if let Err(e) = std::fs::copy(&new_main, &cur) {
            let _ = std::fs::rename(&old, &cur);
            return Err(format!("watchy.exe не скопирован: {e}"));
        }
    }

    // the watcher
    let wcur = dir.join("watchy-watcher.exe");
    let mut watcher = "watcher не менялся".to_string();
    if !same_file(&new_watch, &wcur) {
        let wold = dir.join("watchy-watcher.old.exe");
        let _ = std::fs::remove_file(&wold);
        let running = if restart_watcher { win32::processes_in(dir, "watchy-watcher.exe") } else { Vec::new() };
        if wcur.exists() {
            std::fs::rename(&wcur, &wold).map_err(|e| format!("watchy-watcher.exe не переименован: {e}"))?;
        }
        if let Err(e) = std::fs::copy(&new_watch, &wcur) {
            let _ = std::fs::rename(&wold, &wcur);
            return Err(format!("watchy-watcher.exe не скопирован: {e}"));
        }
        watcher = "watcher обновлён".into();
        if !running.is_empty() {
            watcher = restart(dir, &running);
        }
        let _ = std::fs::remove_file(&wold);
    }
    for f in ["README.md", "LICENSE", "icon.ico"] {
        if let Some(p) = find_in(&x, f) {
            let _ = std::fs::copy(p, dir.join(f));
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    Ok(watcher)
}

/// Stops the running watcher(s) of `dir` (event first, then by force) and starts the new one through Explorer.
fn restart(dir: &Path, pids: &[u32]) -> String {
    let ev = win32::Event::open(&update::stop_event_name(dir));
    if let Some(e) = &ev {
        e.set();
    }
    let mut forced = false;
    for _ in 0..50 {
        if !pids.iter().any(|p| win32::alive(*p)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    for p in pids.iter().filter(|p| win32::alive(**p)) {
        forced |= win32::terminate(*p);
    }
    std::thread::sleep(Duration::from_millis(300));
    if let Some(e) = &ev {
        e.reset();
    }
    drop(ev);
    let _ = Command::new("explorer.exe").arg(dir.join("watchy-watcher.exe")).spawn();
    for _ in 0..50 {
        if win32::mutex_exists(win32::WATCHER_MUTEX) {
            return if forced { "watcher перезапущен (старый остановлен принудительно)".into() }
                   else { "watcher перезапущен".into() };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    "watcher не запустился: нажмите «Запустить» внизу окна".into()
}

/// Opens the new window and closes this one.
pub fn reopen() -> Result<(), String> {
    let dir = install_dir()?;
    Command::new(dir.join("watchy.exe")).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Removes `watchy.old.exe` left by an update (fails quietly while an old window or timer still runs it).
pub fn clean_old() {
    if let Ok(d) = install_dir() {
        let _ = std::fs::remove_file(d.join("watchy.old.exe"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release zip on disk (file:// URL through curl.exe), installed into a scratch folder: the window program is
    /// replaced and the old one kept as watchy.old.exe; a wrong or missing checksum installs nothing.
    /// Network check against the real repository (run by hand: `cargo test -p watchy -- --ignored latest`).
    #[test]
    #[ignore]
    fn latest_release_on_github() {
        match latest_via_api() {
            Ok(r) => println!("api: {} {} {} bytes sha256 {:?}", r.tag, r.asset, r.size, r.sha256),
            Err(e) => println!("api failed: {e}"),
        }
        let r = latest_via_web().unwrap();
        println!("web: {} {} sha256 {:?}", r.tag, r.url, r.sha256);
        let head = run(curl().args(["-I", "-L", "--fail", "-o", "NUL", "-w", "%{http_code} %{size_download}", &r.url]));
        println!("asset: {head:?}");
        assert!(head.is_ok());
        println!("chosen: {:?}", latest().map(|r| r.tag));
    }

    #[test]
    fn install_from_a_zip() {
        let t = std::env::temp_dir().join(format!("watchy-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (pack, inst) = (t.join("pack").join("watchy-9.9.9"), t.join("inst"));
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::create_dir_all(&inst).unwrap();
        std::fs::write(pack.join("watchy.exe"), b"new main").unwrap();
        std::fs::write(pack.join("watchy-watcher.exe"), b"same watcher").unwrap();
        std::fs::write(pack.join("README.md"), b"readme").unwrap();
        std::fs::write(inst.join("watchy.exe"), b"old main").unwrap();
        std::fs::write(inst.join("watchy-watcher.exe"), b"same watcher").unwrap();
        let zip = t.join("watchy-9.9.9-windows-x64.zip");
        run(Command::new(system32("tar.exe")).arg("-a").arg("-cf").arg(&zip).arg("-C").arg(t.join("pack"))
            .arg("watchy-9.9.9")).unwrap();
        let bytes = std::fs::read(&zip).unwrap();
        let url = format!("file:///{}", zip.display().to_string().replace('\\', "/"));
        let mut r = Release { tag: "v9.9.9".into(), notes: String::new(), asset: "watchy-9.9.9-windows-x64.zip".into(),
                              url, size: bytes.len() as u64, sha256: Some("00".repeat(32)), via_gh: false };
        let e = install_into(&r, &inst, false).unwrap_err();
        assert!(e.contains("контрольная сумма"), "{e}");
        assert_eq!(std::fs::read(inst.join("watchy.exe")).unwrap(), b"old main");
        r.sha256 = None;
        let e = install_into(&r, &inst, false).unwrap_err();
        assert!(e.contains("нет контрольной суммы"), "{e}");
        assert_eq!(std::fs::read(inst.join("watchy.exe")).unwrap(), b"old main");
        r.sha256 = Some(update::sha256_hex(&bytes));
        assert_eq!(install_into(&r, &inst, false).unwrap(), "watcher не менялся");
        assert_eq!(std::fs::read(inst.join("watchy.exe")).unwrap(), b"new main");
        assert_eq!(std::fs::read(inst.join("watchy.old.exe")).unwrap(), b"old main");
        assert_eq!(std::fs::read(inst.join("README.md")).unwrap(), b"readme");
        assert!(!inst.join("update").exists());
        // a second install of the same release changes nothing and replaces watchy.old.exe only when needed
        assert!(install_into(&r, &inst, false).is_ok());
        assert_eq!(std::fs::read(inst.join("watchy.old.exe")).unwrap(), b"old main");
        let _ = std::fs::remove_dir_all(&t);
    }

    /// The stop event is seen through a second handle and can be reset; this test process is found by its folder.
    #[test]
    fn stop_event_and_processes() {
        let name = format!("Local\\watchy-test-stop-{}", std::process::id());
        let a = win32::Event::open(&name).unwrap();
        let b = win32::Event::open(&name).unwrap();
        assert!(!b.is_set());
        a.set();
        assert!(b.is_set());
        a.reset();
        assert!(!b.is_set());
        let exe = std::env::current_exe().unwrap();
        let file = exe.file_name().unwrap().to_string_lossy().to_string();
        assert!(win32::processes_in(exe.parent().unwrap(), &file).contains(&std::process::id()));
        assert!(win32::processes_in(&std::env::temp_dir(), &file).is_empty());
        assert!(win32::alive(std::process::id()));
    }
}
