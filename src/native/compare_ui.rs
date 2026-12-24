//! Native side-by-side measurements; no output, live capture or automatic source selection.
use super::{card,hud_lifetime,csv_file::{self,Compared},dpi,dp,ffi::*,logical,text,utf16,with};
use crate::{compare_copy::{copy,Text},design::{palette as p,Rect},frame_analysis::compare::{Matched,Reject}};
use std::{path::Path,ptr::{null,null_mut},sync::mpsc::{self,Receiver,TryRecvError},thread};

const NAV:u16=117;
const BEFORE:u16=118;
const AFTER:u16=119;
const BACK:u16=120;
const COMPARE:u16=121;
pub const TIMER:usize=11;
pub const DEADLINE:usize=12;
const BUTTONS:[u16;5]=[NAV,BEFORE,AFTER,BACK,COMPARE];

#[link(name="user32")]
extern "system" { fn SetFocus(window:HWND)->HWND; }


pub(crate) struct Fixture { pub before:String, pub after:String, pub with_hud:bool }
enum Smoke { Awaiting(Option<HWND>), Complete }

#[derive(Default)]
pub struct Pane {
    controls:Option<[HWND;5]>,
    visible:bool,
    inputs:[Option<String>;2],
    result:Option<Result<Matched,Compared>>,
    pending:Option<Receiver<Result<Matched,Compared>>>,
    smoke:Option<Smoke>,
}
impl Pane {
    pub(super) fn completed_smoke(&self)->bool{matches!(self.smoke,Some(Smoke::Complete))}
}

fn tr(message:Text)->&'static str {copy(with(|s|s.language).unwrap_or_default(),message)}
pub fn visible()->bool{with(|s|s.comparison.visible).unwrap_or_default()}
pub fn is_button(id:u16)->bool{BUTTONS.contains(&id)}
pub fn caption(id:u16,compact:bool)->&'static str{
    match id {
        NAV if compact=>"A/B",
        NAV=>tr(Text::Title),BEFORE=>tr(Text::ChooseBefore),AFTER=>tr(Text::ChooseAfter),
        BACK=>tr(Text::Back),COMPARE=>tr(Text::Run),_=>"",
    }
}
pub unsafe fn setup(w:HWND,instance:Handle)->Result<(),String>{
    let controls=BUTTONS.map(|id|{
        let style=0x4001_000B; // Hidden owner-drawn button with native tab stop.
        CreateWindowExW(0,utf16("BUTTON").as_ptr(),utf16(caption(id,false)).as_ptr(),
            style,0,0,10,10,w,id as usize as Handle,instance,null_mut())
    });
    if controls.iter().any(|h|h.is_null()){return Err("Could not create comparison controls.".into());}
    with(|s|s.comparison.controls=Some(controls));
    Ok(())
}
pub unsafe fn relabel(){
    if let Some(controls)=with(|s|s.comparison.controls).flatten() {
        for (hwnd,id) in controls.into_iter().zip(BUTTONS){
            SetWindowTextW(hwnd,utf16(caption(id,false)).as_ptr());InvalidateRect(hwnd,null(),0);
        }
    }
}
pub unsafe fn layout(w:HWND){
    let other=super::csv_ui::visible()||super::steam_ui::visible()||super::preset_ui::visible();
    let Some((c,view,busy,ready))=with(|s|s.comparison.controls.map(|c|
        (c,s.comparison.visible,s.comparison.pending.is_some(),s.comparison.inputs.iter().all(Option::is_some)))).flatten() else{return;};
    let l=logical(w);let x=l.main.x+14;let y=l.main.y;let width=(l.main.w-28).max(10);
    let slot=((width-20)/3).clamp(72,200);
    let mv=|hwnd:HWND,x:i32,y:i32,width:i32,height:i32|SetWindowPos(hwnd,null_mut(),
        dp(w,x),dp(w,y),dp(w,width),dp(w,height),0x14);
    mv(c[0],12,177,(l.sidebar.w-24).max(28),38);
    if view {
        for i in 0..3{mv(c[i+1],x+(slot+10)*i as i32,y+98,slot,36);}
        mv(c[4],x,y+168,slot,36);
    }
    for (i,h) in c.into_iter().enumerate(){
        ShowWindow(h,if (i==0&&!view&&!other)||(i!=0&&view&&!other){5}else{0});
        if i!=0{EnableWindow(h,i32::from(!busy&&(i!=4||ready)));}
    }
}

pub unsafe fn command(w:HWND,id:u16){
    if with(|s|s.comparison.pending.is_some()).unwrap_or_default(){return;}
    if id==NAV {
        if super::csv_ui::visible()||super::steam_ui::visible()||super::preset_ui::visible(){return;}
        with(|s|s.comparison.visible=true);
        refresh(w);focus(1);return;
    }
    if !visible(){return;}
    match id {
        BACK=>{
            with(|s|{s.comparison.visible=false;s.comparison.inputs=[None,None];s.comparison.result=None;});
            refresh(w);focus(0);
        }
        BEFORE|AFTER=>{
            let side=usize::from(id==AFTER);
            match csv_file::pick(w,tr(if side==0{Text::ChooseBefore}else{Text::ChooseAfter})){
                Ok(Some(path))=>with(|s|{
                    s.comparison.result=None;s.comparison.inputs[side]=Some(path);
                }),
                Ok(None)=>return,
                Err(_)=>with(|s|s.comparison.result=Some(Err(Compared::Open(side)))),
            };
            refresh(w);
        }
        COMPARE=>start(w),
        _=>{},
    }
}
unsafe fn refresh(w:HWND){super::layout_control(w);InvalidateRect(w,null(),0);}
unsafe fn focus(index:usize){
    if let Some(window)=with(|s|s.comparison.controls.map(|c|c[index])).flatten(){
        SetFocus(window);
    }
}


unsafe fn start(w:HWND){
    let Some([Some(before),Some(after)])=with(|s|s.comparison.inputs.clone()) else{return;};
    let (tx,rx)=mpsc::channel();
    if SetTimer(w,TIMER,80,null_mut())==0 {
        complete(w,Err(Compared::Worker));return;
    }
    let worker=thread::Builder::new().name("framepreset-recording-pair".into()).spawn(move||{
        let result=csv_file::compare_recordings(&before,&after);
        let _=tx.send(result);
    });
    if worker.is_err(){KillTimer(w,TIMER);complete(w,Err(Compared::Worker));return;}
    with(|s|{s.comparison.pending=Some(rx);s.comparison.result=None;});
    refresh(w);
}

pub unsafe fn poll(w:HWND){
    let result=with(|s|match s.comparison.pending.as_ref()?.try_recv(){
        Ok(result)=>Some(result),
        Err(TryRecvError::Disconnected)=>Some(Err(Compared::Worker)),
        _=>None,
    }).flatten();
    if let Some(result)=result {
        KillTimer(w,TIMER);
        complete(w,result);
    }
}

unsafe fn complete(w:HWND,result:Result<Matched,Compared>){
    let passed=result.as_ref().is_ok_and(|r|{
        (r.before.samples,r.after.samples)==(50,100)&&
        (r.before.present_rate-10.0).abs()<1e-8&&(r.after.present_rate-20.0).abs()<1e-8&&
        (r.before.p95_ms,r.after.p95_ms)==(100.0,50.0)&&r.metadata_complete
    });
    let smoke=with(|s|{
        s.comparison.pending=None;
        s.comparison.result=Some(result);
        match s.comparison.smoke {Some(Smoke::Awaiting(hud))=>Some(hud),_=>None}
    }).flatten();
    refresh(w);
    let Some(hud)=smoke else{return;};
    KillTimer(w,DEADLINE);
    if !passed || !visible(){fail_smoke(w);return;}
    if let Some(hud)=hud{
        if !hud_lifetime::comparison_restore(w,hud){fail_smoke(w);return;}
    }
    UpdateWindow(w); // Normal recorded comparison paints; the HUD remains separate.
    if let Some(hud)=hud{
        SendMessageW(w,0x0010,0,0); // Normal dashboard Close must destroy the HUD too.
        if IsWindow(w)!=0 || IsWindow(hud)!=0 || !with(|s|s.hud.is_null()).unwrap_or_default(){
            if IsWindow(hud)!=0{DestroyWindow(hud);}
            fail_smoke(w);return;
        }
    }else if DestroyWindow(w)==0{fail_smoke(w);return;}
    with(|s|s.comparison.smoke=Some(Smoke::Complete));
}
pub(super) unsafe fn start_smoke(w:HWND,input:Fixture){
    if SetTimer(w,DEADLINE,15000,null_mut())==0 {fail_smoke(w);return;}
    let hud=if input.with_hud{
        let Some(hud)=hud_lifetime::comparison_start(w) else{fail_smoke(w);return;};
        Some(hud)
    }else{None};
    command(w,NAV);
    let button=with(|s|{
        s.comparison.smoke=Some(Smoke::Awaiting(hud));
        s.comparison.inputs=[Some(input.before),Some(input.after)];
        s.comparison.controls.map(|a|a[4])
    }).flatten();
    refresh(w);
    if let Some(button)=button{
        if IsWindowVisible(button)!=0{
            // Same native command route as the on-screen Compare button. Only
            // the two input paths are injected, not metrics or parser results.
            SendMessageW(w,0x0111,usize::from(COMPARE),button as isize);
            if let Some(hud)=hud{
                let pending=with(|s|s.comparison.pending.is_some()).unwrap_or_default();
                if IsWindow(w)!=0 && (!pending || !hud_lifetime::comparison_minimize(w,hud)){
                    fail_smoke(w);
                }
            }
            return;
        }
    }
    fail_smoke(w);
}
pub unsafe fn fail_smoke(w:HWND){
    with(|s|s.error=Some("Offline trace comparison smoke failed.".into()));
    if IsWindow(w)!=0{KillTimer(w,TIMER);KillTimer(w,DEADLINE);DestroyWindow(w);}
}

fn error(e:Compared)->(Option<usize>,Text){
    match e {
        Compared::SameFile=>(None,Text::SameFile),
        Compared::Worker=>(None,Text::Failed),
        Compared::Open(side)=>(Some(side),Text::OpenError),
        Compared::Trace(side,e)=>(side,match e {
            Reject::InvalidTrace=>Text::InvalidTrace,Reject::MixedStreams=>Text::MixedStreams,
            Reject::MetadataChanges=>Text::ChangedStream,Reject::ShortWindow=>Text::TooShort,
            Reject::IncompleteWindow=>Text::Gap,Reject::TooDense=>Text::TooDense,
            Reject::DifferentApplication=>Text::DifferentApp,Reject::DifferentRuntime=>Text::DifferentApi,
        }),
    }
}
fn side(i:usize)->&'static str{tr(if i==0{Text::Before}else{Text::After})}
fn basename(path:&Option<String>)->&str{
    path.as_ref().and_then(|p|Path::new(p).file_name()?.to_str()).unwrap_or("")
}
pub unsafe fn paint(w:HWND,dc:HDC){
    let l=logical(w);let d=dpi(w);let x=l.main.x+14;let y=l.main.y;let width=(l.main.w-28).max(10);
    let t=|r:Rect,name:&str,size:i32,color|text(dc,r,d,name,size,false,color,false);
    let info=with(|s|{
        let data=s.comparison.result.as_ref().map(|r|match r {
            Ok(m)=>Ok((m.before,m.after,m.metadata_complete)),Err(e)=>Err(*e)
        });
        (s.comparison.inputs.clone(),data,s.comparison.pending.is_some())
    });
    let Some((files,result,busy))=info else{return;};
    t(Rect::new(x,y+5,width,34),tr(Text::Title),25,p::TEXT);
    t(Rect::new(x,y+46,width,22),tr(Text::Window),13,p::MUTED);
    t(Rect::new(x,y+69,width,22),tr(Text::NotDisplayed),13,p::WARN);
    let half=(width/2).max(5);
    for (i,file) in files.iter().enumerate(){
        let name=basename(file);
        let label=format!("{}: {}",side(i),if name.is_empty(){"—"}else{name});
        t(Rect::new(x+half*i as i32,y+138,half-8,25),&label,13,p::TEXT);
    }
    match result {
        None=>{
            let copy=tr(if busy{Text::Reading}else{Text::ChooseBoth});
            t(Rect::new(x,y+213,width,27),copy,14,p::SUBTLE);
        }
        Some(Err(e))=>{
            let (i,label)=error(e);
            let txt=i.map_or_else(||tr(label).into(),|n|format!("{}: {}",side(n),tr(label)));
            t(Rect::new(x,y+213,width,27),&txt,14,p::ERROR);
        }
        Some(Ok((b,a,known)))=>{
            let panel=Rect::new(x,y+216,width,220);
            card(dc,panel,d,p::PANEL,12);
            let column=(width*31/100).max(8);
            let centers=[x+10,x+width*40/100,x+width*70/100];
            for (i,label) in [tr(Text::Measure),side(0),side(1)].into_iter().enumerate(){
                t(Rect::new(centers[i],y+221,column,26),label,13,p::MUTED);
            }
            let values=[
                (Text::Samples,b.samples.to_string(),a.samples.to_string()),
                (Text::Rate,format!("{:.2}",b.present_rate),format!("{:.2}",a.present_rate)),
                (Text::Mean,format!("{:.2}",b.mean_ms),format!("{:.2}",a.mean_ms)),
                (Text::P95,format!("{:.2}",b.p95_ms),format!("{:.2}",a.p95_ms)),
                (Text::Coverage,format!("{:.3}",b.coverage_ms/1000.0),format!("{:.3}",a.coverage_ms/1000.0)),
            ];
            for (i,(label,b,a)) in values.into_iter().enumerate(){
                let baseline=y+253+i as i32*27;
                for (j,caption) in [tr(label),b.as_str(),a.as_str()].into_iter().enumerate(){
                    let wide=if j==0 {width*39/100-12}else{column-8};
                    t(Rect::new(centers[j],baseline,wide,25),caption,13,p::TEXT);
                }
            }
            let caveat=tr(if known{Text::Conditions}else{Text::Metadata});
            t(Rect::new(x+10,y+400,width-20,28),caveat,12,p::WARN);
        }
    }
}
