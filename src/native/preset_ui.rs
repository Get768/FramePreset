//! Consent-driven presentation only. The worker calls the reviewed planner exactly once.
use super::{ffi::*,card,client,dpi,dp,logical,text,utf16,with};
use crate::{design::{palette as p,Rect},preset_copy::{self,Text},preset_planner::{self,Change,Preset,PreviewError},
    steam_discovery::GameCandidate};
use std::{ptr::{null,null_mut},sync::mpsc::{self,Receiver,TryRecvError},thread};

pub const OPEN:u16=112;
pub const CHOICE:u16=113;
pub const RUN:u16=114;
pub const BACK:u16=115;
pub const TIMER:usize=9;
pub const SMOKE:usize=10;

const PRESETS:[Preset;4]=[Preset::MaxFps,Preset::Balanced,Preset::Potato,Preset::Visual];
const NAMES:[Text;4]=[Text::Max,Text::Balanced,Text::Potato,Text::Visual];
const RISKS:[Text;4]=[Text::MaxRisk,Text::BalancedRisk,Text::PotatoRisk,Text::VisualRisk];

#[derive(Default)]
pub struct Pane {
    controls:Option<Controls>,
    pub(super) visible:bool,
    candidate:Option<GameCandidate>,
    job:Option<Receiver<Result<Vec<Change>,PreviewError>>>,
    rows:Option<Result<Vec<Change>,PreviewError>>,
    accept_job:bool,
    selected:usize,
    paint_count:usize,
    smoke:bool,
}

#[derive(Clone,Copy)]
struct Controls {choice:HWND,run:HWND,back:HWND,before:[HWND;5],after:[HWND;5]}

fn caption(id:Text)->&'static str {
    preset_copy::text(with(|s|s.language).unwrap_or_default(),id)
}
pub fn label(id:u16)->&'static str {
    caption(match id {OPEN=>Text::Open,RUN=>Text::Run,BACK=>Text::Back,_=>Text::Title})
}
pub fn visible()->bool {with(|s|s.preset.visible).unwrap_or(false)}
pub fn busy()->bool {with(|s|s.preset.job.is_some()).unwrap_or(false)}

pub unsafe fn setup(w:HWND,instance:Handle)->Result<(),String> {
    let make=|kind:&str,label:&str,id:u16,style:u32|CreateWindowExW(0,utf16(kind).as_ptr(),
        utf16(label).as_ptr(),style,0,0,10,10,w,id as usize as Handle,instance,null_mut());
    let c=Controls {
        choice:make("COMBOBOX","",CHOICE,0x4021_0003),
        run:make("BUTTON",label(RUN),RUN,0x4001_000B),
        back:make("BUTTON",label(BACK),BACK,0x4001_000B),
        before:std::array::from_fn(|i|make("EDIT","",116+i as u16,0x4081_0880)),
        after:std::array::from_fn(|i|make("EDIT","",121+i as u16,0x4081_0880)),
    };
    if [c.choice,c.run,c.back].into_iter().chain(c.before).chain(c.after).any(|h|h.is_null()) {
        return Err("Could not create the read-only preview controls.".into());
    }
    for h in c.before.into_iter().chain(c.after).chain([c.choice]) {
        SendMessageW(h,0x0030,GetStockObject(17) as usize,1);
    }
    with(|s|{s.preset.controls=Some(c);s.preset.selected=1;});
    repopulate(c.choice,1);
    Ok(())
}
unsafe fn repopulate(w:HWND,index:usize) {
    SendMessageW(w,0x014B,0,0); // CB_RESETCONTENT
    for name in NAMES { let v=utf16(caption(name)); SendMessageW(w,0x0143,0,v.as_ptr() as isize); }
    SendMessageW(w,0x014E,index,0);
}
pub unsafe fn relabel(){
    if let Some((c,current))=with(|s|s.preset.controls.map(|c|(c,s.preset.selected))).flatten() {
        for (h,id) in [(c.run,RUN),(c.back,BACK)]{
            SetWindowTextW(h,utf16(label(id)).as_ptr());InvalidateRect(h,null(),0);
        }
        repopulate(c.choice,current);
    }
}
pub unsafe fn layout(w:HWND){
    let Some((c,view,b,busy))=with(|s|s.preset.controls.map(|c|(c,s.preset.visible,s.button,s.preset.job.is_some()))).flatten() else{return;};
    let l=logical(w);let x=l.main.x+14;let y=l.main.y+80;
    let mv=|hwnd:HWND,x:i32,y:i32,width:i32,height:i32|SetWindowPos(hwnd,null_mut(),dp(w,x),dp(w,y),dp(w,width),dp(w,height),0x14);
    if view {
        mv(c.choice,x,y+7,155,140);mv(c.run,x+165,y,160,36);mv(c.back,x+336,y,145,36);
        if !b.is_null(){ShowWindow(b,0);}
    }
    for h in [c.choice,c.run,c.back]{ShowWindow(h,if view{5}else{0});}
    let rows=with(|s|s.preset.rows.as_ref().and_then(|r|r.as_ref().ok())
        .map(|r|r.iter().map(|c|(c.before.clone(),c.after.to_string())).collect::<Vec<_>>())).flatten().unwrap_or_default();
    let width=(l.main.w-28).max(10);
    for i in 0..5 {
        let top=l.main.y+221+i as i32*41;
        let values=rows.get(i).filter(|_|view);
        for (h,left,value) in [(c.before[i],x+width/2,values.map(|v|v.0.as_str())),(c.after[i],x+width*3/4,values.map(|v|v.1.as_str()))] {
            if let Some(value)=value{
                mv(h,left,top,(width/4-14).max(16),26);
                SetWindowTextW(h,utf16(value).as_ptr());
                ShowWindow(h,5);
            }else{
                ShowWindow(h,0);
                SetWindowTextW(h,utf16("").as_ptr());
            }
        }
    }
    super::EnableWindow(c.choice,(!busy).into());
    super::EnableWindow(c.run,(!busy).into());
}

pub unsafe fn open_selected(w:HWND,game:GameCandidate){
    // Selection supplies the only candidate. This action merely changes pages;
    // no configuration is read until the separate Preview changes command.
    super::steam_ui::set_visible(false);
    with(|s|{
        s.preset.visible=true;
        s.preset.candidate=Some(game);
        s.preset.accept_job=false;
        s.preset.rows=None;
        s.preset.paint_count=0;
    });
    super::layout_control(w); InvalidateRect(w,null(),0);
}

pub unsafe fn command(w:HWND,id:u16){
    match id {
        BACK=>{
            with(|s|{
                s.preset.visible=false;
                s.preset.candidate=None;
                s.preset.accept_job=false;
                s.preset.rows=None;
            });
            super::steam_ui::set_visible(true);
            super::layout_control(w);InvalidateRect(w,null(),0);
        }
        CHOICE=>{
            let selected=with(|s|s.preset.controls.map(|c|c.choice)).flatten()
                .map(|w|SendMessageW(w,0x0147,0,0)).unwrap_or(-1) as usize;
            if selected<PRESETS.len(){
                with(|s|if s.preset.job.is_none(){
                    s.preset.selected=selected;s.preset.rows=None;s.preset.paint_count=0;
                });
                // The data model cleared the rows; hide and erase the child
                // edit controls too, rather than only repainting the parent.
                super::layout_control(w);InvalidateRect(w,null(),0);
            }
        }
        RUN=>start(w),
        _=>{},
    }
}
unsafe fn start(w:HWND){
    let input=with(|s|{
        if !s.preset.visible || s.preset.job.is_some(){ return None; }
        s.preset.candidate.clone().map(|g|(g,PRESETS[s.preset.selected]))
    }).flatten();
    let Some((game,preset))=input else{return;};
    let (sender,receiver)=mpsc::channel();
    if thread::Builder::new().name("framepreset-readonly-preview".into()).spawn(move||{
        let planned=preset_planner::preview(&game,preset).map(|p|p.changes().to_vec());
        let _=sender.send(planned);
    }).is_err()||SetTimer(w,TIMER,80,null_mut())==0 {
        with(|s|s.preset.rows=Some(Err(PreviewError::ConfigUnavailable)));
    }else{
        with(|s|{s.preset.job=Some(receiver);s.preset.rows=None;s.preset.accept_job=true;});
    }
    super::layout_control(w);InvalidateRect(w,null(),0);
}
pub unsafe fn poll(w:HWND){
    let done=with(|s|{
        let outcome=match s.preset.job.as_ref()?.try_recv(){
            Ok(v)=>v,
            Err(TryRecvError::Disconnected)=>Err(PreviewError::ConfigUnavailable),
            Err(TryRecvError::Empty)=>return None,
        };
        s.preset.job=None;
        if s.preset.visible&&s.preset.accept_job{s.preset.rows=Some(outcome);}
        s.preset.accept_job=false;
        Some(())
    }).flatten().is_some();
    if done {KillTimer(w,TIMER);super::layout_control(w);InvalidateRect(w,null(),0);}
}
fn status(error:&PreviewError)->Text {
    match error {
        PreviewError::InstallUnverified|PreviewError::UnsupportedHost|PreviewError::UnsupportedProfile
            |PreviewError::ProtectedInstall|PreviewError::InstallInspectionIncomplete=>Text::Unverified,
        PreviewError::ConfigUnavailable|PreviewError::LocalAppDataUnavailable
            |PreviewError::NoSupportedSetting=>Text::Missing,
        _=>Text::Invalid,
    }
}

fn copy_rows()->(usize,Option<Vec<Change>>,Option<Text>){
    with(|s|{
        let p=&s.preset;
        let mode=p.selected;
        match &p.rows{
            Some(Ok(rows)) if rows.is_empty()=>(mode,None,Some(Text::Unchanged)),
            Some(Ok(rows))=>(mode,Some(rows.clone()),None),
            Some(Err(e))=>(mode,None,Some(status(e))),
            None if p.job.is_some()=>(mode,None,Some(Text::Reading)),
            None=>(mode,None,Some(Text::Choose)),
        }
    }).unwrap_or((1,None,Some(Text::Choose)))
}

pub unsafe fn paint(w:HWND,dc:HDC){
    let l=logical(w);let d=dpi(w);let x=l.main.x+14;let y=l.main.y;
    let width=(l.main.w-28).max(10);
    text(dc,Rect::new(x,y+3,width,34),d,caption(Text::Title),26,true,p::TEXT,false);
    text(dc,Rect::new(x,y+45,width,25),d,caption(Text::ReadOnly),12,true,p::WARN,false);
    let(mode,rows,empty)=copy_rows();
    card(dc,Rect::new(x,y+127,width,40),d,p::PANEL_INSET,8);
    text(dc,Rect::new(x+10,y+132,width-20,28),d,caption(RISKS[mode]),12,false,p::MUTED,false);
    let Some(rows)=rows else{
        text(dc,Rect::new(x,y+177,width,32),d,caption(empty.unwrap_or(Text::Choose)),14,false,p::TEXT,false);
        return;
    };
    let cell_x=[x+10,x+63,x+width/2,x+width*3/4];
    let cell_w=[48,width/2-72,width/4-10,width/4-10];
    let table_y=y+181;
    card(dc,Rect::new(x,table_y,width,37+rows.len() as i32*41),d,p::PANEL,8);
    for (column,id) in [Text::Line,Text::Setting,Text::Before,Text::After].into_iter().enumerate(){
        text(dc,Rect::new(cell_x[column],table_y+5,cell_w[column],26),d,caption(id),12,true,p::SUBTLE,false);
    }
    for (index,row) in rows.iter().enumerate(){
        let line=row.line.to_string();
        for (column,value) in [line.as_str(),row.setting.key()].into_iter().enumerate(){
            text(dc,Rect::new(cell_x[column],table_y+37+index as i32*41,cell_w[column],28),d,value,13,false,p::TEXT,false);
        }
    }
    if rows.len()==5 {
        with(|s|if s.preset.smoke{s.preset.paint_count=rows.len();});
    }
}

/// Synthetic native test of the actual before/after renderer, without resolving
/// Local AppData or accepting external paths. Production parsing is covered
/// independently by the reviewed planner's read-only synthetic tests.
pub unsafe fn smoke(w:HWND){
    use preset_planner::Setting;
    let rows=[
        (2,Setting::Shadow,"+003",1),(3,Setting::Effects,"3",1),
        (4,Setting::PostProcess,"2",1),(5,Setting::ViewDistance,"3",2),(6,Setting::Texture,"0",2),
    ].into_iter().map(|(line,setting,before,after)|Change{line,setting,before:before.into(),after}).collect();
    with(|s|{
        s.preset.smoke=true;s.preset.visible=true;s.preset.selected=1;
        s.preset.rows=Some(Ok(rows));
    });
    if SetTimer(w,SMOKE,220,null_mut())==0 {finish_smoke(w);return;}
    super::layout_control(w);InvalidateRect(w,null(),0);UpdateWindow(w);
}
pub unsafe fn finish_smoke(w:HWND){
    KillTimer(w,SMOKE);
    let passed=with(|s|s.preset.paint_count==5&&s.preset.rows.as_ref().is_some_and(|r|
        r.as_ref().is_ok_and(|v|v.first().is_some_and(|c|c.line==2&&c.before=="+003"&&c.after==1))))
        .unwrap_or(false);
    let values=with(|s|s.preset.controls.map(|c|(c.before[0],c.after[0]))).flatten();
    let text_ok=values.is_some_and(|(before,after)| {
        let(mut v,mut p)=([0u16;16],[0u16;16]);
        let a=GetWindowTextW(before,v.as_mut_ptr(),v.len() as i32);
        let b=GetWindowTextW(after,p.as_mut_ptr(),p.len() as i32);
        a==4 && b==1 && String::from_utf16_lossy(&v[..4])=="+003" && p[0]==u16::from(b'1')
            && GetWindowLongPtrW(before,-16)&0x800!=0 && GetWindowLongPtrW(after,-16)&0x800!=0
    });
    let stale_cleared=with(|s|s.preset.controls).flatten().is_some_and(|controls| {
        if SendMessageW(controls.choice,0x014E,0,0)!=0 {return false;}
        command(w,CHOICE);
        with(|s|s.preset.selected==0 && s.preset.rows.is_none()).unwrap_or(false)
            && controls.before.into_iter().chain(controls.after).all(|cell| {
                let mut value=[0u16;16];
                IsWindowVisible(cell)==0 && GetWindowTextW(cell,value.as_mut_ptr(),value.len() as i32)==0
            })
    });
    let (sender,receiver)=mpsc::channel();
    with(|s|{s.preset.job=Some(receiver);s.preset.accept_job=true;});
    command(w,BACK);
    // Reopen the preview before the previous worker completes. Retain the
    // worker slot, but never show its old result in this new view.
    with(|s|s.preset.visible=true);
    let queued=sender.send(Ok(Vec::new())).is_ok();
    poll(w);
    let stale_job_ignored=queued&&with(|s|s.preset.job.is_none()&&s.preset.rows.is_none())
        .unwrap_or(false);
    if !passed||!text_ok||!stale_cleared||!stale_job_ignored{
        with(|s|s.error=Some("The native preset preview did not paint or clear the expected rows.".into()));
    }
    DestroyWindow(w);
}
