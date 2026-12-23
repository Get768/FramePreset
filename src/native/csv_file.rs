//! Native picker and local read-only file intake. No elevated access, hyperlinks or execution.
use super::{ffi::{Handle,HWND,FILETIME,CloseHandle},utf16};
use crate::{csv_model::local_csv_parts, frame_analysis::{self,Snapshot}};
use std::{io::{self,Read},mem::{size_of,zeroed},ptr::{null,null_mut}};

#[repr(C)]
struct OpenDialog {
    size:u32, owner:HWND, instance:Handle, filter:*const u16, custom:*mut u16,
    custom_max:u32, filter_index:u32, file:*mut u16, file_max:u32,
    file_title:*mut u16, file_title_max:u32, initial:*const u16, title:*const u16,
    flags:u32, file_offset:u16, extension_offset:u16, default_ext:*const u16, data:isize,
    hook:Handle, name:*const u16, reserved:Handle, reserved_flags:u32, ex_flags:u32,
}
#[repr(C)]
struct FileInfo {
    attrs:u32, created:FILETIME, accessed:FILETIME, written:FILETIME, volume:u32,
    size_hi:u32,size_lo:u32,links:u32,index_hi:u32,index_lo:u32,
}
const _: [();152]=[();size_of::<OpenDialog>()];
const _: [();52]=[();size_of::<FileInfo>()];

#[link(name="comdlg32")]
extern "system" {
    fn GetOpenFileNameW(dialog:*mut OpenDialog)->i32;
    fn CommDlgExtendedError()->u32;
}

#[link(name="kernel32")]
extern "system" {
    fn GetDriveTypeW(root:*const u16)->u32;
    fn CreateFileW(path:*const u16,access:u32,share:u32,security:Handle,disposition:u32,flags:u32,template:Handle)->Handle;
    fn GetFileType(file:Handle)->u32;
    fn GetFileInformationByHandle(file:Handle,info:*mut FileInfo)->i32;
    fn ReadFile(file:Handle,buffer:Handle,len:u32,used:*mut u32,overlapped:Handle)->i32;
}

pub enum LoadError { Location, Unreadable, TooLarge, Parser(frame_analysis::Error) }

pub unsafe fn pick(w:HWND,title:&str)->Result<Option<String>,LoadError> {
    let mut buffer=[0u16;4096];
    let filter=utf16("PresentMon CSV (*.csv)\0*.csv\0");
    let caption=utf16(title);
    let mut config:OpenDialog=zeroed();
    config.size=size_of::<OpenDialog>() as u32;
    config.owner=w;
    config.file=buffer.as_mut_ptr();
    config.file_max=buffer.len() as u32;
    config.filter=filter.as_ptr();
    config.filter_index=1;
    config.title=caption.as_ptr();
    // Existing file, normal explorer dialogs, no cwd or recent-document mutation,
    // don't follow a selected shortcut implicitly.
    config.flags=0x0008_0000|0x0000_1000|0x0000_0800|0x0000_0008|0x0200_0000|0x0010_0000;
    if GetOpenFileNameW(&mut config)==0 {
        return if CommDlgExtendedError()==0 {Ok(None)}else{Err(LoadError::Unreadable)};
    }
    let end=buffer.iter().position(|v|*v==0).ok_or(LoadError::Location)?;
    String::from_utf16(&buffer[..end]).map(Some).map_err(|_|LoadError::Location)
}

struct Owned(Handle);
impl Drop for Owned {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}
impl Owned {
    fn open(path:&str,directory:bool)->Result<(Self,FileInfo),LoadError> {
        unsafe {
            let path=utf16(path);
            let flags=0x0020_0000 | if directory { 0x0200_0000 } else { 0x0800_0000 };
            // Open the existing node, not its reparse target. Do not share writes
            // or delete/rename while validating/opening the leaf.
            let handle=CreateFileW(path.as_ptr(),if directory {0x80}else{0x8000_0000},1,
                                  null_mut(),3,flags,null_mut());
            if handle.is_null() || handle as isize == -1 { return Err(LoadError::Unreadable); }
            let h=Self(handle);
            let mut info:FileInfo=zeroed();
            if GetFileType(h.0)!=1 || GetFileInformationByHandle(h.0,&mut info)==0 {
                return Err(LoadError::Location);
            }
            if info.attrs&0x400!=0 || (!directory && info.attrs&0x1000!=0)
                || (info.attrs&0x10!=0)!=directory {return Err(LoadError::Location);}
            Ok((h,info))
        }
    }
}
impl Read for Owned {
    fn read(&mut self,buf:&mut[u8])->io::Result<usize> {
        if buf.is_empty(){ return Ok(0); }
        let mut used=0;
        let got=unsafe {ReadFile(self.0,buf.as_mut_ptr().cast(),buf.len().min(u32::MAX as usize) as u32,&mut used,null_mut())};
        if got==0 {Err(io::Error::last_os_error())}else{Ok(used as usize)}
    }
}

pub fn load(path:&str,pid:Option<u32>)->Result<Snapshot,LoadError> {
    let (drive,components)=local_csv_parts(path).ok_or(LoadError::Location)?;
    if !matches!(unsafe {GetDriveTypeW(utf16(drive).as_ptr())},2|3|6) {return Err(LoadError::Location);}
    let (leaf,parents)=components.split_last().ok_or(LoadError::Location)?;
    let mut absolute=drive.to_owned();
    let mut pinned=Vec::with_capacity(parents.len());
    for name in parents {
        absolute.push_str(name);
        let (handle,_)=Owned::open(&absolute,true)?;
        pinned.push(handle);
        absolute.push('\\');
    }
    absolute.push_str(leaf);
    let (reader,info)=Owned::open(&absolute,false)?;
    // Once checked, the open file handle remains bound even if its parent is renamed.
    drop(pinned);
    let bytes=(u64::from(info.size_hi)<<32)|u64::from(info.size_lo);
    if bytes>frame_analysis::MAX_CSV_BYTES as u64 {return Err(LoadError::TooLarge);}
    frame_analysis::analyze_csv(reader,pid).map_err(LoadError::Parser)
}
