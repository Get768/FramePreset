//! Native recording screen. Recorded measurements never reach the live HUD.
use super::{csv_file::{self,LoadError,SaveError,SummaryFixture},ffi::*,card,block,client,dpi,dp,logical,rect_pixels,text,utf16,with};
use crate::{csv_model::{optional_pid,plot,summary},design::{palette as p,Rect},frame_analysis::{Error,Snapshot,Status}};
use std::{ptr::{null,null_mut},sync::mpsc::{self,Receiver,TryRecvError},thread};

pub const OPEN:u16=103;
pub const BACK:u16=104;
pub const RETRY:u16=105;
pub const PID:u16=106;
pub const EXPORT:u16=116;
pub const TIMER:usize=5;
pub const DEADLINE:usize=6;

#[derive(Default)]
pub struct Pane {
    controls: Option<Controls>,
    visible:bool,
    file:Option<String>,
    result:Option<Result<Snapshot,LoadError>>,
    pending:Option<Receiver<Result<Snapshot,LoadError>>>,
    smoke:bool,
    export_status:Option<Result<(),SaveError>>,
    export_fixture:Option<SummaryFixture>,
}
#[derive(Clone, Copy)]
struct Controls { open:HWND, back:HWND, pid:HWND, retry:HWND, export:HWND }

fn tr(en:&'static str,ru:&'static str)->&'static str {
    let locale=with(|s|s.language).unwrap_or_default();
    crate::i18n::recording(locale,en).unwrap_or(if locale==1 {ru}else{en})
}

pub unsafe fn setup(w:HWND,instance:Handle)->Result<(),String> {
    let make=|kind:&str,label:&str,id:u16,style:u32| CreateWindowExW(0,utf16(kind).as_ptr(),
        utf16(label).as_ptr(),style,0,0,10,10,w,id as usize as Handle,instance,null_mut());
    let c=Controls {
        open:make("BUTTON",tr("Open CSV…","Открыть CSV…"),OPEN,0x5001_000B),
        back:make("BUTTON",tr("Back to overview","Назад к обзору"),BACK,0x4001_000B),
        pid:make("EDIT","",PID,0x4081_2080),
        retry:make("BUTTON",tr("Apply PID","Выбрать PID"),RETRY,0x4001_000B),
        export:make("BUTTON",export_copy(crate::i18n::SummaryText::Button),EXPORT,0x4801_000B),
    };
    if [c.open,c.back,c.pid,c.retry,c.export].iter().any(|h|h.is_null()) {
        return Err("Could not create the recording controls.".into());
    }
    SendMessageW(c.pid,0x00C5,10,0); // EM_SETLIMITTEXT.
    SendMessageW(c.pid,0x0030,GetStockObject(17) as usize,1); // WM_SETFONT.
    with(|s|s.csv.controls=Some(c));
    Ok(())
}

pub unsafe fn relabel(){
    if let Some(c)=with(|s|s.csv.controls).flatten() {
        for (h,label) in [(c.open,tr("Open CSV…","Открыть CSV…")),
                           (c.back,tr("Back to overview","Назад к обзору")),
                           (c.retry,tr("Apply PID","Выбрать PID")),
                           (c.export,export_copy(crate::i18n::SummaryText::Button))] {
            SetWindowTextW(h,utf16(label).as_ptr()); InvalidateRect(h,null(),0);
        }
    }
}

pub unsafe fn layout(w:HWND){
    let steam=super::steam_ui::visible()||super::preset_ui::visible()||super::compare_ui::visible();
    let Some((c,show,b,retry,busy,can_export))=with(|s|s.csv.controls.map(|c|
        (c,s.csv.visible,s.button,s.csv.file.is_some(),s.csv.pending.is_some(),s.csv.pending.is_none() &&
            s.csv.result.as_ref().is_some_and(|r|r.as_ref().is_ok_and(|v|v.status==Status::Offline))))).flatten() else{return;};
    let l=logical(w);
    let r=l.hero;
    let x=l.main.x+14;
    let top=l.main.y+82;
    let mv=|hwnd:HWND,x:i32,y:i32,width:i32,height:i32| SetWindowPos(hwnd,null_mut(),
        dp(w,x),dp(w,y),dp(w,width),dp(w,height),0x14);
    if show {
        let slot=((l.main.w-28-20)/3).clamp(72,200);
        mv(c.open,x,top,slot,36); mv(c.back,x+slot+10,top,slot,36);
        mv(c.export,x+(slot+10)*2,top,slot,36);
        mv(c.pid,x+165,top+53,84,28); mv(c.retry,x+261,top+49,120,36);
    } else {
        mv(c.open,r.x+222,r.y+112,145,40);
    }
    EnableWindow(c.open,i32::from(!busy&&!steam));
    EnableWindow(c.retry,i32::from(show&&retry&&!busy&&!steam));
    EnableWindow(c.export,i32::from(show&&can_export&&!steam));
    for (h,show) in [(b,!show&&!steam),(c.open,!steam),(c.back,show&&!steam),(c.pid,show&&!steam),
                    (c.retry,show&&retry&&!steam),(c.export,show&&can_export&&!steam)] {
        if !h.is_null() {ShowWindow(h,if show{5}else{0});}
    }
}
pub fn visible()->bool {with(visible_with_state).unwrap_or(false)}
pub(super) fn visible_with_state(s:&mut super::State)->bool{s.csv.visible}

fn error_for_paint(e:&LoadError)->LoadError {
    match e {
            LoadError::Location=>LoadError::Location,
            LoadError::Unreadable=>LoadError::Unreadable,
            LoadError::TooLarge=>LoadError::TooLarge,
            LoadError::Parser(Error::MultiplePids)=>LoadError::Parser(Error::MultiplePids),
            LoadError::Parser(Error::LimitChains)=>LoadError::Parser(Error::LimitChains),
            LoadError::Parser(Error::InvalidPid)=>LoadError::Parser(Error::InvalidPid),
            LoadError::Parser(Error::InvalidHeader)=>LoadError::Parser(Error::InvalidHeader),
            LoadError::Parser(Error::NoValidIntervals)=>LoadError::Parser(Error::NoValidIntervals),
            LoadError::Parser(Error::LimitBytes)=>LoadError::TooLarge,
            LoadError::Parser(_)=>LoadError::Parser(Error::InvalidRecord),
    }
}

fn error_text(kind:&LoadError)->&'static str {
    match kind {
        LoadError::Location=>tr("Choose a local .csv file, not a shortcut or redirected location.",
                                "Выберите локальный файл .csv без ярлыков и перенаправлений."),
        LoadError::Unreadable=>tr("Cannot open the CSV. Close any program writing to it and try again.",
                                  "Не удалось открыть CSV. Закройте программу, которая пишет в файл, и повторите."),
        LoadError::TooLarge|LoadError::Parser(Error::LimitBytes)=>tr("CSV exceeds the 64 MiB limit.",
                                                                    "Размер CSV превышает 64 МиБ."),
        LoadError::Parser(Error::LimitChains)=>tr("More than 32 swap chains in the selected process. Record a shorter interval.",
                                                  "В выбранном процессе больше 32 цепочек кадров. Запишите более короткий интервал."),
        LoadError::Parser(Error::MultiplePids)=>tr("Several processes are recorded. Enter a PID and choose Apply PID.",
                                                    "В записи несколько процессов. Введите PID и нажмите «Выбрать PID»."),
        LoadError::Parser(Error::InvalidPid)=>tr("Enter a positive process ID or leave it blank.",
                                                 "Введите положительный PID или оставьте поле пустым."),
        LoadError::Parser(Error::InvalidHeader)=>tr("Expected a PresentMon CSV with v1 metrics.",
                                                    "Нужен CSV от PresentMon с метриками v1."),
        LoadError::Parser(Error::NoValidIntervals)=>tr("No valid frame intervals for the selected process.",
                                                       "Для выбранного процесса нет подходящих интервалов кадра."),
        LoadError::Parser(_)=>tr("Unsupported or damaged CSV recording.","Формат CSV не поддерживается или файл повреждён."),
    }
}

unsafe fn pid()->Result<Option<u32>,LoadError>{
    let handle=with(|s|s.csv.controls.map(|c|c.pid)).flatten().unwrap_or(null_mut());
    if handle.is_null(){return Ok(None);}
    let mut buffer=[0u16;16];
    let len=super::GetWindowTextW(handle,buffer.as_mut_ptr(),buffer.len() as i32);
    optional_pid(&String::from_utf16_lossy(&buffer[..len.max(0) as usize]))
        .map_err(|_|LoadError::Parser(Error::InvalidPid))
}

fn export_copy(message:crate::i18n::SummaryText)->&'static str {
    crate::i18n::summary_text(with(|s|s.language).unwrap_or_default(),message)
}

unsafe fn export(w:HWND) {
    use crate::i18n::SummaryText::{Title,TextFile};
    if super::steam_ui::visible() || super::preset_ui::visible(){return;}
    let eligible=with(|s|{
        if !s.csv.visible || s.csv.pending.is_some(){return None;}
        let result=summary(s.csv.result.as_ref()?.as_ref().ok()?)?;
        Some((result,s.csv.export_fixture.as_ref().map(SummaryFixture::selected)))
    }).flatten();
    let Some((report,fixture))=eligible else{return;};
    with(|s|s.csv.export_status=None);
    let selected=match fixture {Some(path)=>Ok(path),None=>csv_file::pick_summary(w,export_copy(Title),export_copy(TextFile))};
    let result=match selected {
        Ok(Some(path))=>Some(csv_file::save_summary(&path,report.as_bytes())),
        Ok(None)=>None,
        Err(error)=>Some(Err(error)),
    };
    with(|s|{
        s.csv.export_status=result;
        if result==Some(Ok(())){
            if let Some(fixture)=s.csv.export_fixture.as_mut(){fixture.note_export();}
        }
    });
    InvalidateRect(w,null(),0);
}

pub unsafe fn command(w:HWND,command:u16){
    if command==EXPORT {export(w);return;}
    if command==BACK {
        with(|s|s.csv.visible=false);
        super::layout_control(w); InvalidateRect(w,null(),0); return;
    }
    if with(|s|s.csv.pending.is_some()).unwrap_or_default(){return;}
    let selected=if command==RETRY {
        Ok(with(|s|s.csv.file.clone()).flatten())
    } else {
        csv_file::pick(w,tr("Open a PresentMon CSV","Открыть CSV от PresentMon"))
    };
    match selected {
        Ok(Some(file)) if command!=RETRY=>{
            // A PID is scoped to the current recording. Cancel leaves it
            // untouched; choosing another file always starts unfiltered.
            if let Some(handle)=with(|s|s.csv.controls.map(|c|c.pid)).flatten(){
                SetWindowTextW(handle,utf16("").as_ptr());
            }
            start(w,file,None,false);
        },
        Ok(Some(file))=>match pid(){
            Ok(filter)=>start(w,file,filter,false),
            Err(error)=>{
                with(|s|s.csv.file=Some(file));
                show_error(w,error);
            }
        },
        Ok(None)=>{},
        Err(error)=>show_error(w,error),
    }
}
unsafe fn show_error(w:HWND,error:LoadError) {
    with(|s|{s.csv.visible=true;s.csv.result=Some(Err(error));s.csv.export_status=None;});
    super::layout_control(w); InvalidateRect(w,null(),0);
}

pub unsafe fn start(w:HWND,file:String,filter:Option<u32>,smoke:bool) {
    let (tx,rx)=mpsc::channel();
    let input=file.clone();
    if thread::Builder::new().name("framepreset-recording".into()).spawn(move||{
        let result=csv_file::load(&input,filter);
        let _=tx.send(result);
    }).is_err() || SetTimer(w,TIMER,80,null_mut())==0 {
        if smoke { fail_smoke(w); }else{show_error(w,LoadError::Unreadable);}
        return;
    }
    with(|s|{s.csv.pending=Some(rx); s.csv.visible=true;s.csv.result=None;s.csv.file=Some(file);s.csv.smoke=smoke;s.csv.export_status=None;});
    if smoke && SetTimer(w,DEADLINE,15000,null_mut())==0 {fail_smoke(w);return;}
    super::layout_control(w); InvalidateRect(w,null(),0);
}

pub unsafe fn poll(w:HWND) {
    let finished=with(|s|{
        let result=match s.csv.pending.as_ref()?.try_recv(){
            Ok(r)=>r,Err(TryRecvError::Empty)=>return None,Err(TryRecvError::Disconnected)=>Err(LoadError::Unreadable),
        };
        s.csv.pending=None;
        let passed=s.csv.smoke&&result.as_ref().is_ok_and(|r|r.status==Status::Offline && r.history_ms.len()>=2);
        s.csv.result=Some(result);
        Some((s.csv.smoke,passed))
    }).flatten();
    if let Some((smoke,passed))=finished {
        KillTimer(w,TIMER);
        super::layout_control(w); InvalidateRect(w,null(),0);
        if smoke {
            KillTimer(w,DEADLINE);
            UpdateWindow(w); // The normal recording UI paints the imported data.
            let export_fixture=with(|s|s.csv.export_fixture.is_some()).unwrap_or_default();
            if passed && export_fixture {finish_export_smoke(w);}
            else if passed {DestroyWindow(w);}else{fail_smoke(w);}
        }
    }
}

pub unsafe fn start_export_smoke(w:HWND) {
    if let Ok(fixture)=SummaryFixture::new() {
        if let Some(path)=fixture.input(){
            with(|s|s.csv.export_fixture=Some(fixture));
            start(w,path,None,true);
            return;
        }
    }
    with(|s|s.error=Some("Could not stage the isolated summary fixture.".into()));
    DestroyWindow(w);
}

unsafe fn finish_export_smoke(w:HWND) {
    let details=with(|s|Some((s.csv.controls?.export,summary(s.csv.result.as_ref()?.as_ref().ok()?)?))).flatten();
    let mut passed=false;
    if let Some((button,expected))=details {
        if IsWindowVisible(button)!=0 {
            passed=true;
            for (choice,status) in [(0,None),(1,Some(Ok(()))),(2,Some(Err(SaveError::Exists)))] {
                with(|s|{if let Some(fixture)=s.csv.export_fixture.as_mut(){fixture.choice=choice;}});
                SendMessageW(button,0x00F5,0,0); // BM_CLICK through the real Save button.
                let check=with(|s|s.csv.export_status==status && s.csv.export_fixture.as_ref()
                    .is_some_and(|fixture|fixture.check((choice!=0).then_some(expected.as_str())))).unwrap_or_default();
                if !check {passed=false;break;}
            }
        }
    }
    if !passed{with(|s|s.error=Some("Offline summary GUI smoke failed.".into()));}
    DestroyWindow(w);
}

pub unsafe fn fail_smoke(w:HWND){
    with(|s|s.error=Some(if s.csv.export_fixture.is_some(){"Offline summary recording load failed."}
        else{"Local CSV recording smoke failed."}.into()));
    KillTimer(w,TIMER);KillTimer(w,DEADLINE);DestroyWindow(w);
}

pub fn label(id:u16)->&'static str {
    match id {OPEN=>tr("Open CSV…","Открыть CSV…"),BACK=>tr("Back to overview","Назад к обзору"),
              RETRY=>tr("Apply PID","Выбрать PID"),EXPORT=>export_copy(crate::i18n::SummaryText::Button),_=>""}
}
fn metric(value:Option<f64>)->String {value.map_or_else(||"—".into(),|x|format!("{x:.1}"))}

pub unsafe fn paint(w:HWND,dc:HDC){
    let l=logical(w);let d=dpi(w);let client=client(w);let x=l.main.x+14;let y=l.main.y;
    let width=(l.main.w-28).max(10);
    text(dc,Rect::new(x,y+3,width,32),d,tr("CSV recording","Запись CSV"),26,true,p::TEXT,false);
    text(dc,Rect::new(x,y+39,width,22),d,tr("Recorded frames, not live FPS","Записанные кадры, не текущий FPS"),13,false,p::WARN,false);
    if let Some(status)=with(|s|s.csv.export_status).flatten(){
        use crate::i18n::SummaryText::{Saved,LocalFile,NameExists,Failed};
        let message=match status {Ok(())=>Saved,Err(SaveError::Location)=>LocalFile,
            Err(SaveError::Exists)=>NameExists,Err(SaveError::Unwritable)=>Failed};
        text(dc,Rect::new(x,y+62,width,17),d,export_copy(message),12,false,
             if status.is_ok(){p::GOOD}else{p::ERROR},false);
    }
    text(dc,Rect::new(x,y+135,159,27),d,tr("CSV process ID (optional)","PID в CSV (необязательно)"),12,false,p::MUTED,false);
    let data=with(|s|s.csv.result.as_ref().map(|r| match r {
        Ok(sample)=>Ok(sample.clone()),Err(e)=>Err(error_for_paint(e)),
    })).flatten();
    let content=Rect::new(x,y+176,width,92);
    card(dc,content,d,p::PANEL,12);
    match data {
        None=>text(dc,Rect::new(x+10,y+185,width-20,28),d,tr("Reading local CSV…","Чтение локального CSV…"),15,false,p::MUTED,false),
        Some(Err(error))=>{
            text(dc,Rect::new(x+10,y+185,width-20,31),d,error_text(&error),14,false,p::ERROR,false);
            if matches!(error,LoadError::Parser(Error::InvalidHeader)) {
                text(dc,Rect::new(x+10,y+219,width-20,24),d,"--v1_metrics",14,false,p::SUBTLE,false);
            }
        },
        Some(Ok(s))=>{
            let labels=[("FPS",s.fps),(tr("Average","Средний"),s.avg_fps),("1% low",s.low_1),("0.1% low",s.low_01)];
            for (i,(caption,n)) in labels.into_iter().enumerate() {
                let col=width/4;let left=x+10+i as i32*col;
                text(dc,Rect::new(left,y+185,col-12,32),d,&metric(n),23,true,p::TEXT,false);
                text(dc,Rect::new(left,y+219,col-12,24),d,caption,12,false,p::MUTED,false);
            }
            text(dc,Rect::new(x,y+268,width,30),d,&format!("PID: {}    {}: {}    {}: {} ms",
                s.pid.map_or_else(||"—".into(),|n|n.to_string()),tr("Samples","Измерения"),s.samples,
                tr("Last frame","Последний кадр"),metric(s.frame_ms)),13,false,p::SUBTLE,false);
            let visible_height=client.bottom*96/d as i32;
            let height=(visible_height-y-335).clamp(35,110);
            let chart=Rect::new(x+10,y+325,width-20,height);
            card(dc,Rect::new(x,y+297,width,height+40),d,p::PANEL_INSET,12);
            text(dc,Rect::new(x+10,y+299,width-20,23),d,tr("Frame time (ms)","Время кадра (мс)"),11,true,p::SUBTLE,false);
            if let Some((points,ceiling))=plot(&s.history_ms,chart.w,chart.h) {
                let grid=Rect::new(chart.x,chart.y+chart.h-1,chart.w,1);
                block(dc,grid,d,p::BORDER);
                let pen=CreatePen(0,dp(w,2).max(1),p::ACCENT.colorref());
                if !pen.is_null(){
                    let prev=SelectObject(dc,pen);
                    if let Some((&(hx,hy),tail))=points.split_first(){
                        let xy=|x:i32,y:i32|{let a=rect_pixels(Rect::new(chart.x+x,chart.y+y,1,1),d);(a.left,a.top)};
                        let (hx,hy)=xy(hx,hy);MoveToEx(dc,hx,hy,null_mut());
                        for &(x,y) in tail{let (px,py)=xy(x,y);LineTo(dc,px,py);}
                    }
                    if !prev.is_null(){SelectObject(dc,prev);}DeleteObject(pen);
                }
                text(dc,Rect::new(chart.right()-68,chart.y,65,21),d,&format!("{ceiling:.1} ms"),10,false,p::MUTED,true);
            }
        }
    }
}

#[cfg(test)]
mod chain_limit_copy_tests {
    use super::*;
    #[test]
    fn chain_limit_is_preserved_in_native_paint_and_localized() {
        let err=error_for_paint(&LoadError::Parser(Error::LimitChains));
        assert!(matches!(&err,LoadError::Parser(Error::LimitChains)));
        const MESSAGE:&str="More than 32 swap chains in the selected process. Record a shorter interval.";
        for locale in 0..crate::i18n::SHIPPED {
            super::super::STATE.with(|cell| {
                *cell.borrow_mut()=Some(super::super::State::new(false,true,locale,None,None));
            });
            assert_eq!(error_text(&err),crate::i18n::recording(locale,MESSAGE).unwrap());
            super::super::STATE.with(|cell| {cell.borrow_mut().take();});
        }
        assert!(matches!(error_for_paint(&LoadError::Parser(Error::InvalidRecord)),
                         LoadError::Parser(Error::InvalidRecord)));
    }
}
