//! Narrow Windows preference store. Production location cannot be overridden.
use crate::prefs_model::{self,MAX_BYTES,DecodeError};
use super::ffi::{Handle,FILETIME,CloseHandle};
use std::{ffi::{c_void,OsString},io,mem::{size_of,offset_of,zeroed},os::windows::ffi::{OsStrExt,OsStringExt},
          path::{Component,Path,PathBuf,Prefix},ptr::{null,null_mut},
          sync::atomic::{AtomicU64,Ordering},time::{SystemTime,UNIX_EPOCH}};

const NAME:&str="preferences-v1.txt";
const LOCK:&str="preferences.lock";
const DIRECTORY:u32=0x10;
const REPARSE:u32=0x400;
const SHARE_READ:u32=1;
const SHARE_WRITE:u32=2;
const SHARE_DELETE:u32=4;
const OPEN_REPARSE:u32=0x0020_0000;
const DIR_FLAG:u32=0x0200_0000;
const FILE_READ_ATTRIBUTES:u32=0x80;
const GENERIC_READ:u32=0x8000_0000;
const GENERIC_WRITE:u32=0x4000_0000;
const DELETE:u32=0x0001_0000;
const OPEN_EXISTING:u32=3;
const CREATE_NEW:u32=1;
const OPEN_ALWAYS:u32=4;
static NEXT:AtomicU64=AtomicU64::new(0);

#[repr(C)]
struct FileInfo{
    attrs:u32,created:FILETIME,accessed:FILETIME,written:FILETIME,
    volume:u32,size_hi:u32,size_lo:u32,links:u32,id_hi:u32,id_lo:u32,
}
#[repr(C)]
struct Guid{a:u32,b:u16,c:u16,d:[u8;8]}
#[repr(C)]
struct Rename{
    flags:u32,root_dir:Handle,name_bytes:u32,name:[u16;2048],
}
const _: [();20]=[();offset_of!(Rename,name)];

#[link(name="kernel32")]
extern "system"{
    fn GetDriveTypeW(root:*const u16)->u32;
    fn CreateDirectoryW(path:*const u16,security:Handle)->i32;
    fn CreateFileW(path:*const u16,access:u32,share:u32,security:Handle,disposition:u32,flags:u32,template:Handle)->Handle;
    fn GetFileType(file:Handle)->u32;
    fn GetFileInformationByHandle(file:Handle,info:*mut FileInfo)->i32;
    fn ReadFile(file:Handle,buf:Handle,size:u32,received:*mut u32,overlapped:Handle)->i32;
    fn WriteFile(file:Handle,buf:*const c_void,size:u32,written:*mut u32,overlapped:Handle)->i32;
    fn FlushFileBuffers(file:Handle)->i32;
    fn SetFileInformationByHandle(file:Handle,class:u32,info:*const c_void,size:u32)->i32;
}
#[link(name="shell32")]
extern "system"{
    fn SHGetKnownFolderPath(folder:*const Guid,flags:u32,token:Handle,path:*mut *mut u16)->i32;
}
#[link(name="ole32")]
extern "system"{
    fn CoInitializeEx(reserved:Handle,flags:u32)->i32;
    fn CoUninitialize();
    fn CoTaskMemFree(ptr:Handle);
}

fn unsafe_path()->io::Error{io::Error::new(io::ErrorKind::InvalidInput,"Preferences location is not a plain local path")}
fn locale_file()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Unsupported or unsafe preference file")}
fn wide(path:&Path)->Vec<u16>{path.as_os_str().encode_wide().chain([0]).collect()}

fn local_app_data()->io::Result<PathBuf>{
    const LOCAL_APP_DATA:Guid=Guid{a:0xf1b32785,b:0x6fba,c:0x4fcf,d:[0x9d,0x55,0x7b,0x8e,0x7f,0x15,0x70,0x91]};
    struct Com;
    impl Drop for Com{fn drop(&mut self){unsafe{CoUninitialize();}}}
    struct Task(*mut u16);
    impl Drop for Task{fn drop(&mut self){unsafe{CoTaskMemFree(self.0.cast());}}}
    unsafe{
        if CoInitializeEx(null_mut(),0x2|0x4)<0{return Err(unsafe_path());}
        let _com=Com;
        let mut path=Task(null_mut());
        // DONT_VERIFY, no creation; the following local path walk owns verification.
        if SHGetKnownFolderPath(&LOCAL_APP_DATA,0x4000,null_mut(),&mut path.0)<0||path.0.is_null(){return Err(unsafe_path());}
        let mut value=Vec::new();
        for index in 0..2048{
            let u=*path.0.add(index);
            if u==0{return if value.is_empty(){Err(unsafe_path())}else{Ok(PathBuf::from(OsString::from_wide(&value)))};}
            value.push(u);
        }
        Err(unsafe_path())
    }
}

struct File(Handle);
impl Drop for File{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
impl File{
    fn open(path:&Path,access:u32,share:u32,disposition:u32,directory:bool)->io::Result<(Self,FileInfo)>{
        let path=wide(path);
        if path.len()>2048{return Err(unsafe_path());}
        unsafe{
            let h=CreateFileW(path.as_ptr(),access,share,null_mut(),disposition,OPEN_REPARSE|if directory{DIR_FLAG}else{0},null_mut());
            if h.is_null() || h as isize == -1{return Err(io::Error::last_os_error());}
            let file=Self(h);
            let mut info:FileInfo=zeroed();
            if GetFileType(h)!=1 || GetFileInformationByHandle(h,&mut info)==0 || info.attrs&REPARSE!=0
                || (info.attrs&DIRECTORY!=0)!=directory || (!directory&&info.links!=1){
                return Err(unsafe_path());
            }
            Ok((file,info))
        }
    }
}
fn file_bytes(dir:&Path)->io::Result<Vec<u8>>{
    let (file,info)=File::open(&dir.join(NAME),GENERIC_READ,SHARE_READ|SHARE_DELETE,OPEN_EXISTING,false)?;
    let size=(u64::from(info.size_hi)<<32)|u64::from(info.size_lo);
    if size>MAX_BYTES as u64{return Err(locale_file());}
    let mut buffer=[0u8;MAX_BYTES+1];
    let mut used=0usize;
    while used<buffer.len(){
        let mut n=0u32;
        let ok=unsafe{ReadFile(file.0,buffer[used..].as_mut_ptr().cast(),(buffer.len()-used) as u32,&mut n,null_mut())};
        if ok==0{return Err(io::Error::last_os_error());}
        if n==0{break;}
        used+=n as usize;
    }
    if used>MAX_BYTES||used as u64!=size{return Err(locale_file());}
    Ok(buffer[..used].to_vec())
}

fn directory(path:&Path,create_leaf:bool)->io::Result<Vec<File>>{
    let units=path.as_os_str().encode_wide().count();
    if units==0||units>2000{return Err(unsafe_path());}
    let mut parts=path.components();
    let prefix=match parts.next(){Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_))=>p,_=>return Err(unsafe_path())};
    if parts.next()!=Some(Component::RootDir){return Err(unsafe_path());}
    let names=parts.map(|part|match part{
        Component::Normal(name) if normal_name(name)=>Ok(name),_=>Err(unsafe_path())
    }).collect::<io::Result<Vec<_>>>()?;
    if names.is_empty() || names.len()>64{return Err(unsafe_path());}
    let mut walk=PathBuf::from(prefix.as_os_str());walk.push("\\");
    if unsafe{GetDriveTypeW(wide(&walk).as_ptr())}!=3{return Err(unsafe_path());}
    let mut pinned=Vec::with_capacity(names.len()+1);
    const SHARE:u32=SHARE_READ|SHARE_WRITE; // Block rename/deletion while pinned.
    pinned.push(File::open(&walk,FILE_READ_ATTRIBUTES,SHARE,OPEN_EXISTING,true)?.0);
    for (index,name) in names.iter().enumerate(){
        walk.push(name);
        let opened=File::open(&walk,FILE_READ_ATTRIBUTES,SHARE,OPEN_EXISTING,true);
        let h=match opened{
            Ok((dir,_))=>dir,
            Err(error) if create_leaf && index+1==names.len() && error.kind()==io::ErrorKind::NotFound=>{
                if unsafe{CreateDirectoryW(wide(&walk).as_ptr(),null_mut())}==0{
                    let error=io::Error::last_os_error();if error.raw_os_error()!=Some(183){return Err(error);}
                }
                File::open(&walk,FILE_READ_ATTRIBUTES,SHARE,OPEN_EXISTING,true)?.0
            }
            Err(error)=>return Err(error),
        };
        pinned.push(h);
    }
    Ok(pinned)
}
fn normal_name(name:&std::ffi::OsStr)->bool{
    let Some(s)=name.to_str() else{return false;};
    if s.is_empty()||s.ends_with(['.',' '])||s.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c)){return false;}
    let head=s.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    if matches!(head.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$"){return false;}
    !head.strip_prefix("COM").or_else(||head.strip_prefix("LPT")).is_some_and(|x|
        matches!(x,"0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"))
}

#[derive(Clone)]
pub struct Store{dir:PathBuf}
impl Store{
    pub fn production()->Option<Self>{Some(Self{dir:local_app_data().ok()?.join("FramePresetRustPreview")})}
    pub fn load(&self)->Option<usize>{
        let _guard=directory(&self.dir,false).ok()?;
        prefs_model::decode(&file_bytes(&self.dir).ok()?).ok()
    }
    pub fn save(&self,language:usize)->io::Result<()>{
        let new=prefs_model::encode(language).ok_or_else(locale_file)?;
        let _guard=directory(&self.dir,true)?;
        // Co-operating FramePreset instances share this exclusive lock. It is
        // a fixed private file and OS releases the handle even after a crash.
        // Metadata-only access does not participate in Win32 share-mode checks.
        let (_lock,info)=File::open(&self.dir.join(LOCK),GENERIC_READ,0,OPEN_ALWAYS,false)?;
        if info.size_hi!=0||info.size_lo!=0{return Err(locale_file());}
        match file_bytes(&self.dir){
            Ok(old)=>{
                if old==new{return Ok(());}
                if prefs_model::decode(&old)==Err(DecodeError::UnknownVersion){return Err(locale_file());}
            }
            Err(error) if error.kind()==io::ErrorKind::NotFound=>{},
            Err(error)=>return Err(error),
        }
        let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let name=format!("preferences-{:x}-{stamp:x}-{:x}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed));
        let (scratch,_)=File::open(&self.dir.join(name),GENERIC_WRITE|DELETE,0,CREATE_NEW,false)?;
        let destination=self.dir.join(NAME);
        let result=write_and_replace(&scratch,&destination,&new);
        if result.is_err(){
            // Dispose the exact same freshly created HANDLE, never a path that
            // another process could have switched. No unrelated cleanup.
            let remove=1_i32;
            unsafe{SetFileInformationByHandle(scratch.0,4,(&remove as *const i32).cast(),size_of::<i32>() as u32);}
        }
        result
    }
}
fn write_and_replace(file:&File,destination:&Path,bytes:&[u8])->io::Result<()>{
    let mut info=Rename{flags:1,root_dir:null_mut(),name_bytes:0,name:[0;2048]};
    let name=destination.as_os_str().encode_wide().collect::<Vec<_>>();
    if name.is_empty()||name.len()>info.name.len(){return Err(unsafe_path());}
    info.name[..name.len()].copy_from_slice(&name);
    info.name_bytes=(name.len()*2) as u32;
    let used=offset_of!(Rename,name) as u32+info.name_bytes;
    unsafe{
        let mut written=0;
        if WriteFile(file.0,bytes.as_ptr().cast(),bytes.len() as u32,&mut written,null_mut())==0
            || written as usize!=bytes.len() || FlushFileBuffers(file.0)==0{return Err(io::Error::last_os_error());}
        // Same-directory rename by handle. Existing prefs remain intact if
        // either write/flush or rename fails. No rename of a caller path.
        if SetFileInformationByHandle(file.0,3,(&info as *const Rename).cast(),used)==0{
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs,process::{Command,Stdio},thread,time::{Duration,Instant}};

    // Test code only. No path, token, or override is recognized by a shipped binary.
    const TOKEN:&str="FRAMEPRESET_PREFERENCE_FIXTURE_TOKEN";
    const STAGE:&str="FRAMEPRESET_PREFERENCE_FIXTURE_STAGE";
    const OWNER:&str="fixture-owner";

    fn directory_for(token:&str)->PathBuf {
        assert_eq!(token.len(),32);
        assert!(token.bytes().all(|v|v.is_ascii_hexdigit()&&!v.is_ascii_uppercase()));
        std::env::temp_dir().join(format!("FramePresetPrefsTest-{token}"))
    }

    struct Fixture{root:PathBuf,token:String}
    impl Fixture {
        fn new()->Self{
            let time=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let token=format!("{:08x}{:024x}",std::process::id(),time&((1u128<<96)-1));
            let root=directory_for(&token);
            let _ancestors=directory(root.parent().unwrap(),false).expect("fixture needs a plain local temp directory");
            fs::create_dir(&root).expect("fresh private preference fixture");
            let _=directory(&root,false).expect("plain newly created fixture");
            fs::write(root.join(OWNER),token.as_bytes()).unwrap();
            fs::write(root.join("unrelated-sentinel"),b"keep this exact").unwrap();
            Self{root,token}
        }
        fn profile(&self)->PathBuf{self.root.join("profile-v1")}
        fn child(&self,stage:&str){
            let mut child=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","native::preferences::tests::preference_child","--ignored","--nocapture"])
                .env(TOKEN,&self.token).env(STAGE,stage).stdin(Stdio::null()).spawn().unwrap();
            let deadline=Instant::now()+Duration::from_secs(18);
            loop{
                if let Some(status)=child.try_wait().unwrap(){
                    assert!(status.success(),"isolated preferences child failed in stage {stage}: {status}");
                    break;
                }
                if Instant::now()>=deadline{
                    let _=child.kill();let _=child.wait();
                    panic!("isolated preferences child timed out in {stage}");
                }
                thread::sleep(Duration::from_millis(40));
            }
        }
    }
    impl Drop for Fixture{
        fn drop(&mut self){
            // Only our named test artifacts, never recursive deletion.
            for path in [self.profile().join(NAME),self.profile().join(LOCK),
                self.root.join(OWNER),self.root.join("unrelated-sentinel")]{let _=fs::remove_file(path);}
            let _=fs::remove_dir(self.profile());
            let _=fs::remove_dir(&self.root);
        }
    }

    #[test]
    #[ignore="requires an isolated interactive Windows desktop; run exact test name"]
    fn restart_keeps_language() {
        let fixture=Fixture::new();
        assert!(!fixture.profile().exists());
        fixture.child("select");
        let p=fixture.profile().join(NAME);
        assert_eq!(fs::read(&p).unwrap(),prefs_model::encode(1).unwrap());
        fixture.child("restart");
        assert_eq!(fs::read(&p).unwrap(),prefs_model::encode(1).unwrap());
        let malformed=b"FRAMEPRESET-RUST-PREFS 1\nlanguage=../../data\n";
        fs::write(&p,malformed).unwrap();
        fixture.child("fallback");
        assert_eq!(fs::read(&p).unwrap(),malformed);
        let future=b"FRAMEPRESET-RUST-PREFS 99\nlanguage=ja\n";
        fs::write(&p,future).unwrap();
        let scoped=Store{dir:fixture.profile()};
        assert!(scoped.save(1).is_err());
        assert_eq!(fs::read(&p).unwrap(),future);
        assert_eq!(fs::read(fixture.root.join("unrelated-sentinel")).unwrap(),b"keep this exact");
        let mut files=fs::read_dir(fixture.profile()).unwrap().map(|e|e.unwrap().file_name()).collect::<Vec<_>>();
        files.sort();
        assert_eq!(files,vec![OsString::from(NAME),OsString::from(LOCK)]);
    }

    #[test]
    #[ignore="spawned only by the isolated preference restart test"]
    fn preference_child() {
        let token=std::env::var(TOKEN).expect("parent-minted fixture token");
        let root=directory_for(&token);
        let _dir=directory(&root,false).expect("plain fixture path");
        let owner=root.join(OWNER);
        let (_pin,_)=File::open(&owner,FILE_READ_ATTRIBUTES,SHARE_READ,OPEN_EXISTING,false).unwrap();
        assert_eq!(fs::read(owner).unwrap(),token.as_bytes());
        let store=Store{dir:root.join("profile-v1")};
        let stage=std::env::var(STAGE).unwrap();
        let (choice,expected)=match stage.as_str(){
            "select"=>(Some(1),1),"restart"=>(None,1),"fallback"=>(None,0),
            _=>panic!("invalid fixture stage"),
        };
        super::super::test_preference_window(store,choice,expected).unwrap();
    }
}
