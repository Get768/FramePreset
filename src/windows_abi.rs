//! Shared declaration of the Windows calls used by file and profile checks.
use std::ffi::c_void;
use std::mem::{align_of, offset_of, size_of};

// https://learn.microsoft.com/windows/win32/api/fileapi/ns-fileapi-by_handle_file_information
#[repr(C)]
pub(crate) struct FileInfo {
    pub attrs: u32,
    created: [u32; 2],
    accessed: [u32; 2],
    pub written: [u32; 2],
    pub volume: u32,
    pub size_hi: u32,
    pub size_lo: u32,
    pub links: u32,
    pub index_hi: u32,
    pub index_lo: u32,
}
const _: [(); 52] = [(); size_of::<FileInfo>()];
const _: [(); 4] = [(); align_of::<FileInfo>()];
const _: [(); 28] = [(); offset_of!(FileInfo, volume)];
const _: [(); 40] = [(); offset_of!(FileInfo, links)];
const _: [(); 44] = [(); offset_of!(FileInfo, index_hi)];

#[link(name = "kernel32")]
extern "system" {
    pub(crate) fn GetFileInformationByHandle(handle: *mut c_void, output: *mut FileInfo) -> i32;
}

// https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath
#[repr(C)]
pub(crate) struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}
const _: [(); 16] = [(); size_of::<Guid>()];
const _: [(); 8] = [(); offset_of!(Guid, d)];

pub(crate) const LOCAL_APP_DATA: Guid = Guid {
    a: 0xf1b32785,
    b: 0x6fba,
    c: 0x4fcf,
    d: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
};

#[link(name = "shell32")]
extern "system" {
    pub(crate) fn SHGetKnownFolderPath(folder: *const Guid, flags: u32, token: *mut c_void,
                                    path: *mut *mut u16) -> i32;
}
