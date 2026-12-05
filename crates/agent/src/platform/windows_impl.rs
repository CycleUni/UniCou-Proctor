//! Windows implementation. Keys are swallowed by a WH_KEYBOARD_LL hook that runs on its own thread with a message loop.
use super::Platform;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use unicou_proctor_proto::keys::{self, Mods};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
use windows::Win32::System::Diagnostics::Debug::IsDebuggerPresent;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongW,
    GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, KBDLLHOOKSTRUCT, MSG, SM_CMONITORS, SM_REMOTESESSION, SetWindowsHookExW,
    TranslateMessage, WH_KEYBOARD_LL, WS_EX_TOPMOST,
};
use windows::core::{BOOL, PWSTR};

static LOCKED: AtomicBool = AtomicBool::new(false);
static ALLOW_SWITCH: AtomicBool = AtomicBool::new(false);
static HOOK_STARTED: AtomicU32 = AtomicU32::new(0);

pub struct WindowsPlatform;

/// Shell and system windows that are legitimately top-most; everything else drawing over the exam is reported.
const OVERLAY_IGNORE: &[&str] = &[
    "explorer.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "applicationframehost.exe",
    "dwm.exe",
    "ctfmon.exe",
    "lockapp.exe",
    "sihost.exe",
    "systemsettings.exe",
    "securityhealthsystray.exe",
];

unsafe extern "system" fn collect_topmost(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = unsafe { &mut *(lparam.0 as *mut Vec<String>) };
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
            return BOOL(1);
        }
        let mut r = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() || r.right - r.left < 50 || r.bottom - r.top < 50 {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            return BOOL(1);
        }
        if let Some(path) = exe_of_pid(pid) {
            out.push(path);
        }
    }
    BOOL(1)
}

fn exe_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

// --- OS escape routes -------------------------------------------------------------------------------------------
// Per-user policies (no administrator needed): Task Manager, Lock, Change password, Sign out, Shut down. The previous
// values are saved to a file first, so a crash can be repaired at the next start (`harden_os(false)` is idempotent).
const POLICIES: &[(&str, &str)] = &[
    (r"Software\Microsoft\Windows\CurrentVersion\Policies\System", "DisableTaskMgr"),
    (r"Software\Microsoft\Windows\CurrentVersion\Policies\System", "DisableLockWorkstation"),
    (r"Software\Microsoft\Windows\CurrentVersion\Policies\System", "DisableChangePassword"),
    (r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer", "NoLogoff"),
    (r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer", "NoClose"),
];

fn saved_state_path() -> std::path::PathBuf {
    std::path::Path::new(&std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("UniCou Proctor").join("harden.json")
}

fn harden(on: bool) {
    use winreg::{RegKey, enums::*};
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let path = saved_state_path();
    if on {
        if path.exists() {
            return; // already applied (and the original values are already saved)
        }
        let saved: Vec<Option<u32>> =
            POLICIES.iter().map(|(k, n)| root.open_subkey(k).and_then(|key| key.get_value::<u32, _>(n)).ok()).collect();
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if std::fs::write(&path, serde_json::to_vec(&saved).unwrap_or_default()).is_err() {
            return; // never change settings we could not save
        }
        for (k, n) in POLICIES {
            if let Ok((key, _)) = root.create_subkey(k) {
                let _ = key.set_value(n, &1u32);
            }
        }
    } else if let Ok(bytes) = std::fs::read(&path) {
        let saved: Vec<Option<u32>> = serde_json::from_slice(&bytes).unwrap_or_default();
        for (i, (k, n)) in POLICIES.iter().enumerate() {
            if let Ok(key) = root.open_subkey_with_flags(k, KEY_SET_VALUE) {
                let _ = match saved.get(i).copied().flatten() {
                    Some(v) => key.set_value(n, &v),
                    None => key.delete_value(n),
                };
            }
        }
        let _ = std::fs::remove_file(&path);
    }
}

fn pressed(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    // High bit set = key currently down.
    unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && LOCKED.load(Ordering::Relaxed) {
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // The low-level hook sees Alt as a flag on the event itself (bit 5 of `flags`), which GetAsyncKeyState lags behind.
        let alt = info.flags.0 & 0x20 != 0 || pressed(VK_MENU);
        let mods = Mods { alt, ctrl: pressed(VK_CONTROL), shift: pressed(VK_SHIFT) };
        if keys::should_block(info.vkCode, mods, ALLOW_SWITCH.load(Ordering::Relaxed)) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn start_hook_thread() {
    if HOOK_STARTED.swap(1, Ordering::SeqCst) == 1 {
        return;
    }
    std::thread::spawn(|| unsafe {
        let module = GetModuleHandleW(None).ok();
        let Ok(_hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module.map(|m| m.into()), 0) else {
            HOOK_STARTED.store(0, Ordering::SeqCst);
            return;
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

fn wide_to_string(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

fn read_bios(value: &str) -> String {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS")
        .and_then(|k| k.get_value::<String, _>(value))
        .unwrap_or_default()
}

/// CPUID leaf 0x40000000 vendor string, only when the hypervisor-present bit (leaf 1, ECX bit 31) is set.
fn hypervisor_vendor() -> Option<String> {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        let present = __cpuid(1).ecx >> 31 & 1 == 1;
        if !present {
            return None;
        }
        let r = __cpuid(0x4000_0000);
        let bytes: Vec<u8> = [r.ebx, r.ecx, r.edx].iter().flat_map(|v| v.to_le_bytes()).collect();
        return Some(String::from_utf8_lossy(&bytes).into_owned());
    }
    #[allow(unreachable_code)]
    None
}

impl Platform for WindowsPlatform {
    fn machine_name(&self) -> String {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }

    fn monitor_count(&self) -> u32 {
        unsafe { GetSystemMetrics(SM_CMONITORS) }.max(0) as u32
    }

    fn is_vm(&self) -> bool {
        unicou_proctor_proto::vm::is_vm(hypervisor_vendor().as_deref(), &read_bios("SystemManufacturer"), &read_bios("SystemProductName"))
    }

    fn running_exes(&self) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    out.push(wide_to_string(&entry.szExeFile));
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    fn foreground_exe(&self) -> Option<String> {
        unsafe {
            let hwnd: HWND = GetForegroundWindow();
            if hwnd.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
            let _ = CloseHandle(h);
            ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    fn remote_session(&self) -> bool {
        unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
    }

    fn debugger_attached(&self) -> bool {
        unsafe { IsDebuggerPresent().as_bool() }
    }

    fn clear_clipboard(&self) {
        unsafe {
            if OpenClipboard(None).is_ok() {
                let _ = EmptyClipboard();
                let _ = CloseClipboard();
            }
        }
    }

    fn harden_os(&self, on: bool) {
        harden(on);
    }

    fn overlay_windows(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect_topmost), LPARAM(&mut found as *mut Vec<String> as isize));
        }
        let mut names: Vec<String> =
            found.iter().map(|p| unicou_proctor_proto::preflight::exe_name(p)).filter(|n| !OVERLAY_IGNORE.contains(&n.as_str())).collect();
        names.sort();
        names.dedup();
        names
    }

    fn set_switch_allowed(&self, allowed: bool) {
        ALLOW_SWITCH.store(allowed, Ordering::Relaxed);
    }

    fn lock_keys(&self, on: bool) {
        if on {
            start_hook_thread();
        }
        LOCKED.store(on, Ordering::Relaxed);
    }
}

/// A P-256 signing key made by the TPM-backed "Microsoft Platform Crypto Provider". It is created without a name, so it
/// is never stored: the TPM holds it until the handle is freed (when the process ends), and it cannot be exported.
/// `None` when there is no usable TPM (the caller then uses a software key). Not yet run on real hardware.
struct TpmKey(windows::Win32::Security::Cryptography::NCRYPT_KEY_HANDLE, String);

// The handle is an opaque id owned by this struct and only used through `&self` calls into the provider.
unsafe impl Send for TpmKey {}
unsafe impl Sync for TpmKey {}

impl crate::devkey::DeviceKey for TpmKey {
    fn info(&self) -> unicou_proctor_proto::attest::DeviceKeyInfo {
        use unicou_proctor_proto::attest::{Alg, DeviceKeyInfo, Storage};
        DeviceKeyInfo { alg: Alg::EcdsaP256, public: self.1.clone(), storage: Storage::Tpm }
    }
    fn sign(&self, msg: &[u8]) -> Option<String> {
        use base64::{Engine, engine::general_purpose::STANDARD as B64};
        use sha2::{Digest, Sha256};
        use windows::Win32::Security::Cryptography::{NCRYPT_FLAGS, NCryptSignHash};
        let hash = Sha256::digest(msg);
        let mut sig = [0u8; 64];
        let mut n = 0u32;
        // SAFETY: the buffers outlive the call; the handle is valid until `drop`.
        unsafe { NCryptSignHash(self.0, None, &hash, Some(&mut sig), &mut n, NCRYPT_FLAGS(0)) }.ok()?;
        (n == 64).then(|| B64.encode(sig))
    }
}

impl Drop for TpmKey {
    fn drop(&mut self) {
        // SAFETY: freeing the handle this struct owns, once.
        let _ = unsafe {
            windows::Win32::Security::Cryptography::NCryptFreeObject(windows::Win32::Security::Cryptography::NCRYPT_HANDLE(self.0.0))
        };
    }
}

pub fn tpm_key() -> Option<Box<dyn crate::devkey::DeviceKey>> {
    use base64::{Engine, engine::general_purpose::STANDARD as B64};
    use windows::Win32::Security::Cryptography::*;
    use windows::core::PCWSTR;
    // SAFETY: plain CNG calls with local out-parameters; every handle is checked and released on failure.
    unsafe {
        let mut prov = NCRYPT_PROV_HANDLE::default();
        NCryptOpenStorageProvider(&mut prov, MS_PLATFORM_CRYPTO_PROVIDER, 0).ok()?;
        let mut key = NCRYPT_KEY_HANDLE::default();
        let made = NCryptCreatePersistedKey(prov, &mut key, BCRYPT_ECDSA_P256_ALGORITHM, PCWSTR::null(), CERT_KEY_SPEC(0), NCRYPT_FLAGS(0))
            .and_then(|_| NCryptFinalizeKey(key, NCRYPT_FLAGS(0)));
        let _ = NCryptFreeObject(NCRYPT_HANDLE(prov.0));
        made.ok()?;
        let mut blob = [0u8; 72]; // BCRYPT_ECCKEY_BLOB (magic, length) + X + Y for P-256
        let mut n = 0u32;
        let exported = NCryptExportKey(key, None, BCRYPT_ECCPUBLIC_BLOB, None, Some(&mut blob), &mut n, NCRYPT_FLAGS(0));
        if exported.is_err() || n != 72 {
            let _ = NCryptFreeObject(NCRYPT_HANDLE(key.0));
            return None;
        }
        Some(Box::new(TpmKey(key, B64.encode(&blob[8..]))))
    }
}
