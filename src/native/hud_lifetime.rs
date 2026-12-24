//! Native HUD acceptance using its regular controls/foreground follower.
//! The optional second case expects two benign windows owned by the disposable
//! fixture runner. This module never moves or activates either foreign window.
use super::{dpi,ffi::*,utf16,with,work_rect,HUD,OVERRIDE_STYLES,T_FOREGROUND,TOGGLE};
use crate::{design::Rect,model::hud_rect};
use std::{ptr::null_mut,time::{Duration,Instant}};

pub(super) const TIMER:usize=15;
const GW_OWNER:u32=4;
const GWL_EXSTYLE:i32=-20;
const WS_EX_TOPMOST:u32=8;
const WS_EX_APPWINDOW:u32=0x0004_0000;

#[link(name="user32")]
extern "system"{
    fn GetActiveWindow()->HWND;
    fn GetWindow(window:HWND,related:u32)->HWND;
    fn GetWindowRect(window:HWND,rect:*mut RECT)->i32;
}

#[derive(Clone,Copy)]
enum Phase{
    Start,
    AwaitFirst(HWND),
    Minimize(HWND),
    Iconic(HWND),
    AwaitSecond(HWND),
    AwaitMove{hud:HWND,fixture:HWND,initial:Rect},
    AwaitLoss{hud:HWND,fixture:HWND},
    Detach(HWND),
    ConfirmUnexpectedLoss,
    Stop(HWND),
    ConfirmOff(HWND),
    Close(HWND),
    Complete,
}

#[derive(Clone,Copy)]
pub(super) struct Check{phase:Phase,fixtures:Option<(u32,u32)>,deadline:Instant}
impl Check{pub(super) fn completed(&self)->bool{matches!(self.phase,Phase::Complete)}}

pub(super) unsafe fn begin(w:HWND,fixtures:Option<(u32,u32)>){
    let deadline=Instant::now()+Duration::from_secs(if fixtures.is_some(){25}else{8});
    with(|s|s.hud_lifetime_check=Some(Check{phase:Phase::Start,fixtures,deadline}));
    if SetTimer(w,TIMER,220,null_mut())==0{fail(w,"HUD lifetime smoke could not start its timer.");}
}

unsafe fn current()->HWND{with(|s|s.hud).unwrap_or(null_mut())}
unsafe fn own_toggle(w:HWND){
    let button=with(|s|s.button).unwrap_or(null_mut());
    SendMessageW(w,0x0111,usize::from(TOGGLE),button as isize);
}
unsafe fn shows_without_activation(hud:HWND)->bool{
    if hud.is_null() || IsWindow(hud)==0 || IsWindowVisible(hud)==0 || IsIconic(hud)!=0 ||
        !GetWindow(hud,GW_OWNER).is_null() || GetForegroundWindow()==hud || GetActiveWindow()==hud {
        return false;
    }
    let ex=GetWindowLongPtrW(hud,GWL_EXSTYLE) as u32;
    let needed=OVERRIDE_STYLES|WS_EX_TOPMOST;
    // Query only our own normal HWND responses, not desktop input.
    ex&needed==needed && ex&WS_EX_APPWINDOW==0 &&
        SendMessageW(hud,0x0084,0,0)==-1 && // WM_NCHITTEST -> HTTRANSPARENT.
        SendMessageW(hud,0x0021,0,0)==3    // WM_MOUSEACTIVATE -> MA_NOACTIVATE.
}
unsafe fn enable_and_verify(w:HWND)->Option<HWND>{
    if !current().is_null(){return None;}
    let active=GetActiveWindow();
    let foreground=GetForegroundWindow();
    own_toggle(w);
    let hud=current();
    if GetActiveWindow()!=active || GetForegroundWindow()!=foreground || !shows_without_activation(hud){
        return None;
    }
    Some(hud)
}

unsafe fn fail(w:HWND,detail:&str){
    with(|s|s.error=Some(detail.into()));
    KillTimer(w,TIMER);
    DestroyWindow(w);
}
fn advance(phase:Phase){
    with(|s|if let Some(check)=&mut s.hud_lifetime_check{check.phase=phase;});
}

unsafe fn native_rect(w:HWND)->Option<Rect>{
    let mut r=RECT::default();
    (GetWindowRect(w,&mut r)!=0).then(||Rect::new(r.left,r.top,r.right.saturating_sub(r.left),r.bottom.saturating_sub(r.top)))
}
unsafe fn foreground_is_pid(pid:u32)->Option<HWND>{
    let window=GetForegroundWindow();
    let mut actual=0;
    if window.is_null() || GetWindowThreadProcessId(window,&mut actual)==0 || actual!=pid ||
        IsIconic(window)!=0 || IsWindowVisible(window)==0 {None}else{Some(window)}
}

unsafe fn follow_without_stealing(w:HWND,hud:HWND)->bool{
    let active=GetActiveWindow();
    let foreground=GetForegroundWindow();
    SendMessageW(w,0x0113,T_FOREGROUND,0); // Actual normal foreground timer handler.
    GetActiveWindow()==active && GetForegroundWindow()==foreground && current()==hud && shows_without_activation(hud)
}
// Optional combined source-fixture lane. These helpers are called only from
// the comparison smoke, never from ordinary CSV import or HUD processing.
pub(super) unsafe fn comparison_start(w:HWND)->Option<HWND>{
    if IsIconic(w)!=0 {None}else{enable_and_verify(w)}
}
pub(super) unsafe fn comparison_minimize(w:HWND,hud:HWND)->bool{
    if IsIconic(w)!=0 || !follow_without_stealing(w,hud){return false;}
    ShowWindow(w,7); // SW_SHOWMINNOACTIVE. Only our own dashboard is minimized.
    IsIconic(w)!=0 && follow_without_stealing(w,hud)
}
pub(super) unsafe fn comparison_restore(w:HWND,hud:HWND)->bool{
    if IsIconic(w)==0 || !follow_without_stealing(w,hud){return false;}
    let foreground=GetForegroundWindow();
    ShowWindow(w,4); // SW_SHOWNOACTIVATE; restore our dashboard before painting.
    IsIconic(w)==0 && GetForegroundWindow()==foreground && follow_without_stealing(w,hud)
}
unsafe fn verifies_follow(hud:HWND,window:HWND,pid:u32)->bool{
    if foreground_is_pid(pid)!=Some(window){return false;}
    let placement=work_rect(window).map(|r|hud_rect(r,dpi(window)));
    let matches=with(|s|s.target.as_ref().is_some_and(|t|t.window==window&&t.pid==pid)
        && s.placement==placement).unwrap_or_default();
    matches && placement.is_some() && native_rect(hud)==placement
}

unsafe fn idle_state(w:HWND)->bool{
    let Some(button)=with(|s|{
        (s.hud.is_null()&&s.target.is_none()&&s.placement.is_none()).then_some(s.button)
    }).flatten() else{return false;};
    let mut text=[0u16;128];
    let len=GetWindowTextW(button,text.as_mut_ptr(),text.len() as i32);
    let label=if len>0{String::from_utf16(&text[..len as usize]).ok()}else{None};
    // The test owns this window/timer. A positive KillTimer result would
    // prove the supposedly detached session still had an active poll.
    label.as_deref()==Some(super::copy().start)&&KillTimer(w,T_FOREGROUND)==0
}
unsafe fn stray_destroy_preserves(hud:HWND)->bool{
    // Hidden same-class window never adopted into State. Its real WM_NCDESTROY
    // must not detach the unrelated live HUD or clear the retained placement.
    let before=with(|s|s.placement).flatten();
    let stray=CreateWindowExW(OVERRIDE_STYLES|WS_EX_TOPMOST,utf16(HUD).as_ptr(),utf16("").as_ptr(),
        0x8000_0000,0,0,8,8,null_mut(),null_mut(),GetModuleHandleW(null_mut()),null_mut());
    if stray.is_null(){return false;}
    DestroyWindow(stray)!=0 && IsWindow(stray)==0 && current()==hud &&
        before.is_some() && with(|s|s.placement==before).unwrap_or_default()
}

pub(super) unsafe fn poll(w:HWND){
    let Some(check)=with(|s|s.hud_lifetime_check).flatten() else{return;};
    if Instant::now()>=check.deadline{
        let text=match check.phase{
            Phase::AwaitFirst(_)=>"HUD lifetime smoke did not observe fixture A in the real foreground.",
            Phase::AwaitSecond(_)=>"HUD lifetime smoke did not observe fixture B in the real foreground.",
            Phase::AwaitMove{..}=>"HUD lifetime smoke did not observe fixture B's native move.",
            Phase::AwaitLoss{..}=>"HUD lifetime smoke did not observe fixture B close and lose foreground.",
            _=>"HUD lifetime smoke timed out before normal closure.",
        };
        fail(w,text);return;
    }
    match check.phase{
        Phase::Start=>{
            if IsIconic(w)!=0 {fail(w,"HUD lifetime smoke dashboard was already minimized.");return;}
            let Some(hud)=enable_and_verify(w) else{
                fail(w,"HUD Start changed focus or did not show an independent tool window.");return;
            };
            advance(if check.fixtures.is_some(){Phase::AwaitFirst(hud)}else{Phase::Minimize(hud)});
        }
        Phase::AwaitFirst(hud)=>{
            let Some((a,_))=check.fixtures else{return;};
            let Some(window)=foreground_is_pid(a) else{return;};
            if !follow_without_stealing(w,hud) || !verifies_follow(hud,window,a){
                fail(w,"The normal HUD did not follow real fixture A without activation.");return;
            }
            advance(Phase::Minimize(hud));
        }
        Phase::Minimize(hud)=>{
            ShowWindow(w,7); // SW_SHOWMINNOACTIVE, only this process's dashboard.
            advance(Phase::Iconic(hud));
        }
        Phase::Iconic(hud)=>{
            if IsIconic(w)==0 || !follow_without_stealing(w,hud){
                fail(w,"HUD visibility or no-activation behavior was lost on minimize.");return;
            }
            if let Some((a,_))=check.fixtures{
                let Some(window)=foreground_is_pid(a) else{
                    fail(w,"Fixture A did not remain the true foreground after dashboard minimize.");return;
                };
                if !verifies_follow(hud,window,a){
                    fail(w,"Minimized dashboard stopped tracking true fixture A.");return;
                }
                advance(Phase::AwaitSecond(hud));
            }else{advance(Phase::Detach(hud));}
        }
        Phase::AwaitSecond(hud)=>{
            let Some((_,b))=check.fixtures else{return;};
            let Some(fixture)=foreground_is_pid(b) else{return;};
            if IsIconic(w)==0 || !follow_without_stealing(w,hud) || !verifies_follow(hud,fixture,b){
                fail(w,"Minimized dashboard did not follow true fixture B without activation.");return;
            }
            let Some(initial)=native_rect(fixture) else{fail(w,"Fixture B had no native rectangle.");return;};
            advance(Phase::AwaitMove{hud,fixture,initial});
        }
        Phase::AwaitMove{hud,fixture,initial}=>{
            let Some((_,b))=check.fixtures else{return;};
            if foreground_is_pid(b)!=Some(fixture){return;}
            let Some(moved)=native_rect(fixture) else{return;};
            if (moved.x,moved.y)==(initial.x,initial.y){return;}
            if IsIconic(w)==0 || !follow_without_stealing(w,hud) || !verifies_follow(hud,fixture,b){
                fail(w,"HUD did not retain the moved foreground target and expected monitor anchor.");return;
            }
            advance(Phase::AwaitLoss{hud,fixture});
        }
        Phase::AwaitLoss{hud,fixture}=>{
            let Some((_,b))=check.fixtures else{return;};
            // Closing the actual synthetic HWND proves target loss, rather
            // than merely reading a transient different foreground PID.
            if IsWindow(fixture)!=0 || foreground_is_pid(b).is_some(){return;}
            let before=with(|s|s.placement).flatten();
            if IsIconic(w)==0 || !follow_without_stealing(w,hud){
                fail(w,"HUD was hidden or activated on actual target loss.");return;
            }
            let no_stale_target=with(|s|s.target.as_ref().map_or_else(
                ||s.placement==before,|t|t.window!=fixture&&t.pid!=b)).unwrap_or_default();
            if !no_stale_target{fail(w,"HUD kept metadata for a destroyed target.");return;}
            advance(Phase::Detach(hud));
        }
        Phase::Detach(hud)=>{
            if !stray_destroy_preserves(hud){
                fail(w,"An unadopted HUD-class HWND cleared the active overlay.");return;
            }
            // Exercise the matching callback without going through Off.
            if DestroyWindow(hud)==0 || IsWindow(hud)!=0 || !idle_state(w){
                fail(w,"Unexpected HUD dismissal left stale state, caption or timer.");return;
            }
            advance(Phase::ConfirmUnexpectedLoss);
        }
        Phase::ConfirmUnexpectedLoss=>{
            SendMessageW(w,0x0113,T_FOREGROUND,0);
            if IsIconic(w)==0 || !idle_state(w){fail(w,"A late event revived a dismissed HUD.");return;}
            if let Some(hud)=enable_and_verify(w){advance(Phase::Stop(hud));}
            else{fail(w,"HUD could not be explicitly restarted after unexpected dismissal.");}
        }
        Phase::Stop(hud)=>{
            own_toggle(w);
            if IsWindow(hud)!=0 || !idle_state(w){
                fail(w,"HUD Off did not destroy the live tool window and release state.");return;
            }
            advance(Phase::ConfirmOff(hud));
        }
        Phase::ConfirmOff(former)=>{
            SendMessageW(w,0x0113,T_FOREGROUND,0);
            if IsIconic(w)==0 || !idle_state(w) || IsWindow(former)!=0{
                fail(w,"A late follow event recreated the explicitly disabled HUD.");return;
            }
            if let Some(hud)=enable_and_verify(w){advance(Phase::Close(hud));}
            else{fail(w,"Explicit HUD restart failed or activated a window while minimized.");}
        }
        Phase::Close(hud)=>{
            KillTimer(w,TIMER);
            if IsIconic(w)==0 || current()!=hud || !shows_without_activation(hud){
                fail(w,"HUD was not independently visible before dashboard close.");return;
            }
            SendMessageW(w,0x0010,0,0); // Normal WM_CLOSE -> dashboard WM_DESTROY.
            if IsWindow(w)!=0 || IsWindow(hud)!=0 || !current().is_null(){
                with(|s|s.error=Some("Dashboard close left an application window or HUD handle.".into()));
                if IsWindow(hud)!=0{DestroyWindow(hud);}
                if IsWindow(w)!=0{DestroyWindow(w);}
            }else{advance(Phase::Complete);}
        }
        Phase::Complete=>{},
    }
}
