//! Native CSV intake and explicit, no-overwrite text export.
use super::{ffi::{Handle,HWND,FILETIME,CloseHandle},utf16};
use crate::{csv_model::{local_csv_parts,local_summary_parts}, frame_analysis::{self,Snapshot}};
use std::{fs,io::{self,Read,Write},mem::{offset_of,size_of,zeroed},path::PathBuf,ptr::null_mut,
          sync::atomic::{AtomicU64,Ordering},time::{SystemTime,UNIX_EPOCH}};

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
    fn GetSaveFileNameW(dialog:*mut OpenDialog)->i32;
    fn CommDlgExtendedError()->u32;
}

#[link(name="kernel32")]
extern "system" {
    fn GetDriveTypeW(root:*const u16)->u32;
    fn CreateFileW(path:*const u16,access:u32,share:u32,security:Handle,disposition:u32,flags:u32,template:Handle)->Handle;
    fn GetFileType(file:Handle)->u32;
    fn GetFileInformationByHandle(file:Handle,info:*mut FileInfo)->i32;
    fn ReadFile(file:Handle,buffer:Handle,len:u32,used:*mut u32,overlapped:Handle)->i32;
    fn WriteFile(file:Handle,buf:*const std::ffi::c_void,size:u32,written:*mut u32,overlapped:Handle)->i32;
    fn FlushFileBuffers(file:Handle)->i32;
    fn SetFileInformationByHandle(file:Handle,class:u32,info:*const std::ffi::c_void,size:u32)->i32;
}

pub enum LoadError { Location, Unreadable, TooLarge, Parser(frame_analysis::Error) }

pub unsafe fn pick(w:HWND,title:&str)->Result<Option<String>,LoadError> {
    pick_filtered(w,title,"PresentMon CSV (*.csv)\0*.csv\0")
}

pub(super) unsafe fn pick_game(w:HWND,title:&str)->Result<Option<String>,LoadError> {
    pick_filtered(w,title,"Windows EXE (*.exe)\0*.exe\0")
}

unsafe fn pick_filtered(w:HWND,title:&str,filter:&str)->Result<Option<String>,LoadError> {
    let mut buffer=[0u16;4096];
    let filter=utf16(filter);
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

fn open_recording(path:&str)->Result<(Owned,FileInfo),LoadError> {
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
    Ok((reader,info))
}

pub fn load(path:&str,pid:Option<u32>)->Result<Snapshot,LoadError> {
    let (reader,_)=open_recording(path)?;
    frame_analysis::analyze_csv(reader,pid).map_err(LoadError::Parser)
}

#[derive(Clone,Copy)]
pub(super) enum Compared {
    Open(usize), Trace(Option<usize>,frame_analysis::compare::Reject), SameFile, Worker,
}

pub(super) fn compare_recordings(before:&str,after:&str)->Result<frame_analysis::compare::Matched,Compared>{
    use frame_analysis::compare;
    // Open both existing inputs read-only and deny writes and renames while
    // parsing. The file identity test catches aliases/hard links as well.
    let (b,b_info)=open_recording(before).map_err(|_|Compared::Open(0))?;
    let (a,a_info)=open_recording(after).map_err(|_|Compared::Open(1))?;
    let file_id=|i:FileInfo|(i.volume,i.index_hi,i.index_lo);
    if file_id(b_info)==file_id(a_info){return Err(Compared::SameFile);}
    let b=compare::analyze(b).map_err(|e|Compared::Trace(Some(0),e))?;
    let a=compare::analyze(a).map_err(|e|Compared::Trace(Some(1),e))?;
    compare::pair(b,a).map_err(|e|Compared::Trace(None,e))
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum SaveError { Location, Exists, Unwritable }

pub(super) unsafe fn pick_summary(w:HWND,title:&str,description:&str)->Result<Option<String>,SaveError> {
    let mut buffer=[0u16;2048];
    let suggested=utf16("FramePreset summary.txt");
    buffer[..suggested.len()].copy_from_slice(&suggested);
    let filter=utf16(&format!("{description} (*.txt)\0*.txt\0"));
    let caption=utf16(title);
    let txt=utf16("txt");
    let mut dialog:OpenDialog=zeroed();
    dialog.size=size_of::<OpenDialog>() as u32;
    dialog.owner=w;
    dialog.filter=filter.as_ptr();
    dialog.filter_index=1;
    dialog.file=buffer.as_mut_ptr();
    dialog.file_max=buffer.len() as u32;
    dialog.title=caption.as_ptr();
    dialog.default_ext=txt.as_ptr();
    // Explorer, path must exist, no cwd/recent change or link dereference.
    // OFN_NOTESTFILECREATE: the dialog itself must not create a file.
    // Do not request a Windows overwrite prompt: replacement is never allowed.
    dialog.flags=0x0008_0000|0x0000_0800|0x0000_0008|0x0200_0000|0x0010_0000|0x0001_0000;
    if GetSaveFileNameW(&mut dialog)==0 {
        return if CommDlgExtendedError()==0 {Ok(None)}else{Err(SaveError::Unwritable)};
    }
    let end=buffer.iter().position(|v|*v==0).ok_or(SaveError::Location)?;
    String::from_utf16(&buffer[..end]).map(Some).map_err(|_|SaveError::Location)
}

#[repr(C)]
struct NewName { replace:u32, root:Handle, name_bytes:u32, name:[u16;2048] }
const _: [();20]=[();offset_of!(NewName,name)];
static NEXT_NAME:AtomicU64=AtomicU64::new(0);

fn unique_tail()->String {
    let ns=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!("{:x}-{ns:x}-{:x}",std::process::id(),NEXT_NAME.fetch_add(1,Ordering::Relaxed))
}

fn destination(path:&str)->Result<(String,Vec<Owned>),SaveError> {
    let (drive,items)=local_summary_parts(path).ok_or(SaveError::Location)?;
    // Fixed local drive only. Pin every ancestor, including the drive root,
    // with an existing non-reparse handle that doesn't share writes/deletion.
    if unsafe{GetDriveTypeW(utf16(drive).as_ptr())}!=3{return Err(SaveError::Location);}
    let (_,folders)=items.split_last().ok_or(SaveError::Location)?;
    let mut name=drive.to_owned();
    let mut dirs=Vec::with_capacity(folders.len()+1);
    dirs.push(Owned::open(&name,true).map_err(|_|SaveError::Location)?.0);
    for folder in folders {
        name.push_str(folder);
        dirs.push(Owned::open(&name,true).map_err(|_|SaveError::Location)?.0);
        name.push('\\');
    }
    Ok((name,dirs))
}

struct Staged { file:Owned, published:bool }
impl Drop for Staged {
    fn drop(&mut self){
        if !self.published {
            // Delete only the handle that this call created, never an old path.
            let remove=1_i32;
            unsafe{SetFileInformationByHandle(self.file.0,4,(&remove as *const i32).cast(),size_of::<i32>() as u32);}
        }
    }
}

pub(super) fn save_summary(path:&str,bytes:&[u8])->Result<(),SaveError> {
    if bytes.is_empty() || bytes.len()>2048{return Err(SaveError::Unwritable);}
    let (parent,_pins)=destination(path)?;
    let scratch=utf16(&format!("{parent}.framepreset-summary-{}.tmp",unique_tail()));
    let mut rename=NewName{replace:0,root:null_mut(),name_bytes:0,name:[0;2048]};
    let path=path.encode_utf16().collect::<Vec<_>>();
    rename.name[..path.len()].copy_from_slice(&path);
    rename.name_bytes=(path.len()*2) as u32;
    let used=offset_of!(NewName,name) as u32+rename.name_bytes;
    unsafe {
        // GENERIC_WRITE | DELETE, CREATE_NEW, no sharing, OPEN_REPARSE_POINT.
        let h=CreateFileW(scratch.as_ptr(),0x4001_0000,0,null_mut(),1,0x0020_0080,null_mut());
        if h.is_null() || h as isize == -1{return Err(SaveError::Unwritable);}
        let mut stage=Staged{file:Owned(h),published:false};
        let mut written=0u32;
        // The small file is written and flushed before its final name appears.
        if GetFileType(h)!=1 || WriteFile(h,bytes.as_ptr().cast(),bytes.len() as u32,&mut written,null_mut())==0
            || written as usize!=bytes.len() || FlushFileBuffers(h)==0 {
            return Err(SaveError::Unwritable);
        }
        // FileRenameInfo with ReplaceIfExists=FALSE. This operation, not a
        // preflight exists check, refuses to overwrite a name created meanwhile.
        if SetFileInformationByHandle(h,3,(&rename as *const NewName).cast(),used)==0 {
            return Err(match io::Error::last_os_error().raw_os_error(){
                Some(80|183)=>SaveError::Exists,_=>SaveError::Unwritable,
            });
        }
        stage.published=true;
    }
    Ok(())
}

pub(super) const FIXTURE_CSV:&[u8]=include_bytes!("../../examples/synthetic-frames.csv");
const INPUT:&str="Synthetic frames.csv";
const OUTPUT:&str="Сводка FramePreset.txt";
const EXISTING:&str="Existing summary.txt";
const KEEP:&[u8]=b"Keep the existing summary exactly.\r\n";

/// An isolated packaged-GUI fixture. The app supplies all data and never
/// accepts a caller-selected test destination or uses its normal profile.
pub(super) struct SummaryFixture { path:PathBuf, pins:Vec<Owned>, created:[bool;3], pub choice:u8 }
impl SummaryFixture {
    pub fn new()->Result<Self,SaveError>{
        let path=std::env::temp_dir().join(format!("FramePreset-summary-test-{}",unique_tail()));
        let probe=path.join(OUTPUT);
        let probe=probe.to_str().ok_or(SaveError::Location)?;
        let (_,parents)=destination(path.with_extension("txt").to_str().ok_or(SaveError::Location)?)?;
        // Directory creation is exclusive. Never adopt an existing directory or
        // access children if the newly created directory cannot then be pinned.
        fs::create_dir(&path).map_err(|_|SaveError::Unwritable)?;
        let (_,pins)=destination(probe)?;
        drop(parents);
        let mut fixture=Self{path,pins,created:[false;3],choice:0};
        for (i,(name,bytes)) in [(INPUT,FIXTURE_CSV),(EXISTING,KEEP)].into_iter().enumerate(){
            let mut file=fs::OpenOptions::new().create_new(true).write(true).open(fixture.path.join(name))
                .map_err(|_|SaveError::Unwritable)?;
            fixture.created[i]=true;
            file.write_all(bytes).map_err(|_|SaveError::Unwritable)?;
        }
        Ok(fixture)
    }
    pub fn input(&self)->Option<String>{self.path.join(INPUT).to_str().map(str::to_owned)}
    pub fn selected(&self)->Option<String>{
        let name=match self.choice {1=>OUTPUT,2=>EXISTING,_=>return None};
        self.path.join(name).to_str().map(str::to_owned)
    }
    pub fn note_export(&mut self){if self.choice==1 {self.created[2]=true;}}
    pub fn check(&self,expected:Option<&str>)->bool{
        let read=|name|fs::read(self.path.join(name)).ok();
        let wanted=match expected {Some(report)=>read(OUTPUT).as_deref()==Some(report.as_bytes()),
            None=>!self.path.join(OUTPUT).exists()};
        wanted && read(INPUT).as_deref()==Some(FIXTURE_CSV) && read(EXISTING).as_deref()==Some(KEEP)
            && fs::read_dir(&self.path).is_ok_and(|items| {
                let allowed=[INPUT,EXISTING,OUTPUT];
                let mut count=0usize;
                for item in items{
                    let Ok(item)=item else{return false;};
                    if !item.file_name().to_str().is_some_and(|name|allowed.contains(&name)){return false;}
                    count+=1;
                }
                count==if expected.is_some(){3}else{2}
            })
    }
}
impl Drop for SummaryFixture {
    fn drop(&mut self){
        // Only fixed fixture names in this newly created isolated directory.
        for (name,created) in [INPUT,EXISTING,OUTPUT].into_iter().zip(self.created){
            if created {let _=fs::remove_file(self.path.join(name));}
        }
        self.pins.clear();
        let _=fs::remove_dir(&self.path);
    }
}
