//! Windows implementation. Keys are swallowed by a WH_KEYBOARD_LL hook that runs on its own thread with a message loop.
use super::Platform;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use unicou_proctor_proto::keys::{self, Mods};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, KBDLLHOOKSTRUCT, MSG,
    SM_CMONITORS, SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL,
};
use windows::core::PWSTR;

static LOCKED: AtomicBool = AtomicBool::new(false);
static HOOK_STARTED: AtomicU32 = AtomicU32::new(0);

pub struct WindowsPlatform;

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
        if keys::should_block(info.vkCode, mods) {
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

    fn lock_keys(&self, on: bool) {
        if on {
            start_hook_thread();
        }
        LOCKED.store(on, Ordering::Relaxed);
    }
}
