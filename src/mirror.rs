//! Universal In-Phone Mod Menu Mirror (`AS3MovieRoot::Invoke` vtable hook).
//!
//! Every VIper mod — including already-compiled store mods — renders its interactive menu by
//! calling `AS3MovieRoot::Invoke("root.viper_set", ...)` and closes it with
//! `AS3MovieRoot::Invoke("root.viper_hide")`.
//!
//! When the player opens a mod's menu from **VIper Phone OS**, this module arms a mirror session:
//! - Intercepts `"root.viper_set"` on `AS3_ROOT_VTABLE + movie_view::VT_INVOKE`, decodes both
//!   legacy 8-arg and trainer-v2 10-arg payloads (title, search, counter, rows TSV, highlight,
//!   description, breadcrumb path, footer hints), pushes the live JSON directly to the 3D phone
//!   screen (`surface::send_message`), and invokes `"root.viper_hide"` on the underlying Scaleform
//!   movie so the floating classic overlay stays invisible.
//! - Intercepts `"root.viper_hide"` when the mirrored mod closes, exiting mirror mode and returning
//!   the 3D phone cleanly to the Phone OS Mod Hub.
//! - Whenever a mod menu is opened via keyboard hotkey or controller chord outside Phone OS
//!   (mirror session `Idle`), every call passes straight through untouched so classic Scaleform
//!   menus remain 100% available as keyboard fallback!

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use viper::phone::json_escape;
use viper_layout::game::movie_view as mv;

struct SpinLock<T> {
    locked: AtomicBool,
    val: UnsafeCell<T>,
}
unsafe impl<T: Send> Sync for SpinLock<T> {}

struct SpinGuard<'a, T>(&'a SpinLock<T>);
impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.0.val.get() }
    }
}
impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0.val.get() }
    }
}
impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        self.0.locked.store(false, Ordering::Release);
    }
}
impl<T> SpinLock<T> {
    const fn new(v: T) -> Self {
        Self { locked: AtomicBool::new(false), val: UnsafeCell::new(v) }
    }
    fn lock(&self) -> SpinGuard<'_, T> {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        SpinGuard(self)
    }
}

/// Maximum time (ms) to wait after opening a mod menu before cancelling an unanswered mirror arm.
pub const ARM_TIMEOUT_MS: u64 = 2500;
/// Grace period (ms) after `bus::any_menu_blocking` clears before auto-closing an orphaned mirror.
pub const BUS_CLOSE_GRACE_MS: u64 = 900;

/// Mirror lifecycle state stored in `MIRROR_STATE`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorState {
    /// Pass-through: classic Scaleform menus render normally on screen.
    Idle = 0,
    /// Waiting for the mod we just launched from Phone OS to call `root.viper_set`.
    Armed = 1,
    /// Actively mirroring a mod's menu onto the 3D phone glass while hiding its Scaleform box.
    Active = 2,
}

impl MirrorState {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Armed,
            2 => Self::Active,
            _ => Self::Idle,
        }
    }
}

/// One parsed row from a `root.viper_set` TSV payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirroredRow {
    /// `"a"` action, `"s"` submenu, `"0"` toggle off, `"1"` toggle on, `"v"` int/float/list value.
    pub kind: String,
    pub label: String,
    pub detail: String,
    pub marked: bool,
    /// `' '` verified, `'u'` unavailable, `'x'` locked experimental, `'e'` unlocked experimental.
    pub status: char,
    pub key: String,
}

/// Decoded live menu view captured from any VIper mod's `root.viper_set` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirroredMenu {
    pub module: String,
    pub mod_title: String,
    pub title: String,
    pub path: String,
    pub search: Option<String>,
    pub counter: String,
    pub highlighted: i32,
    pub description: String,
    pub hints: String,
    pub rows: Vec<MirroredRow>,
}

/// Parses the `\n`-separated, `\t`-delimited rows string produced by `viper`'s `encode_rows`
/// (supports both 3-column legacy format and 6-column trainer-v2 format).
pub fn parse_encoded_rows(raw: &str) -> Vec<MirroredRow> {
    if raw.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for line in raw.split('\n') {
        let mut cols = line.split('\t');
        let Some(kind_raw) = cols.next() else {
            continue;
        };
        let label = cols.next().unwrap_or("").to_string();
        let detail = cols.next().unwrap_or("").to_string();
        let marked = cols.next().is_some_and(|m| m == "1");
        let status = cols
            .next()
            .and_then(|s| s.chars().next())
            .unwrap_or(' ');
        let key = cols.next().unwrap_or("").to_string();
        let kind = match kind_raw {
            "a" | "s" | "0" | "1" | "v" => kind_raw.to_string(),
            _ => "a".to_string(),
        };
        out.push(MirroredRow {
            kind,
            label,
            detail,
            marked,
            status,
            key,
        });
    }
    out
}

impl MirroredMenu {
    /// Serializes this mirrored menu view into a `mirror_state` JSON message for `phone_os.html`.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(2048);
        out.push_str("{\"type\":\"mirror_state\"");
        out.push_str(&format!(",\"module\":\"{}\"", json_escape(&self.module)));
        out.push_str(&format!(",\"mod_title\":\"{}\"", json_escape(&self.mod_title)));
        out.push_str(&format!(",\"title\":\"{}\"", json_escape(&self.title)));
        out.push_str(&format!(",\"path\":\"{}\"", json_escape(&self.path)));
        match &self.search {
            Some(s) => out.push_str(&format!(",\"search\":\"{}\"", json_escape(s))),
            None => out.push_str(",\"search\":null"),
        }
        out.push_str(&format!(",\"counter\":\"{}\"", json_escape(&self.counter)));
        out.push_str(&format!(",\"highlighted\":{}", self.highlighted));
        out.push_str(&format!(",\"description\":\"{}\"", json_escape(&self.description)));
        out.push_str(&format!(",\"hints\":\"{}\"", json_escape(&self.hints)));
        out.push_str(",\"rows\":[");
        for (i, r) in self.rows.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let status_str = match r.status {
                'u' => "u",
                'x' => "x",
                'e' => "e",
                _ => "",
            };
            out.push_str(&format!(
                "{{\"kind\":\"{}\",\"label\":\"{}\",\"detail\":\"{}\",\"marked\":{},\"status\":\"{}\",\"key\":\"{}\"}}",
                json_escape(&r.kind),
                json_escape(&r.label),
                json_escape(&r.detail),
                r.marked,
                status_str,
                json_escape(&r.key),
            ));
        }
        out.push_str("]}");
        out
    }
}

/// Builds a `mirror_close` JSON event for `phone_os.html`.
pub fn close_json(module: &str, reason: &str) -> String {
    format!(
        "{{\"type\":\"mirror_close\",\"module\":\"{}\",\"reason\":\"{}\"}}",
        json_escape(module),
        json_escape(reason)
    )
}

// ── Shared Hook & Session State ──────────────────────────────────────────────────────────

#[derive(Default)]
struct SessionMeta {
    module: String,
    mod_title: String,
    last_title: String,
    last_json: Option<String>,
}

static MIRROR_STATE: AtomicU8 = AtomicU8::new(MirrorState::Idle as u8);
static MIRROR_ROOT: AtomicUsize = AtomicUsize::new(0);
static ARMED_AT_MS: AtomicU64 = AtomicU64::new(0);
static BUS_CLEAR_SINCE_MS: AtomicU64 = AtomicU64::new(0);
static CAPTURE_COUNT: AtomicU32 = AtomicU32::new(0);
static HOOK_INSTALLED: AtomicU8 = AtomicU8::new(0);
static ORIG_INVOKE: AtomicUsize = AtomicUsize::new(0);
static SESSION: SpinLock<Option<SessionMeta>> = SpinLock::new(None);

pub fn state() -> MirrorState {
    MirrorState::from_u8(MIRROR_STATE.load(Ordering::Acquire))
}

pub fn is_hook_installed() -> bool {
    HOOK_INSTALLED.load(Ordering::Acquire) != 0
}

pub fn capture_count() -> u32 {
    CAPTURE_COUNT.load(Ordering::Relaxed)
}

pub fn last_snapshot_json() -> Option<String> {
    if state() != MirrorState::Active {
        return None;
    }
    SESSION
        .lock()
        .as_ref()
        .and_then(|s| s.last_json.clone())
}

/// Arms an in-phone mirror session right before calling `g.open_mod_menu(&module, &action)`.
pub fn begin_session(module: &str, mod_title: &str, now_ms: u64) {
    {
        let mut guard = SESSION.lock();
        *guard = Some(SessionMeta {
            module: module.to_string(),
            mod_title: mod_title.to_string(),
            last_title: String::new(),
            last_json: None,
        });
    }
    MIRROR_ROOT.store(0, Ordering::Release);
    ARMED_AT_MS.store(now_ms.max(1), Ordering::Release);
    BUS_CLEAR_SINCE_MS.store(0, Ordering::Release);
    MIRROR_STATE.store(MirrorState::Armed as u8, Ordering::Release);
    if viper_rt::link::is_linked() {
        viper::log!("viper-phone-os: mirror armed for '{mod_title}' ({module})");
    }
}

/// Cancels or closes any active mirror session and notifies `phone_os.html`.
pub fn end_session(reason: &str) {
    let prev = MirrorState::from_u8(MIRROR_STATE.swap(MirrorState::Idle as u8, Ordering::AcqRel));
    MIRROR_ROOT.store(0, Ordering::Release);
    ARMED_AT_MS.store(0, Ordering::Release);
    BUS_CLEAR_SINCE_MS.store(0, Ordering::Release);
    let module = {
        let mut guard = SESSION.lock();
        let m = guard.as_ref().map(|s| s.module.clone()).unwrap_or_default();
        if let Some(s) = guard.as_mut() {
            s.last_json = None;
            s.last_title.clear();
        }
        m
    };
    if prev != MirrorState::Idle {
        if viper_rt::link::is_linked() {
            viper::log!("viper-phone-os: mirror closed ({reason}, module='{module}')");
        }
        let msg = close_json(&module, reason);
        let _ = viper_rt::surface::send_message(msg.as_bytes());
    }
}

/// Periodic watchdog called on the home thread so an unanswered `Armed` request or an abruptly
/// unloaded target mod never leaves Phone OS stuck waiting.
pub fn tick_watchdog(now_ms: u64, any_menu_blocking: bool, phone_rendering: bool) -> Option<String> {
    match state() {
        MirrorState::Idle => None,
        MirrorState::Armed => {
            let armed_at = ARMED_AT_MS.load(Ordering::Acquire);
            if armed_at != 0 && now_ms.saturating_sub(armed_at) > ARM_TIMEOUT_MS {
                let title = SESSION
                    .lock()
                    .as_ref()
                    .map(|s| s.mod_title.clone())
                    .unwrap_or_default();
                end_session("timeout");
                if title.is_empty() {
                    return Some("Menu did not respond".to_string());
                }
                return Some(format!("{title}: menu did not open"));
            }
            None
        }
        MirrorState::Active => {
            // If the 3D phone is put away while a menu is open, release mirroring so the user can
            // never be trapped with an invisible menu.
            if !phone_rendering && !any_menu_blocking {
                end_session("phone_closed");
                return None;
            }
            if any_menu_blocking {
                BUS_CLEAR_SINCE_MS.store(0, Ordering::Release);
                return None;
            }
            let since = BUS_CLEAR_SINCE_MS.load(Ordering::Acquire);
            if since == 0 {
                BUS_CLEAR_SINCE_MS.store(now_ms.max(1), Ordering::Release);
                None
            } else if now_ms.saturating_sub(since) >= BUS_CLOSE_GRACE_MS {
                end_session("closed");
                None
            } else {
                None
            }
        }
    }
}

// ── Scaleform GFx::Value layout (matches `viper_rt::ui::Value`) ──────────────────────────

#[repr(C)]
struct GfxValue {
    managed: [u64; 2],
    object: usize,
    kind: u32,
    _pad: u32,
    data: u64,
    _pad2: u64,
}

const _: () = assert!(core::mem::size_of::<GfxValue>() == mv::VALUE_SIZE);

/// Decodes a UTF-8 string argument from a Scaleform `GfxValue` (returns `None` for Null/Undefined).
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
unsafe fn read_gfx_str(v: &GfxValue) -> Option<String> {
    let base = v.kind & mv::VALUE_TYPE_MASK;
    if base != mv::VALUE_STRING {
        return None;
    }
    let ptr = if (v.kind & mv::VALUE_MANAGED) != 0 {
        if v.data == 0 {
            return Some(String::new());
        }
        *(v.data as *const usize)
    } else {
        v.data as usize
    };
    if ptr == 0 {
        return Some(String::new());
    }
    let mut len = 0usize;
    while len < 16384 && *((ptr + len) as *const u8) != 0 {
        len += 1;
    }
    let bytes = core::slice::from_raw_parts(ptr as *const u8, len);
    Some(String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
unsafe fn read_gfx_i32(v: &GfxValue) -> i32 {
    match v.kind & mv::VALUE_TYPE_MASK {
        mv::VALUE_INT => v.data as u32 as i32,
        mv::VALUE_UINT => v.data as u32 as i32,
        mv::VALUE_NUMBER => f64::from_bits(v.data) as i32,
        _ => -1,
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
unsafe fn cstr_eq(ptr: *const i8, target: &[u8]) -> bool {
    if ptr.is_null() {
        return false;
    }
    let p = ptr as *const u8;
    for (i, &b) in target.iter().enumerate() {
        if *p.add(i) != b {
            return false;
        }
    }
    *p.add(target.len()) == 0
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod win_hook {
    use super::*;
    use core::ffi::c_void;
    use viper_layout::game as g;
    use viper_rt::win32::{self, PAGE_READWRITE};

    type InvokeFn = unsafe extern "C" fn(usize, *const i8, *mut GfxValue, *const GfxValue, u32) -> bool;

    static HIDE_PATH: &[u8] = b"root.viper_hide\0";

    unsafe extern "C" fn hooked_invoke(
        root: usize,
        path: *const i8,
        result: *mut GfxValue,
        args: *const GfxValue,
        n: u32,
    ) -> bool {
        let orig_addr = ORIG_INVOKE.load(Ordering::Acquire);
        if orig_addr == 0 {
            return false;
        }
        let orig: InvokeFn = core::mem::transmute(orig_addr);

        let st = MirrorState::from_u8(MIRROR_STATE.load(Ordering::Acquire));
        if st == MirrorState::Idle || path.is_null() {
            return orig(root, path, result, args, n);
        }

        // Fast 5-byte prefix filter: ignore all native GTA VI Scaleform calls immediately.
        let p = path as *const u8;
        if *p != b'r' || *p.add(1) != b'o' || *p.add(2) != b'o' || *p.add(3) != b't' || *p.add(4) != b'.' {
            return orig(root, path, result, args, n);
        }

        if cstr_eq(path, b"root.viper_set") {
            let cur_root = MIRROR_ROOT.load(Ordering::Acquire);
            if st == MirrorState::Armed || cur_root == 0 || cur_root == root {
                if !args.is_null() && n >= 6 {
                    let slice = core::slice::from_raw_parts(args, (n as usize).min(12));
                    let title = read_gfx_str(&slice[0]).unwrap_or_default();
                    let search = read_gfx_str(&slice[1]);
                    let counter = read_gfx_str(&slice[2]).unwrap_or_default();
                    let rows_raw = read_gfx_str(&slice[3]).unwrap_or_default();
                    let highlighted = read_gfx_i32(&slice[4]);
                    let description = read_gfx_str(&slice[5]).unwrap_or_default();
                    let path_str = slice.get(8).and_then(|v| read_gfx_str(v)).unwrap_or_default();
                    let hints = slice.get(9).and_then(|v| read_gfx_str(v)).unwrap_or_default();

                    let (module, mod_title) = {
                        let guard = SESSION.lock();
                        match guard.as_ref() {
                            Some(s) => (s.module.clone(), s.mod_title.clone()),
                            None => (String::new(), title.clone()),
                        }
                    };

                    let menu = MirroredMenu {
                        module,
                        mod_title,
                        title,
                        path: path_str,
                        search,
                        counter,
                        highlighted,
                        description,
                        hints,
                        rows: parse_encoded_rows(&rows_raw),
                    };
                    let row_count = menu.rows.len();
                    let hl = menu.highlighted;
                    let page_title = menu.title.clone();
                    let json = menu.to_json();

                    let title_changed = {
                        let mut guard = SESSION.lock();
                        if let Some(meta) = guard.as_mut() {
                            meta.last_json = Some(json.clone());
                            let changed = meta.last_title != page_title;
                            meta.last_title = page_title.clone();
                            changed
                        } else {
                            true
                        }
                    };
                    MIRROR_ROOT.store(root, Ordering::Release);
                    BUS_CLEAR_SINCE_MS.store(0, Ordering::Release);
                    MIRROR_STATE.store(MirrorState::Active as u8, Ordering::Release);
                    let seq = CAPTURE_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
                    if (st == MirrorState::Armed || title_changed) && seq <= 40 {
                        viper::log!(
                            "viper-phone-os: mirror captured #{seq} \"{page_title}\" ({row_count} rows, hl={hl})"
                        );
                    }

                    let _ = viper_rt::surface::send_message(json.as_bytes());
                    // Keep the underlying classic Scaleform overlay completely hidden!
                    let _ = orig(root, HIDE_PATH.as_ptr() as *const i8, result, core::ptr::null(), 0);
                    return true;
                }
            }
        } else if cstr_eq(path, b"root.viper_hide") {
            let cur_root = MIRROR_ROOT.load(Ordering::Acquire);
            if st == MirrorState::Active && (cur_root == 0 || cur_root == root) {
                let ok = orig(root, path, result, args, n);
                end_session("hide");
                return ok;
            }
        }

        orig(root, path, result, args, n)
    }

    pub fn install() -> bool {
        if HOOK_INSTALLED.load(Ordering::Acquire) != 0 {
            return true;
        }
        if !viper_rt::link::is_linked() {
            return false;
        }
        let Some(api) = win32::api() else {
            return false;
        };
        let slot_addr = viper_rt::link::game_addr(g::AS3_ROOT_VTABLE) + mv::VT_INVOKE;
        let expected = viper_rt::link::game_addr(g::AS3_ROOT_INVOKE);
        let hook_addr = hooked_invoke as *const c_void as usize;

        unsafe {
            let cur = *(slot_addr as *const usize);
            if cur == hook_addr {
                HOOK_INSTALLED.store(1, Ordering::Release);
                return true;
            }
            if cur != expected {
                viper::log!(
                    "viper-phone-os: mirror hook skipped (AS3_ROOT_INVOKE slot={cur:#x}, expected={expected:#x})"
                );
                return false;
            }
            ORIG_INVOKE.store(cur, Ordering::Release);
            let mut old_prot = 0u32;
            if (api.virtual_protect)(slot_addr as *const c_void, 8, PAGE_READWRITE, &mut old_prot) == 0 {
                return false;
            }
            *(slot_addr as *mut usize) = hook_addr;
            let mut _dummy = 0u32;
            let _ = (api.virtual_protect)(slot_addr as *const c_void, 8, old_prot, &mut _dummy);
        }
        HOOK_INSTALLED.store(1, Ordering::Release);
        viper::log!("viper-phone-os: installed universal in-phone mod menu mirror hook (AS3MovieRoot::Invoke)");
        true
    }

    pub fn uninstall() {
        end_session("unload");
        if HOOK_INSTALLED.swap(0, Ordering::AcqRel) == 0 {
            return;
        }
        let orig = ORIG_INVOKE.load(Ordering::Acquire);
        if orig == 0 || !viper_rt::link::is_linked() {
            return;
        }
        let Some(api) = win32::api() else {
            return;
        };
        let slot_addr = viper_rt::link::game_addr(g::AS3_ROOT_VTABLE) + mv::VT_INVOKE;
        let hook_addr = hooked_invoke as *const c_void as usize;
        unsafe {
            if *(slot_addr as *const usize) == hook_addr {
                let mut old_prot = 0u32;
                if (api.virtual_protect)(slot_addr as *const c_void, 8, PAGE_READWRITE, &mut old_prot) != 0 {
                    *(slot_addr as *mut usize) = orig;
                    let mut _dummy = 0u32;
                    let _ = (api.virtual_protect)(slot_addr as *const c_void, 8, old_prot, &mut _dummy);
                }
            }
        }
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod win_hook {
    pub fn install() -> bool {
        false
    }
    pub fn uninstall() {
        super::end_session("unload");
    }
}

pub fn install() -> bool {
    win_hook::install()
}

pub fn uninstall() {
    win_hook::uninstall();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_and_v2_encoded_rows() {
        let legacy = "a\tHeal Player\tFull HP\ns\tVehicles\t\n0\tGod Mode\t\n1\tNever Wanted\tActive";
        let rows = parse_encoded_rows(legacy);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].kind, "a");
        assert_eq!(rows[0].label, "Heal Player");
        assert_eq!(rows[0].detail, "Full HP");
        assert!(!rows[0].marked);
        assert_eq!(rows[1].kind, "s");
        assert_eq!(rows[2].kind, "0");
        assert_eq!(rows[3].kind, "1");
        assert_eq!(rows[3].detail, "Active");

        let v2 = "v\tRun Speed\t1.5x\t1\te\tF6\na\tLocked Feature\t\t0\tx\t";
        let rows2 = parse_encoded_rows(v2);
        assert_eq!(rows2.len(), 2);
        assert_eq!(rows2[0].kind, "v");
        assert_eq!(rows2[0].detail, "1.5x");
        assert!(rows2[0].marked);
        assert_eq!(rows2[0].status, 'e');
        assert_eq!(rows2[0].key, "F6");
        assert_eq!(rows2[1].status, 'x');
    }

    #[test]
    fn mirrored_menu_serializes_clean_json() {
        let menu = MirroredMenu {
            module: "viper-trainer".into(),
            mod_title: "Pro Trainer".into(),
            title: "PLAYER".into(),
            path: "HOME > PLAYER".into(),
            search: Some("god".into()),
            counter: "2/10".into(),
            highlighted: 1,
            description: "Invincible across hits".into(),
            hints: "D-Pad Move · A Select · B Back".into(),
            rows: parse_encoded_rows("a\tHeal\t\n1\tGod Mode\tON\t1\t \tF5"),
        };
        let json = menu.to_json();
        assert!(json.contains("\"type\":\"mirror_state\""));
        assert!(json.contains("\"module\":\"viper-trainer\""));
        assert!(json.contains("\"path\":\"HOME > PLAYER\""));
        assert!(json.contains("\"search\":\"god\""));
        assert!(json.contains("\"highlighted\":1"));
        assert!(json.contains("\"label\":\"God Mode\""));
        assert!(json.contains("\"key\":\"F5\""));
    }

    #[test]
    fn watchdog_times_out_unanswered_arm_and_clears_orphaned_active() {
        begin_session("mod-test", "Test Mod", 1000);
        assert_eq!(state(), MirrorState::Armed);
        assert!(tick_watchdog(2000, false, true).is_none());
        let note = tick_watchdog(4000, false, true);
        assert!(note.is_some());
        assert_eq!(state(), MirrorState::Idle);

        // Simulate Active session whose target mod closed without invoking root.viper_hide.
        begin_session("mod-test", "Test Mod", 5000);
        MIRROR_STATE.store(MirrorState::Active as u8, Ordering::Release);
        assert!(tick_watchdog(5100, true, true).is_none());
        assert!(tick_watchdog(5200, false, true).is_none()); // grace starts
        assert_eq!(state(), MirrorState::Active);
        assert!(tick_watchdog(6200, false, true).is_none()); // grace elapsed -> Idle
        assert_eq!(state(), MirrorState::Idle);
    }
}
