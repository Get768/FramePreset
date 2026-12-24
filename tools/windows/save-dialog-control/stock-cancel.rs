//! Independent, no-write GetSaveFileNameW control for the hosted test lane.
//! Does not link, import, or call any FramePreset module.
#[cfg(all(windows, target_pointer_width = "64"))]
mod windows {
    use std::{env, ffi::c_void, mem::{offset_of, size_of, zeroed}, path::PathBuf, ptr::null_mut};
    type Handle = *mut c_void;
    type Hook = unsafe extern "system" fn(Handle, u32, usize, isize) -> usize;
    #[repr(C)]
    struct Dialog {
        size: u32, owner: Handle, instance: Handle, filter: *const u16,
        custom_filter: *mut u16, max_custom: u32, filter_index: u32,
        file: *mut u16, file_max: u32, file_title: *mut u16, title_max: u32,
        initial: *const u16, title: *const u16, flags: u32, offset: u16,
        extension_offset: u16, default_ext: *const u16, data: isize,
        hook: Option<Hook>, template: *const u16, reserved: Handle,
        reserved_word: u32, extended_flags: u32,
    }
    const _: [(); 152] = [(); size_of::<Dialog>()];
    const _: [(); 96] = [(); offset_of!(Dialog, flags)];
    const _: [(); 120] = [(); offset_of!(Dialog, hook)];
    #[repr(C)]
    struct Header { sender: Handle, id: usize, code: u32 }
    #[repr(C)]
    struct Notice { header: Header, dialog: *const Dialog, file: *const u16 }
    const _: [(); 24] = [(); offset_of!(Notice, dialog)];
    const _: [(); 40] = [(); size_of::<Notice>()];
    #[link(name = "comdlg32")]
    extern "system" {
        fn GetSaveFileNameW(dialog: *mut Dialog) -> i32;
        fn CommDlgExtendedError() -> u32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetParent(child: Handle) -> Handle;
        fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
        fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    }
    #[derive(Default)]
    struct Proof { init: bool, cancel_queued: bool }
    unsafe extern "system" fn cancel_owned(child: Handle, msg: u32, _: usize, arg: isize) -> usize {
        if msg != 0x004e || arg == 0 { return 0; } // WM_NOTIFY
        if (*(arg as *const Header)).code as i32 != -601 { return 0; } // CDN_INITDONE
        let event = &*(arg as *const Notice);
        let win = GetParent(child);
        let mut pid = 0u32;
        if event.dialog.is_null() || win.is_null()
            || GetWindowThreadProcessId(win, &mut pid) == 0 || pid != std::process::id() { return 0; }
        if let Some(proof) = ((*event.dialog).data as *mut Proof).as_mut() {
            proof.init = true;
            proof.cancel_queued = PostMessageW(win, 0x0111, 2, 0) != 0; // WM_COMMAND, IDCANCEL
        }
        0
    }
    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
    fn valid_fixture() -> Option<(Vec<u16>, PathBuf)> {
        let cwd = env::current_dir().ok()?;
        let temp = env::temp_dir();
        let tmp = PathBuf::from(env::var_os("TMP")?);
        let temp_variable = PathBuf::from(env::var_os("TEMP")?);
        let profile = PathBuf::from(env::var_os("LOCALAPPDATA")?);
        if temp != cwd.join("Temp") || temp != tmp || temp != temp_variable
            || profile != cwd.join("LocalAppData") { return None; }
        Some((wide(temp.to_str()?), cwd))
    }
    pub fn run() -> u8 {
        if env::var("GITHUB_ACTIONS").ok().as_deref() != Some("true")
            || env::var("RUNNER_ENVIRONMENT").ok().as_deref() != Some("github-hosted")
            || env::var("GITHUB_REF").ok().as_deref() != Some("refs/heads/rust-save-dialog-fixture") { return 2; }
        let Some((initial, cwd)) = valid_fixture() else { return 2; };
        let args: Vec<_> = env::args_os().skip(1).collect();
        if args.len() != 1 { return 2; }
        if args[0] == "--no-dialog" {
            println!("CONTROL_NO_DIALOG");
            return 0;
        }
        if args[0] != "--cancel" { return 2; }
        let mut output = [0u16; 2048];
        let suggested = wide("FramePreset summary.txt");
        output[..suggested.len()].copy_from_slice(&suggested);
        let filter = wide("Text files (*.txt)\0*.txt\0");
        let caption = wide("FramePreset Save Dialog Check");
        let extension = wide("txt");
        let mut proof = Proof::default();
        let mut dialog: Dialog = unsafe { zeroed() };
        dialog.size = size_of::<Dialog>() as u32;
        dialog.owner = null_mut();
        dialog.filter = filter.as_ptr();
        dialog.filter_index = 1;
        dialog.file = output.as_mut_ptr();
        dialog.file_max = output.len() as u32;
        dialog.initial = initial.as_ptr();
        dialog.title = caption.as_ptr();
        dialog.default_ext = extension.as_ptr();
        // Same option words as the pinned production Cancel test, including the test hook.
        dialog.flags = 0x0008_0000 | 0x0000_0800 | 0x0000_0008 | 0x0200_0000
            | 0x0010_0000 | 0x0001_0000 | 0x20;
        dialog.data = (&mut proof as *mut Proof) as isize;
        dialog.hook = Some(cancel_owned);
        let selected = unsafe { GetSaveFileNameW(&mut dialog) };
        let error = if selected == 0 { unsafe { CommDlgExtendedError() } } else { u32::MAX };
        if env::current_dir().ok().as_ref() != Some(&cwd) && env::set_current_dir(&cwd).is_err() { return 3; }
        if selected != 0 || error != 0 || !proof.init || !proof.cancel_queued { return 3; }
        println!("CONTROL_NATIVE_INIT_AND_CANCEL");
        0
    }
}
fn main() -> std::process::ExitCode {
    #[cfg(all(windows, target_pointer_width = "64"))]
    return std::process::ExitCode::from(windows::run());
    #[cfg(not(all(windows, target_pointer_width = "64")))]
    std::process::ExitCode::from(77)
}
