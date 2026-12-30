// Included only inside leaf::windows::rename_fixture under cfg(test).
// All paths are fixed names in our disposable, independently created fixture.
use super::*;
use super::super::super::{journal::{self,Record}, rename_plan::{self,Name,Snapshot,Step},Phase};
use std::{fs,io::Write,os::windows::fs::OpenOptionsExt,path::{Path,PathBuf},
          time::{SystemTime,UNIX_EPOCH}};
const OLD:&[u8]=b"<config quality='3'/>";
const NEW:&[u8]=b"<config quality='1'/>";
const FOREIGN:&[u8]=b"<foreign unchanged='yes'/>";
const KEY:[u8;32]=[77;32];
#[derive(Clone,Copy)]
enum ChildName{Config,Escrow,Stage}
impl ChildName{
    fn text(self)->&'static str{match self{Self::Config=>"config.xml",Self::Escrow=>"fixture-escrow.xml",Self::Stage=>"fixture-stage.xml"}}
    fn units(self)->Vec<u16>{self.text().encode_utf16().collect()}
}
#[repr(C)]
struct RenameInfo {
    replace:u32, root:*mut c_void, name_bytes:u32, name:[u16;64],
}
#[cfg(target_pointer_width="64")]
const _: [();8]=[();offset_of!(RenameInfo,root)];
#[cfg(target_pointer_width="64")]
const _: [();20]=[();offset_of!(RenameInfo,name)];
#[link(name="ntdll")]
extern "system"{
    fn NtSetInformationFile(file:*mut c_void,status:*mut IoStatusBlock,info:*mut c_void,
                            size:u32,class:u32)->i32;
}
#[link(name="advapi32")]
extern "system"{
    fn GetKernelObjectSecurity(handle:*mut c_void,requested:u32,descriptor:*mut c_void,
                               size:u32,needed:*mut u32)->i32;
}
fn exclusive_child(parent:&File,child:ChildName)->io::Result<File>{
    let mut units=child.units();
    if !slot_name::ordinary_component(&units){return Err(refused());}
    let bytes=(units.len()*2) as u16;
    let mut name=UnicodeString{length:bytes,maximum_length:bytes,buffer:units.as_mut_ptr()};
    let mut attrs=ObjectAttributes{length:size_of::<ObjectAttributes>() as u32,root:parent.as_raw_handle(),
        name:&mut name,attributes:0,security_descriptor:std::ptr::null_mut(),security_qos:std::ptr::null_mut()};
    let mut status=IoStatusBlock{status_or_pointer:0,information:0};
    let mut handle=std::ptr::null_mut();
    // READ_CONTROL | DELETE | SYNCHRONIZE | FILE_READ_ATTRIBUTES |
    // FILE_READ_DATA. FILE_OPEN, no sharing, OPEN_REPARSE_POINT, synchronous.
    // No create, write-data, privilege, DELETE_CHILD or path fallback.
    let result=unsafe{NtCreateFile(&mut handle,0x0013_0081,&mut attrs,&mut status,
        std::ptr::null_mut(),0,0,1,0x0020_0020,std::ptr::null_mut(),0)};
    if result<0{return Err(io::Error::from_raw_os_error(unsafe{RtlNtStatusToDosError(result)} as i32));}
    if handle.is_null()||handle as usize==usize::MAX{return Err(refused());}
    let file=unsafe{File::from_raw_handle(handle)};
    if result!=0{return Err(refused());}
    Ok(file)
}
fn absent(parent:&File,child:ChildName)->bool{
    // ERROR_FILE_NOT_FOUND only. Access/sharing failures never mean absent.
    matches!(exclusive_child(parent,child),Err(e) if e.raw_os_error()==Some(2))
}
fn rename_no_replace(file:&File,parent:&File,target:ChildName)->io::Result<()>{
    let units=target.units();
    if units.len()>64||!slot_name::ordinary_component(&units){return Err(refused());}
    let mut info=RenameInfo{replace:0,root:parent.as_raw_handle(),name_bytes:(units.len()*2) as u32,name:[0;64]};
    info.name[..units.len()].copy_from_slice(&units);
    // FileRenameInformation (10), legacy ReplaceIfExists=FALSE and one
    // relative child. The documented native user-mode API admits root
    // directory handles without Win32 wrapper path conversion. No alternate
    // flags, retries with absolute names, or access/privilege changes.
    let mut status=IoStatusBlock{status_or_pointer:0,information:0};
    let native=unsafe{NtSetInformationFile(file.as_raw_handle(),&mut status,
        (&mut info as *mut RenameInfo).cast(),size_of::<RenameInfo>() as u32,10)};
    if native!=0{
        eprintln!("FRAMEPRESET_FIXTURE_RENAME_REFUSED ntstatus=0x{:08x} target={}",native as u32,target.text());
        return Err(io::Error::from_raw_os_error(unsafe{RtlNtStatusToDosError(native)} as i32));
    }
    Ok(())
}
fn security(file:&File)->io::Result<Vec<u8>>{
    // Query only owner, primary group and DACL; no SACL privilege is asked.
    // Keep descriptor bytes bounded and compare exact bytes in this fixture.
    let mut data=vec![0u8;64*1024];let mut needed=0;
    let ok=unsafe{GetKernelObjectSecurity(file.as_raw_handle(),7,data.as_mut_ptr().cast(),data.len() as u32,&mut needed)};
    if ok==0{return Err(io::Error::last_os_error());}
    if needed==0||needed as usize>data.len(){return Err(refused());}
    data.truncate(needed as usize);Ok(data)
}
struct Evidence{leaf:Leaf,bytes:Vec<u8>,security:Vec<u8>}
impl Evidence{fn snapshot(&self)->Snapshot<'_>{Snapshot{id:self.leaf.id,bytes:&self.bytes,
    attrs:self.leaf.attrs,security:&self.security,links:self.leaf.links}}}
fn observed(slot:Slot,profile:&File,parent:&File,child:ChildName,file:&mut File)->io::Result<Evidence>{
    let root=observe_volume(profile)?;
    let parent_name=normalized_name(parent)?;
    let mut expected=parent_name.clone();expected.push(b'\\' as u16);expected.extend(child.units());
    let slot_before=observe_slot(profile,parent)?;
    if slot_before!=slot||observe_volume(parent)?!=root||observe_volume(file)?!=root||normalized_name(file)?!=expected{
        return Err(refused());
    }
    let before=security(file)?;let (info,bytes)=read(file)?;let after=security(file)?;
    if before!=after||observe_slot(profile,parent)?!=slot||normalized_name(parent)?!=parent_name||
       normalized_name(file)?!=expected||observe_volume(file)?!=root{return Err(refused());}
    Ok(Evidence{leaf:info,bytes,security:before})
}
fn new_file(path:&Path,bytes:&[u8]){
    let mut f=fs::OpenOptions::new().write(true).create_new(true).open(path).unwrap();
    f.write_all(bytes).unwrap();f.sync_all().unwrap();
}
fn journal_fixture(root:&Path,name:&str,phase:Phase){
    let raw=journal::encode(Record{binding:KEY,phase,before:OLD,proposed:NEW}).unwrap();
    new_file(&root.join(name),&raw);
    let bytes=fs::read(root.join(name)).unwrap();
    let record=journal::decode(&bytes,KEY).unwrap();
    assert_eq!((record.phase,record.before,record.proposed),(phase,OLD,NEW));
}

#[test]
fn native_no_replace_fixture_moves_owned_bytes_and_refuses_collision(){
    struct Scratch(PathBuf);
    impl Drop for Scratch{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    let tick=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root=std::env::temp_dir().join(format!("FramePreset rename Настройки 東京 {} {tick}",std::process::id()));
    fs::create_dir(&root).unwrap();let root=Scratch(root);
    let parent_path=root.0.join("config-0.10");fs::create_dir(&parent_path).unwrap();
    let leaf_path=parent_path.join(ChildName::Config.text());
    let stage_path=parent_path.join(ChildName::Stage.text());
    let escrow_path=parent_path.join(ChildName::Escrow.text());
    new_file(&leaf_path,OLD);new_file(&stage_path,NEW);
    let sibling=root.0.join("config.xml");new_file(&sibling,FOREIGN);
    // Pin ordinary scratch directories. Share write permits name publication
    // inside the directory, while leaving deletion/renaming the directory denied.
    let directory=|p:&Path|fs::OpenOptions::new().access_mode(0x0010_00a0)
        .share_mode(3).custom_flags(0x0220_0000).open(p).unwrap();
    let profile=directory(&root.0);let parent=directory(&parent_path);
    let slot=observe_slot(&profile,&parent).unwrap();
    let root_volume=observe_volume(&profile).unwrap();
    assert_eq!(root_volume,observe_volume(&parent).unwrap());
    // The test-created independent profile/slot is not taken from the journal.
    let mut original=exclusive_child(&parent,ChildName::Config).unwrap();
    let mut candidate=exclusive_child(&parent,ChildName::Stage).unwrap();
    let old=observed(slot,&profile,&parent,ChildName::Config,&mut original).unwrap();
    let new=observed(slot,&profile,&parent,ChildName::Stage,&mut candidate).unwrap();
    assert_eq!(old.bytes,OLD);assert_eq!(new.bytes,NEW);
    let (a,b)=(old.snapshot(),new.snapshot());
    journal_fixture(&root.0,"fixture-apply.fpj",Phase::PendingApply);
    assert!(absent(&parent,ChildName::Escrow));
    assert_eq!(rename_plan::next(slot,slot,Phase::PendingApply,a,b,Name::Present(a),Name::Absent,Name::Present(b)),Step::MoveSourceToEscrow);
    // Interpose an independently created foreign destination after the
    // absent observation. The kernel no-replace operation must refuse.
    new_file(&escrow_path,FOREIGN);
    assert!(matches!(rename_no_replace(&original,&parent,ChildName::Escrow),Err(e) if matches!(e.raw_os_error(),Some(80|183))));
    assert_eq!(fs::read(&escrow_path).unwrap(),FOREIGN);
    assert_eq!(observed(slot,&profile,&parent,ChildName::Config,&mut original).unwrap().snapshot(),a);
    fs::remove_file(&escrow_path).unwrap(); // We own this deliberately interposed fixture.
    rename_no_replace(&original,&parent,ChildName::Escrow).unwrap();
    assert_eq!(observed(slot,&profile,&parent,ChildName::Escrow,&mut original).unwrap().snapshot(),a);
    assert!(absent(&parent,ChildName::Config));
    // Reopen the gap. This is a handle/session interruption, not yet an
    // actual power-loss or separate-process recovery qualification.
    drop(original);drop(candidate);
    let record_bytes=fs::read(root.0.join("fixture-apply.fpj")).unwrap();
    assert_eq!(journal::decode(&record_bytes,KEY).unwrap().phase,Phase::PendingApply);
    let mut original=exclusive_child(&parent,ChildName::Escrow).unwrap();
    let mut candidate=exclusive_child(&parent,ChildName::Stage).unwrap();
    assert_eq!(observed(slot,&profile,&parent,ChildName::Escrow,&mut original).unwrap().snapshot(),a);
    assert_eq!(observed(slot,&profile,&parent,ChildName::Stage,&mut candidate).unwrap().snapshot(),b);
    assert!(absent(&parent,ChildName::Config));
    assert_eq!(rename_plan::next(slot,slot,Phase::PendingApply,a,b,Name::Absent,Name::Present(a),Name::Present(b)),Step::PublishCandidate);
    new_file(&leaf_path,FOREIGN);
    assert!(matches!(rename_no_replace(&candidate,&parent,ChildName::Config),Err(e) if matches!(e.raw_os_error(),Some(80|183))));
    assert_eq!(fs::read(&leaf_path).unwrap(),FOREIGN);
    assert_eq!(observed(slot,&profile,&parent,ChildName::Escrow,&mut original).unwrap().snapshot(),a);
    assert_eq!(observed(slot,&profile,&parent,ChildName::Stage,&mut candidate).unwrap().snapshot(),b);
    fs::remove_file(&leaf_path).unwrap(); // Only our disposable collision file.
    rename_no_replace(&candidate,&parent,ChildName::Config).unwrap();
    assert_eq!(observed(slot,&profile,&parent,ChildName::Config,&mut candidate).unwrap().snapshot(),b);
    assert!(absent(&parent,ChildName::Stage));
    assert_eq!(rename_plan::next(slot,slot,Phase::PendingApply,a,b,Name::Present(b),Name::Present(a),Name::Absent),Step::Complete);
    // Undo is separately authorized in the fixture, reversed source/candidate
    // with an independent pending marker. No replace of an existing target.
    journal_fixture(&root.0,"fixture-restore.fpj",Phase::PendingRestore);
    assert_eq!(rename_plan::next(slot,slot,Phase::PendingRestore,a,b,Name::Present(b),Name::Absent,Name::Present(a)),Step::MoveSourceToEscrow);
    rename_no_replace(&candidate,&parent,ChildName::Stage).unwrap();
    assert!(absent(&parent,ChildName::Config));
    assert_eq!(observed(slot,&profile,&parent,ChildName::Stage,&mut candidate).unwrap().snapshot(),b);
    rename_no_replace(&original,&parent,ChildName::Config).unwrap();
    assert_eq!(observed(slot,&profile,&parent,ChildName::Config,&mut original).unwrap().snapshot(),a);
    assert!(absent(&parent,ChildName::Escrow));
    assert_eq!(rename_plan::next(slot,slot,Phase::PendingRestore,a,b,Name::Present(a),Name::Present(b),Name::Absent),Step::Complete);
    drop(original);drop(candidate);
    assert_eq!(fs::read(&leaf_path).unwrap(),OLD);assert_eq!(fs::read(&stage_path).unwrap(),NEW);
    assert_eq!(fs::read(&sibling).unwrap(),FOREIGN);
    println!("FRAMEPRESET_NATIVE_NO_REPLACE_FIXTURE_PASS apply=yes undo=yes identity=exact metadata=observed owner_group_dacl=exact gap=reopened collisions=2 foreign=unchanged no_replace=yes install=no");
}
