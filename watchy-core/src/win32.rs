//! Hand-declared Win32 calls (no crates): foreground window, exe names, last input, single-instance mutex, file and
//! folder dialogs.

#[repr(C)]
struct LastInputInfo {
    cb_size: u32,
    dw_time: u32,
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
}

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const SYNCHRONIZE: u32 = 0x0010_0000;
const ERROR_ALREADY_EXISTS: u32 = 183;
pub const WATCHER_MUTEX: &str = "Local\\watchy-watcher";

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
