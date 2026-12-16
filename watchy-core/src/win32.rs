//! Hand-declared Win32 calls (no crates): foreground window, exe names, last input, single-instance mutex, file and
//! folder dialogs, system sound, bringing a window to the front, window position, DWM corners and border of the own
//! window.

#[repr(C)]
struct LastInputInfo {
    cb_size: u32,
    dw_time: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: isize) -> i32;
    fn GetLastInputInfo(plii: *mut LastInputInfo) -> i32;
    fn EnumWindows(cb: unsafe extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn MessageBeep(kind: u32) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
    fn SetForegroundWindow(hwnd: isize) -> i32;
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn IsIconic(hwnd: isize) -> i32;
    fn GetWindowRect(hwnd: isize, r: *mut Rect) -> i32;
    fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, pv: *mut Rect, win_ini: u32) -> i32;
    fn MonitorFromRect(r: *const Rect, flags: u32) -> isize;
    fn GetDpiForWindow(hwnd: isize) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn CloseHandle(h: isize) -> i32;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
    fn GetTickCount() -> u32;
    fn CreateMutexW(attr: *const u8, owner: i32, name: *const u16) -> isize;
    fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
    fn CreateEventW(attr: *const u8, manual_reset: i32, initial: i32, name: *const u16) -> isize;
    fn SetEvent(h: isize) -> i32;
    fn ResetEvent(h: isize) -> i32;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(snap: isize, pe: *mut ProcessEntry) -> i32;
    fn Process32NextW(snap: isize, pe: *mut ProcessEntry) -> i32;
    fn TerminateProcess(h: isize, code: u32) -> i32;
    fn GetCurrentProcessId() -> u32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const u32, size: u32) -> i32;
}

/// PROCESSENTRY32W
#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap_id: usize,
    module_id: u32,
    threads: u32,
    parent: u32,
    pri: i32,
    flags: u32,
    exe: [u16; 260],
}

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_TERMINATE: u32 = 0x0001;
const TH32CS_SNAPPROCESS: u32 = 0x2;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 0x102;
const SYNCHRONIZE: u32 = 0x0010_0000;
const ERROR_ALREADY_EXISTS: u32 = 183;
pub const WATCHER_MUTEX: &str = "Local\\watchy-watcher";
pub const TIMER_MUTEX: &str = "Local\\watchy-timer";
const MB_ICONASTERISK: u32 = 0x40;
const SW_RESTORE: i32 = 9;
const SWP_NOSIZE: u32 = 0x1;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;
const SPI_GETWORKAREA: u32 = 0x30;
const MONITOR_DEFAULTTONULL: u32 = 0;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Milliseconds since the last keyboard / mouse input of the session.
pub fn idle_ms() -> i64 {
    let mut lii = LastInputInfo { cb_size: std::mem::size_of::<LastInputInfo>() as u32, dw_time: 0 };
    unsafe {
        if GetLastInputInfo(&mut lii) == 0 {
            return 0;
        }
        GetTickCount().wrapping_sub(lii.dw_time) as i64
    }
}

/// Exe file name (lower case) of a process.
/// Full path of the program of a process.
pub fn image_of(pid: u32) -> Option<std::path::PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        (ok != 0).then(|| std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
    }
}

/// Processes started as `exe` (file name) whose program lies in `dir` (also after the file was renamed).
pub fn processes_in(dir: &std::path::Path, exe: &str) -> Vec<u32> {
    let want = dir.to_string_lossy().to_lowercase();
    let want = want.trim_end_matches(['\\', '/']);
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1 || snap == 0 {
            return out;
        }
        let mut pe: ProcessEntry = std::mem::zeroed();
        pe.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut ok = Process32FirstW(snap, &mut pe);
        while ok != 0 {
            let n = pe.exe.iter().position(|c| *c == 0).unwrap_or(pe.exe.len());
            if String::from_utf16_lossy(&pe.exe[..n]).eq_ignore_ascii_case(exe) {
                let parent = image_of(pe.pid).and_then(|p| p.parent().map(|d| d.to_string_lossy().to_lowercase()));
                if parent.as_deref().map(|d| d.trim_end_matches(['\\', '/'])) == Some(want) {
                    out.push(pe.pid);
                }
            }
            ok = Process32NextW(snap, &mut pe);
        }
        CloseHandle(snap);
    }
    out
}

/// The process still runs.
pub fn alive(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h == 0 {
            return false;
        }
        let r = WaitForSingleObject(h, 0);
        CloseHandle(h);
        r == WAIT_TIMEOUT
    }
}

/// Ends a process at once (its open work is lost): only for a watcher that does not know the stop event.
pub fn terminate(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h == 0 {
            return false;
        }
        let ok = TerminateProcess(h, 1);
        CloseHandle(h);
        ok != 0
    }
}

/// Named manual-reset event (`update::stop_event_name`): the updater sets it, the watcher polls it. Closed on drop.
pub struct Event(isize);

impl Event {
    pub fn open(name: &str) -> Option<Event> {
        let w = wide(name);
        let h = unsafe { CreateEventW(std::ptr::null(), 1, 0, w.as_ptr()) };
        (h != 0).then_some(Event(h))
    }
    pub fn is_set(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
    pub fn set(&self) {
        unsafe { SetEvent(self.0) };
    }
    pub fn reset(&self) {
        unsafe { ResetEvent(self.0) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn exe_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        path.rsplit(['\\', '/']).next().map(|s| s.to_ascii_lowercase())
    }
}

fn title_of(hwnd: isize) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd).clamp(0, 4096);
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn pid_of(hwnd: isize) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

/// The visible top-level window of this process with this title; 0 when there is none yet.
pub fn own_window(title: &str) -> isize {
    let mut hwnds: Vec<isize> = Vec::new();
    unsafe { EnumWindows(collect, &mut hwnds as *mut Vec<isize> as isize) };
    let me = unsafe { GetCurrentProcessId() };
    hwnds.into_iter().find(|&h| pid_of(h) == me && title_of(h) == title).unwrap_or(0)
}

/// Windows 11 frame of a window without the system title bar: rounded corners (DWMWA_WINDOW_CORNER_PREFERENCE =
/// DWMWCP_ROUND) and the 1 px border in `border` (0xRRGGBB; None = no border). Older Windows ignore both; true when
/// the corner call was accepted.
pub fn dwm_frame(hwnd: isize, border: Option<u32>) -> bool {
    const CORNER: u32 = 33;
    const BORDER: u32 = 34;
    const ROUND: u32 = 2;
    const NO_COLOR: u32 = 0xFFFF_FFFE;
    let colorref = border.map_or(NO_COLOR, |c| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF));
    unsafe {
        let ok = DwmSetWindowAttribute(hwnd, CORNER, &ROUND, 4) == 0;
        DwmSetWindowAttribute(hwnd, BORDER, &colorref, 4);
        ok
    }
}

/// (exe lower case, title) of the foreground window.
pub fn foreground() -> Option<(String, String)> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd == 0 {
        return None;
    }
    Some((exe_of(pid_of(hwnd))?, title_of(hwnd)))
}

unsafe extern "system" fn collect(hwnd: isize, lparam: isize) -> i32 {
    let v = unsafe { &mut *(lparam as *mut Vec<isize>) };
    if unsafe { IsWindowVisible(hwnd) } != 0 && unsafe { GetWindowTextLengthW(hwnd) } > 0 {
        v.push(hwnd);
    }
    1
}

/// Exe names (lower case, sorted, unique) of the visible top-level windows with a title.
pub fn window_exes() -> Vec<String> {
    let mut hwnds: Vec<isize> = Vec::new();
    unsafe { EnumWindows(collect, &mut hwnds as *mut Vec<isize> as isize) };
    let mut out: Vec<String> = hwnds.into_iter().filter_map(|h| exe_of(pid_of(h))).collect();
    out.sort();
    out.dedup();
    out
}

/// Takes the named mutex; false if another holder exists. The handle lives until the process ends.
pub fn single_instance(name: &str) -> bool {
    let w = wide(name);
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, w.as_ptr());
        h != 0 && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Whether some process holds the named mutex.
pub fn mutex_exists(name: &str) -> bool {
    let w = wide(name);
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, w.as_ptr());
        if h != 0 {
            CloseHandle(h);
            true
        } else {
            false
        }
    }
}

/// The Windows «Asterisk» sound (Control Panel → Sound).
pub fn beep() {
    unsafe { MessageBeep(MB_ICONASTERISK) };
}

/// Brings the top-level window with this exact title to the front (restored if minimized); false if there is none.
pub fn activate(title: &str) -> bool {
    let w = wide(title);
    unsafe {
        let h = FindWindowW(std::ptr::null(), w.as_ptr());
        if h == 0 {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
    true
}

/// Top-level window with this exact title (hidden ones too); 0 if there is none.
pub fn find_window(title: &str) -> isize {
    let w = wide(title);
    unsafe { FindWindowW(std::ptr::null(), w.as_ptr()) }
}

/// Top-left corner of the window in screen pixels; None while it is minimized.
pub fn window_pos(hwnd: isize) -> Option<(i32, i32)> {
    let mut r = Rect::default();
    unsafe {
        if hwnd == 0 || IsIconic(hwnd) != 0 || GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
    }
    Some((r.left, r.top))
}

/// Moves the window (size and Z order unchanged): to `pos` when the middle of its title bar is then on a screen, else
/// into the bottom-right corner of the main screen's work area (above the taskbar), `margin` pixels at 100 % scale in.
pub fn place_window(hwnd: isize, pos: Option<(i32, i32)>, margin: i32) -> bool {
    let mut r = Rect::default();
    unsafe {
        if hwnd == 0 || GetWindowRect(hwnd, &mut r) == 0 {
            return false;
        }
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let on_screen = |(x, y): (i32, i32)| {
        let bar = Rect { left: x + w / 4, top: y, right: x + w - w / 4, bottom: y + 24 };
        unsafe { MonitorFromRect(&bar, MONITOR_DEFAULTTONULL) != 0 }
    };
    let (x, y) = match pos.filter(|p| on_screen(*p)) {
        Some(p) => p,
        None => {
            let mut wa = Rect::default();
            if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa, 0) } == 0 {
                return false;
            }
            let m = margin * (unsafe { GetDpiForWindow(hwnd) }.max(96) as i32) / 96;
            (wa.right - w - m, wa.bottom - h - m)
        }
    };
    unsafe { SetWindowPos(hwnd, 0, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) != 0 }
}

/// Window in front (owner of the dialogs).
pub fn foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow() }
}

#[repr(C)]
struct OpenFileNameW {
    struct_size: u32,
    owner: isize,
    instance: isize,
    filter: *const u16,
    custom_filter: *mut u16,
    max_cust_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    def_ext: *const u16,
    cust_data: isize,
    hook: isize,
    template_name: *const u16,
    reserved_ptr: isize,
    reserved: u32,
    flags_ex: u32,
}

#[repr(C)]
struct BrowseInfoW {
    owner: isize,
    root: isize,
    display_name: *mut u16,
    title: *const u16,
    flags: u32,
    callback: isize,
    lparam: isize,
    image: i32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHBrowseForFolderW(bi: *const BrowseInfoW) -> isize;
    fn SHGetPathFromIDListW(pidl: isize, path: *mut u16) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(p: isize);
    fn CoInitializeEx(reserved: *const u8, coinit: u32) -> i32;
}

const OFN_OVERWRITEPROMPT: u32 = 0x2;
const OFN_NOCHANGEDIR: u32 = 0x8;
const OFN_PATHMUSTEXIST: u32 = 0x800;
const OFN_FILEMUSTEXIST: u32 = 0x1000;
const OFN_EXPLORER: u32 = 0x80000;

/// `filter`: pairs (label, pattern), for example ("Watchy config", "*.json").
fn file_dialog(save: bool, title: &str, filter: &[(&str, &str)], default_name: &str, def_ext: &str) -> Option<String> {
    let mut f: Vec<u16> = Vec::new();
    for (label, pat) in filter {
        f.extend(label.encode_utf16());
        f.push(0);
        f.extend(pat.encode_utf16());
        f.push(0);
    }
    f.push(0);
    let mut buf = vec![0u16; 4096];
    for (i, c) in default_name.encode_utf16().take(4000).enumerate() {
        buf[i] = c;
    }
    let t = wide(title);
    let ext = wide(def_ext);
    let mut ofn = OpenFileNameW {
        struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        owner: foreground_hwnd(),
        instance: 0,
        filter: f.as_ptr(),
        custom_filter: std::ptr::null_mut(),
        max_cust_filter: 0,
        filter_index: 1,
        file: buf.as_mut_ptr(),
        max_file: buf.len() as u32,
        file_title: std::ptr::null_mut(),
        max_file_title: 0,
        initial_dir: std::ptr::null(),
        title: t.as_ptr(),
        flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST
            | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        file_offset: 0,
        file_extension: 0,
        def_ext: if def_ext.is_empty() { std::ptr::null() } else { ext.as_ptr() },
        cust_data: 0,
        hook: 0,
        template_name: std::ptr::null(),
        reserved_ptr: 0,
        reserved: 0,
        flags_ex: 0,
    };
    let ok = unsafe { if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) } };
    if ok == 0 {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

pub fn open_file(title: &str, filter: &[(&str, &str)]) -> Option<String> {
    file_dialog(false, title, filter, "", "")
}

pub fn save_file(title: &str, filter: &[(&str, &str)], default_name: &str, def_ext: &str) -> Option<String> {
    file_dialog(true, title, filter, default_name, def_ext)
}

/// Folder picker.
pub fn pick_folder(title: &str) -> Option<String> {
    const BIF_RETURNONLYFSDIRS: u32 = 0x1;
    const BIF_NEWDIALOGSTYLE: u32 = 0x40;
    unsafe { CoInitializeEx(std::ptr::null(), 0x2) }; // apartment-threaded; "already initialized" is fine
    let t = wide(title);
    let mut name = vec![0u16; 260];
    let bi = BrowseInfoW { owner: foreground_hwnd(), root: 0, display_name: name.as_mut_ptr(), title: t.as_ptr(),
                           flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE, callback: 0, lparam: 0, image: 0 };
    let pidl = unsafe { SHBrowseForFolderW(&bi) };
    if pidl == 0 {
        return None;
    }
    let mut buf = vec![0u16; 1024];
    let ok = unsafe { SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) };
    unsafe { CoTaskMemFree(pidl) };
    if ok == 0 {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}
