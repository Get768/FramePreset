//! Narrow raw Win32 declarations. Layouts follow the Windows SDK, x64 only.
#![allow(clippy::upper_case_acronyms)]
use std::ffi::c_void;

pub type Handle = *mut c_void;
pub type HWND = Handle;
pub type HDC = Handle;
pub type Font = Handle;
pub type Proc = unsafe extern "system" fn(HWND, u32, usize, isize) -> isize;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RECT { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT { pub x: i32, pub y: i32 }
#[repr(C)]
pub struct MSG {
    pub hwnd: HWND, pub message: u32, pub wparam: usize, pub lparam: isize,
    pub time: u32, pub pt: POINT, pub private: u32,
}
#[repr(C)]
pub struct WNDCLASS {
    pub style: u32, pub callback: Option<Proc>, pub cls_extra: i32, pub wnd_extra: i32,
    pub instance: Handle, pub icon: Handle, pub cursor: Handle, pub background: Handle,
    pub menu: *const u16, pub name: *const u16,
}
#[repr(C)]
pub struct PAINT {
    pub dc: HDC, pub erase: i32, pub rect: RECT, pub restore: i32, pub update: i32,
    pub reserved: [u8;32],
}
#[repr(C)]
pub struct DRAWITEM {
    pub kind: u32, pub control: u32, pub item: u32, pub action: u32, pub state: u32,
    pub hwnd: HWND, pub dc: HDC, pub rect: RECT, pub data: usize,
}
#[repr(C)]
#[derive(Default)]
pub struct FILETIME { pub low: u32, pub high: u32 }
impl FILETIME { pub fn ticks(&self) -> u64 { (u64::from(self.high) << 32) | u64::from(self.low) } }
#[repr(C)]
pub struct MEM {
    pub size: u32, pub load: u32, pub physical_total: u64, pub physical_avail: u64,
    pub page_total: u64, pub page_avail: u64, pub virtual_total: u64, pub virtual_avail: u64,
    pub virtual_ext: u64,
}
#[repr(C)]
pub struct MONITOR { pub size: u32, pub bounds: RECT, pub work: RECT, pub flags: u32 }

#[link(name = "user32")]
extern "system" {
    pub fn DefWindowProcW(w: HWND, msg: u32, a: usize, b: isize) -> isize;
    pub fn RegisterClassW(class: *const WNDCLASS) -> u16;
    pub fn CreateWindowExW(ex: u32, class: *const u16, label: *const u16, style: u32,
        x: i32, y: i32, width: i32, height: i32,
        parent: HWND, menu: Handle, instance: Handle, parameter: Handle) -> HWND;
    pub fn ShowWindow(w: HWND, command: i32) -> i32;
    pub fn DestroyWindow(w: HWND) -> i32;
    pub fn UpdateWindow(w: HWND) -> i32;
    pub fn GetMessageW(message: *mut MSG, window: HWND, low: u32, high: u32) -> i32;
    pub fn TranslateMessage(message: *const MSG) -> i32;
    pub fn DispatchMessageW(message: *const MSG) -> isize;
    pub fn IsDialogMessageW(w: HWND, message: *mut MSG) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn PostMessageW(w: HWND, msg: u32, a: usize, b: isize) -> i32;
    pub fn SetTimer(w: HWND, id: usize, interval: u32, callback: Handle) -> usize;
    pub fn KillTimer(w: HWND, id: usize) -> i32;
    pub fn InvalidateRect(w: HWND, rect: *const RECT, erase: i32) -> i32;
    pub fn BeginPaint(w: HWND, paint: *mut PAINT) -> HDC;
    pub fn EndPaint(w: HWND, paint: *const PAINT) -> i32;
    pub fn FillRect(dc: HDC, rect: *const RECT, brush: Handle) -> i32;
    pub fn DrawTextW(dc: HDC, text: *mut u16, count: i32, rect: *mut RECT, flags: u32) -> i32;
    pub fn GetClientRect(w: HWND, rect: *mut RECT) -> i32;
    pub fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    pub fn SetWindowTextW(w: HWND, label: *const u16) -> i32;
    pub fn GetWindowTextW(w: HWND, label: *mut u16, max:i32)->i32;
    pub fn SendMessageW(w: HWND, msg: u32, a: usize, b: isize) -> isize;
    pub fn GetDpiForWindow(w: HWND) -> u32;
    pub fn GetDpiForSystem() -> u32;
    pub fn SetProcessDPIAware() -> i32;
    pub fn IsIconic(w: HWND) -> i32;
    pub fn IsWindow(w: HWND) -> i32;
    pub fn IsWindowVisible(w: HWND) -> i32;
    pub fn EnableWindow(w: HWND, enable:i32)->i32;
    pub fn GetForegroundWindow() -> HWND;
    pub fn AllowSetForegroundWindow(pid:u32)->i32;
    pub fn GetShellWindow() -> HWND;
    pub fn GetDesktopWindow() -> HWND;
    pub fn GetClassNameW(w: HWND, name: *mut u16, capacity: i32) -> i32;
    pub fn GetWindowThreadProcessId(w: HWND, pid: *mut u32) -> u32;
    pub fn MonitorFromWindow(w: HWND, flags: u32) -> Handle;
    pub fn GetMonitorInfoW(m: Handle, data: *mut MONITOR) -> i32;
    pub fn SetLayeredWindowAttributes(w: HWND, key: u32, alpha: u8, flags: u32) -> i32;
    pub fn SetWindowPos(w: HWND, insert_after: HWND, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    pub fn GetWindowLongPtrW(w: HWND, index: i32) -> isize;
    pub fn SystemParametersInfoW(action: u32, param: u32, data: Handle, flags: u32) -> i32;
    pub fn MessageBoxW(w: HWND, message: *const u16, title: *const u16, kind: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Handle;
    pub fn GetUserPreferredUILanguages(flags:u32,count:*mut u32,buffer:*mut u16,size:*mut u32)->i32;
    pub fn GlobalMemoryStatusEx(status: *mut MEM) -> i32;
    pub fn GetSystemTimes(idle: *mut FILETIME, kernel: *mut FILETIME, user: *mut FILETIME) -> i32;
    pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    pub fn CloseHandle(h: Handle) -> i32;
    pub fn QueryFullProcessImageNameW(h: Handle, flags: u32, text: *mut u16, count: *mut u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateSolidBrush(color: u32) -> Handle;
    pub fn CreatePen(style: i32,width: i32,color: u32) -> Handle;
    pub fn GetStockObject(index: i32) -> Handle;
    pub fn MoveToEx(dc: HDC,x:i32,y:i32,previous:*mut POINT)->i32;
    pub fn LineTo(dc:HDC,x:i32,y:i32)->i32;
    pub fn RoundRect(dc:HDC,l:i32,t:i32,r:i32,b:i32,ew:i32,eh:i32)->i32;
    pub fn DeleteObject(object: Handle) -> i32;
    pub fn SelectObject(dc: HDC, object: Handle) -> Handle;
    pub fn SetBkMode(dc: HDC, mode: i32) -> i32;
    pub fn SetTextColor(dc: HDC, color: u32) -> u32;
    pub fn CreateFontW(height: i32, width: i32, esc: i32, angle: i32, weight: i32,
        italic: u32, underline: u32, strike: u32, charset: u32, output: u32, clip: u32,
        quality: u32, pitch: u32, family: *const u16) -> Font;
}
