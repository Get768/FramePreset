//! Native window lifecycle. The HUD only reads system counters and foreground owner metadata.
mod ffi;
mod csv_file;
mod csv_ui;
mod compare_ui;
mod steam_ui;
mod preset_ui;
mod preferences;
mod hud_lifetime;

pub(crate) use compare_ui::Fixture as ComparisonFixture;

use self::ffi::*;
use crate::{design::{self, palette as p, Rect, Rgb}, model::{self, Counters}, i18n};
use std::{cell::RefCell, io, mem::{size_of, zeroed}, ptr::{null, null_mut}, time::Instant};

#[cfg(not(target_arch = "x86_64"))]
compile_error!("This audited Win32 preview is Windows x64 only.");

const APP: &str = "FramePreset.Rust.Main";
const HUD: &str = "FramePreset.Rust.Hud";
const TOGGLE: u16 = 101;
const LANGUAGE: u16 = 102;
const OVERRIDE_STYLES: u32 = 0x0800_0000 | 0x0008_0000 | 0x0000_0080 | 0x0000_0020;
const WM_PAINT: u32 = 15;
const WM_TIMER: u32 = 0x0113;
const WM_TOGGLE_TEST: u32 = 0x8001;
const T_SENSOR: usize = 1;
const T_FOREGROUND: usize = 2;
const T_MOTION: usize = 3;
const T_SMOKE: usize = 4;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_NOZORDER: u32 = 0x0004;

#[derive(Clone, Debug)]
struct Target { window: HWND, pid:u32, display: String }
struct State {
    main: HWND,
    button: HWND,
    selector: HWND,
    language:usize,
    hud: HWND,
    hud_lifetime_check:Option<hud_lifetime::Check>,
    target: Option<Target>,
    placement: Option<Rect>,
    cpu: Option<u8>,
    ram: Option<u8>,
    past: Option<Counters>,
    motion: Option<Instant>,
    allow_motion: bool,
    error: Option<String>,
    smoke: bool,
    fixture_focus: Option<(u32,u32,bool)>,
    csv:csv_ui::Pane,
    comparison:compare_ui::Pane,
    steam:steam_ui::Pane,
    preset:preset_ui::Pane,
    preferences:Option<preferences::Store>,
    preference_error:bool,
}

impl State {
    fn new(allow_motion: bool, smoke: bool, language:usize, fixtures:Option<(u32,u32)>, preferences:Option<preferences::Store>) -> Self {
        Self { main: null_mut(), button: null_mut(), selector:null_mut(),language,hud: null_mut(), hud_lifetime_check:None, target: None,
               placement: None, cpu: None, ram: None, past: None, motion: None,
               allow_motion, error: None, smoke, fixture_focus:fixtures.map(|(a,b)|(a,b,false)), csv:csv_ui::Pane::default(), comparison:compare_ui::Pane::default(), steam:steam_ui::Pane::default(), preset:preset_ui::Pane::default(), preferences, preference_error:false }
    }
}

thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|slot| slot.borrow_mut().as_mut().map(f))
}
fn utf16(value: &str) -> Vec<u16> { value.encode_utf16().chain([0]).collect() }
fn os_error(label: &str) -> String { format!("{label}: {}", io::Error::last_os_error()) }

fn copy()->i18n::Copy { i18n::copy(with(|s|s.language).unwrap_or(0)) }

unsafe fn system_language()->usize {
    let (mut count,mut length)=(0,0);
    if GetUserPreferredUILanguages(8,&mut count,null_mut(),&mut length)!=0 && (2..=4096).contains(&length) {
        let mut wide=vec![0u16;length as usize];
        if GetUserPreferredUILanguages(8,&mut count,wide.as_mut_ptr(),&mut length)!=0 {
            let names=wide.split(|v|*v==0).filter(|s|!s.is_empty())
                .map(String::from_utf16_lossy).collect::<Vec<_>>();
            return i18n::best(names.iter().map(String::as_str));
        }
    }
    0
}

pub fn open(smoke:bool,preferred:Option<usize>,fixtures:Option<(u32,u32)>,csv_smoke:Option<String>,
            steam_smoke:Option<std::path::PathBuf>,preset_smoke:bool,csv_export_smoke:bool,hud_lifetime_smoke:bool,
            lifetime_fixtures:Option<(u32,u32)>,comparison:Option<ComparisonFixture>)->Result<(),String>{
    let store=if smoke{None}else{preferences::Store::production()};
    open_impl(smoke,preferred,fixtures,csv_smoke,steam_smoke,preset_smoke,csv_export_smoke,
              hud_lifetime_smoke,lifetime_fixtures,comparison,store,None)
}

struct PreferenceCheck {
    #[cfg(test)] change:Option<usize>,
    #[cfg(test)] expected:usize,
}
fn open_impl(smoke:bool,preferred:Option<usize>,fixtures:Option<(u32,u32)>,csv_smoke:Option<String>,
             steam_smoke:Option<std::path::PathBuf>,preset_smoke:bool,csv_export_smoke:bool,hud_lifetime_smoke:bool,
             lifetime_fixtures:Option<(u32,u32)>,comparison:Option<ComparisonFixture>,store:Option<preferences::Store>,
             preferences_check:Option<PreferenceCheck>)->Result<(),String>{
    // All HWNDs and GDI resources below belong to this UI thread. RefCell borrows
    // are released before any call which can synchronously re-enter the window proc.
    unsafe {
        SetProcessDPIAware();
        let mut animation = 0i32;
        // SPI_GETCLIENTAREAANIMATION; default to no motion if the query fails.
        let allow_motion = SystemParametersInfoW(0x1042, 0,
            (&mut animation as *mut i32).cast(), 0) != 0 && animation != 0 && !smoke;
        let system=if preferences_check.is_some(){0}else{system_language()};
        let language=crate::prefs_model::choose(preferred,store.as_ref().and_then(preferences::Store::load),system);
        STATE.with(|cell| *cell.borrow_mut()=Some(State::new(allow_motion,smoke,language,fixtures,store)));
        let instance = GetModuleHandleW(null());
        if instance.is_null() { return Err(os_error("Could not load application instance")); }
        register(APP, main_proc, instance)?;
        register(HUD, hud_proc, instance)?;
        let scale=GetDpiForSystem().max(96);
        let width=design::px(1080,scale);
        let height=design::px(674,scale);
        let (width,height)=work_rect(null_mut()).map_or((width,height),|a|(
            width.min(a.w.saturating_sub(40).max(1)),height.min(a.h.saturating_sub(40).max(1))));
        let w = CreateWindowExW(0, utf16(APP).as_ptr(), utf16(copy().title).as_ptr(),
            0x00CA_0000, i32::MIN, i32::MIN, width, height, null_mut(), null_mut(), instance, null_mut());
        if w.is_null() { return Err(os_error("Could not create FramePreset window")); }
        with(|s| s.main = w);
        let b = CreateWindowExW(0, utf16("BUTTON").as_ptr(), utf16(copy().start).as_ptr(),
            0x5001_000B, 0, 0, 10, 10, w, TOGGLE as usize as Handle, instance, null_mut());
        if b.is_null() { DestroyWindow(w); return Err(os_error("Could not create overlay control")); }
        with(|s|s.button=b);
        let selector=CreateWindowExW(0,utf16("COMBOBOX").as_ptr(),utf16("").as_ptr(),
            0x5021_0003,0,0,110,110,w,LANGUAGE as usize as Handle,instance,null_mut());
        if selector.is_null() { DestroyWindow(w); return Err(os_error("Could not create language selector")); }
        SendMessageW(selector,0x0030,GetStockObject(17) as usize,1);
        for &(_,name) in &i18n::LOCALES[..i18n::SHIPPED] {
            let words=utf16(name);
            if SendMessageW(selector,0x0143,0,words.as_ptr() as isize)<0 {
                DestroyWindow(w); return Err("Could not populate languages.".into());
            }
        }
        SendMessageW(selector,0x014E,language,0);
        with(|s|s.selector=selector);
        if let Err(error)=csv_ui::setup(w,instance).and_then(|_|steam_ui::setup(w,instance)).and_then(|_|preset_ui::setup(w,instance)).and_then(|_|compare_ui::setup(w,instance)) {DestroyWindow(w);return Err(error);}
        layout_control(w);
        tick_metrics();
        if SetTimer(w, T_SENSOR, 1000, null_mut()) == 0 {
            DestroyWindow(w);
            return Err(os_error("Could not start system sampling timer"));
        }
        ShowWindow(w, 5);
        UpdateWindow(w); // The interface is ready before any decorative pulse.
        #[cfg(test)]
        if let Some(check)=preferences_check{
            if let Some(change)=check.change{
                SendMessageW(selector,0x014E,change,0);
                SendMessageW(w,0x0111,usize::from(LANGUAGE)|(1usize<<16),selector as isize);
                UpdateWindow(w);
            }
            let validated=with(|s|s.language==check.expected&&!s.preference_error).unwrap_or_default()
                && SendMessageW(selector,0x0147,0,0)==check.expected as isize && IsWindowVisible(w)!=0;
            DestroyWindow(w);
            STATE.with(|cell|cell.borrow_mut().take());
            return if validated{Ok(())}else{Err("Native language state or persistence check failed.".into())};
        }
        if let Some((first,_))=fixtures.or(lifetime_fixtures) {
            // Exact test-only fixture, and only while our test window owns the foreground.
            if GetForegroundWindow()==w { AllowSetForegroundWindow(first); }
        }
        if allow_motion && SetTimer(w, T_MOTION, design::FRAME_TIMER_MS, null_mut()) != 0 {
            with(|s| s.motion = Some(Instant::now()));
        }
        let compare_smoke=comparison.is_some();
        if preset_smoke {preset_ui::smoke(w);}
        else if let Some(path)=steam_smoke {steam_ui::start(w,Some(path),true);}
        else if let Some(path)=csv_smoke {csv_ui::start(w,path,None,true);}
        else if csv_export_smoke {csv_ui::start_export_smoke(w);}
        else if let Some(input)=comparison {compare_ui::start_smoke(w,input);}
        else if hud_lifetime_smoke {hud_lifetime::begin(w,lifetime_fixtures);}
        else if smoke && PostMessageW(w, WM_TOGGLE_TEST, 0, 0) == 0 {
            DestroyWindow(w);
            return Err(os_error("Could not schedule GUI smoke action"));
        }
        let mut message: MSG = zeroed();
        loop {
            let code = GetMessageW(&mut message, null_mut(), 0, 0);
            if code < 0 { return Err(os_error("Message loop failed")); }
            if code == 0 { break; }
            if message.message == 0x0100 { cancel_motion(w); }
            if steam_ui::details_key(w, &message) { continue; }
            if IsDialogMessageW(w, &mut message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let state = STATE.with(|cell| cell.borrow_mut().take());
        if hud_lifetime_smoke && !state.as_ref().is_some_and(|s|s.hud_lifetime_check.as_ref().is_some_and(hud_lifetime::Check::completed)){
            return Err(state.and_then(|s|s.error).unwrap_or_else(||"HUD lifetime smoke closed before all required phases.".into()));
        }
        if compare_smoke && !state.as_ref().is_some_and(|s|s.comparison.completed_smoke()){
            return Err(state.and_then(|s|s.error).unwrap_or_else(||"Comparison smoke closed before all required checks.".into()));
        }
        state.filter(|s|s.smoke).and_then(|s| s.error).map_or(Ok(()), Err)
    }
}

unsafe fn register(name: &str, proc: Proc, instance: Handle) -> Result<(), String> {
    let name = utf16(name);
    let class = WNDCLASS { style: 0, callback: Some(proc), cls_extra: 0, wnd_extra: 0, instance,
        icon: null_mut(), cursor: LoadCursorW(null_mut(), 32512usize as *const u16),
        background: null_mut(), menu: null(), name: name.as_ptr() };
    if RegisterClassW(&class) == 0 { Err(os_error("Could not register window")) } else { Ok(()) }
}

pub fn report_error(error: &str) {
    // This is the app's own startup error, never a request to elevate.
    unsafe { MessageBoxW(null_mut(), utf16(error).as_ptr(), utf16("FramePreset").as_ptr(), 0x10); }
}

unsafe extern "system" fn main_proc(w: HWND, msg: u32, a: usize, b: isize) -> isize {
    match msg {
        WM_PAINT => paint_main(w),
        0x0014 => return 1, // WM_ERASEBKGND; WM_PAINT owns the whole surface.
        0x0005 | 0x02E0 => { layout_control(w); InvalidateRect(w, null(), 0); }
        0x0111 if a as u16 == TOGGLE => {
            cancel_motion(w);
            if let Err(detail) = toggle(w) { with(|s| s.error = Some(detail)); }
            InvalidateRect(w, null(), 0);
        }
        0x0111 if (matches!(a as u16,preset_ui::RUN|preset_ui::BACK) && (a>>16) as u16==0)
            || (a as u16==preset_ui::CHOICE && (a>>16) as u16==1) => {
            cancel_motion(w);
            preset_ui::command(w,a as u16);
        }
        0x0111 if (matches!(a as u16,steam_ui::NAV|steam_ui::SCAN|steam_ui::PICK|steam_ui::BACK|steam_ui::GAME_EXE|steam_ui::FOLDER|preset_ui::OPEN) && (a>>16) as u16==0)
            || (a as u16==steam_ui::LIST && (a>>16) as u16==1) => {
            cancel_motion(w);
            steam_ui::command(w,a as u16);
        }
        0x0111 if a as u16==steam_ui::LIST && (a>>16) as u16==2 => {
            cancel_motion(w);
            steam_ui::open_details(w);
        }
        0x0111 if compare_ui::is_button(a as u16) && (a>>16) as u16==0 => {
            cancel_motion(w);
            compare_ui::command(w,a as u16);
        }
        0x0111 if matches!(a as u16,csv_ui::OPEN|csv_ui::BACK|csv_ui::RETRY|csv_ui::EXPORT) && (a>>16) as u16==0 => {
            cancel_motion(w);
            csv_ui::command(w,a as u16);
        }
        0x0111 if a as u16==LANGUAGE && (a>>16) as u16==1 => {
            cancel_motion(w);
            let selector=with(|s|s.selector).unwrap_or(null_mut());
            if !selector.is_null() {
                let selected=SendMessageW(selector,0x0147,0,0) as usize;
                if selected<i18n::SHIPPED { select_language(w,selected); }
            }
        }
        0x0201 => { cancel_motion(w); return DefWindowProcW(w,msg,a,b); }
        0x002B if (matches!(a as u16,TOGGLE|csv_ui::OPEN|csv_ui::BACK|csv_ui::RETRY|csv_ui::EXPORT|steam_ui::NAV|steam_ui::SCAN|steam_ui::PICK|steam_ui::BACK|steam_ui::GAME_EXE|steam_ui::FOLDER|preset_ui::OPEN|preset_ui::RUN|preset_ui::BACK) || compare_ui::is_button(a as u16)) && b!=0 => { paint_button(w, &*(b as *const DRAWITEM)); return 1; }
        WM_TIMER => match a {
            T_MOTION => tick_motion(w),
            T_SENSOR => {
                if IsIconic(w) == 0 || with(|s| !s.hud.is_null()).unwrap_or_default() { tick_metrics(); }
            }
            T_FOREGROUND => follow(w),
            preset_ui::TIMER=>preset_ui::poll(w),
            preset_ui::SMOKE=>preset_ui::finish_smoke(w),
            steam_ui::TIMER=>steam_ui::poll(w),
            steam_ui::DEADLINE=>steam_ui::fail(w),
            csv_ui::TIMER=>csv_ui::poll(w),
            csv_ui::DEADLINE=>csv_ui::fail_smoke(w),
            compare_ui::TIMER=>compare_ui::poll(w),
            compare_ui::DEADLINE=>compare_ui::fail_smoke(w),
            T_SMOKE => conclude_smoke(w,with(|s|s.fixture_focus.is_some()).unwrap_or_default()),
            hud_lifetime::TIMER=>hud_lifetime::poll(w),
            _ => {}
        },
        WM_TOGGLE_TEST => {
            if with(|s| s.smoke).unwrap_or_default() {
                let ms=if with(|s|s.fixture_focus.is_some()).unwrap_or_default(){16000}else{800};
                if PostMessageW(w,0x0111,TOGGLE.into(),0)==0 || SetTimer(w,T_SMOKE,ms,null_mut())==0 {
                    with(|s| s.error=Some("Could not start GUI smoke.".into()));
                    DestroyWindow(w);
                }
            }
        }
        0x0002 => {
            // No child callback may write back to the closing dashboard.
            with(|s|if s.main==w{s.main=null_mut();});
            close_hud(w);
            KillTimer(w, T_SENSOR); KillTimer(w, T_MOTION); KillTimer(w,T_SMOKE);
            KillTimer(w,hud_lifetime::TIMER);
            KillTimer(w,csv_ui::TIMER); KillTimer(w,csv_ui::DEADLINE);
            KillTimer(w,compare_ui::TIMER); KillTimer(w,compare_ui::DEADLINE);
            KillTimer(w,steam_ui::TIMER); KillTimer(w,steam_ui::DEADLINE);
            KillTimer(w,preset_ui::TIMER); KillTimer(w,preset_ui::SMOKE);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(w,msg,a,b),
    }
    0
}

unsafe extern "system" fn hud_proc(w: HWND, msg: u32, a: usize, b: isize) -> isize {
    match msg {
        WM_PAINT => { paint_hud(w); 0 }
        0x0014 => 1,
        0x0084 => -1, // HTTRANSPARENT, in addition to the layered transparent style.
        0x0021 => 3,  // MA_NOACTIVATE.
        0x0082 => { // WM_NCDESTROY, including unexpected independent dismissal.
            forget_destroyed_hud(w);
            DefWindowProcW(w,msg,a,b)
        }
        _ => DefWindowProcW(w,msg,a,b),
    }
}

unsafe fn cancel_motion(w: HWND) {
    if with(|s| s.motion.take().is_some()).unwrap_or_default() {
        KillTimer(w,T_MOTION);
        InvalidateRect(w,null(),0);
    }
}
unsafe fn tick_motion(w: HWND) {
    let active=with(|s| s.motion.map(|t| design::startup_frame(t.elapsed().as_millis() as u64,s.allow_motion,false).active))
        .flatten().unwrap_or_default();
    if !active || IsIconic(w)!=0 { cancel_motion(w); }
    else {
        let c=client(w); let rect=RECT {left:0,top:0,right:c.right,bottom:dp(w,66)};
        InvalidateRect(w,&rect,0);
    }
}

#[cfg(test)]
fn test_preference_window(store:preferences::Store,change:Option<usize>,expected:usize)->Result<(),String>{
    open_impl(true,None,None,None,None,false,false,false,None,None,Some(store),Some(PreferenceCheck{change,expected}))
}

unsafe fn select_language(w:HWND,language:usize) {
    // Programmatic startup selection uses CB_SETCURSEL without CBN_SELCHANGE.
    // Only the explicit choice event reaches this write path.
    let store=with(|s|s.preferences.clone()).flatten();
    let failed=store.as_ref().is_none_or(|file|file.save(language).is_err());
    with(|s|s.preference_error=failed);
    let (button,hud)=with(|s|{s.language=language;(s.button,s.hud)}).unwrap_or((null_mut(),null_mut()));
    let c=copy();
    SetWindowTextW(w,utf16(c.title).as_ptr());
    csv_ui::relabel();
    compare_ui::relabel();
    steam_ui::relabel();
    preset_ui::relabel();
    if !button.is_null() {
        SetWindowTextW(button,utf16(if hud.is_null(){c.start}else{c.stop}).as_ptr());
        InvalidateRect(button,null(),0);
    }
    if !hud.is_null() { InvalidateRect(hud,null(),0); }
    InvalidateRect(w,null(),0);
}

unsafe fn conclude_smoke(w: HWND, timed_out:bool) {
    KillTimer(w,T_SMOKE);
    let (hud,metrics)=with(|s|(s.hud,s.ram.is_some())).unwrap_or((null_mut(),false));
    let styles=if hud.is_null(){0}else{GetWindowLongPtrW(hud,-20) as u32};
    if timed_out || hud.is_null() || IsWindowVisible(hud)==0 || GetForegroundWindow()==hud
        || styles & OVERRIDE_STYLES != OVERRIDE_STYLES || !metrics {
        with(|s|s.error=Some(if timed_out { "Did not observe both nominated foreground fixtures." }
            else { "HUD smoke did not observe the expected client/styles and RAM reading." }.into()));
    }
    if !hud.is_null() { let _=toggle(w); }
    DestroyWindow(w);
}

unsafe fn toggle(w: HWND) -> Result<(), String> {
    if with(|s| !s.hud.is_null()).unwrap_or_default() { close_hud(w); }
    else {
        let instance=GetModuleHandleW(null());
        // A popup owned by the dashboard is hidden whenever the owner is
        // minimized. Keep this opt-in HUD unowned; TOOLWINDOW and NOACTIVATE
        // keep it out of the taskbar/Alt+Tab. WM_DESTROY still calls close_hud.
        let hud=CreateWindowExW(OVERRIDE_STYLES | 8, utf16(HUD).as_ptr(), utf16("FramePreset HUD").as_ptr(),
            0x8000_0000,0,0,320,118,null_mut(),null_mut(),instance,null_mut());
        if hud.is_null() { return Err(os_error("Could not create the overlay")); }
        if SetLayeredWindowAttributes(hud,0,246,2)==0 || SetTimer(w,T_FOREGROUND,250,null_mut())==0 {
            DestroyWindow(hud); return Err(os_error("Could not configure the overlay"));
        }
        with(|s| { s.hud=hud; s.error=None; });
        if follow_hud(w,hud).is_err() { close_hud(w); return Err("Could not position the overlay without activating it.".into()); }
        ShowWindow(hud,4); // SW_SHOWNOACTIVATE.
        UpdateWindow(hud);
    }
    let choice=with(|s|(s.button,!s.hud.is_null())).unwrap_or((null_mut(),false));
    if !choice.0.is_null() {
        SetWindowTextW(choice.0,utf16(if choice.1 { copy().stop } else { copy().start }).as_ptr());
        InvalidateRect(choice.0,null(),0);
    }
    Ok(())
}

fn detach_hud(s:&mut State)->(HWND,HWND,HWND){
    let h=std::mem::replace(&mut s.hud,null_mut());
    s.target=None;s.placement=None;
    (h,s.main,s.button)
}
unsafe fn refresh_hud_off(main:HWND,button:HWND){
    if !main.is_null() && IsWindow(main)!=0 && !button.is_null() && IsWindow(button)!=0{
        SetWindowTextW(button,utf16(copy().start).as_ptr());
        InvalidateRect(button,null(),0);
        InvalidateRect(main,null(),0);
    }
}
unsafe fn forget_destroyed_hud(destroyed:HWND){
    // WM_NCDESTROY is delivered on the owning UI thread. A failed/stray
    // popup (or the explicit Off path, which already detaches) is ignored.
    let adoption=with(|s|{
        if !destroyed.is_null() && s.hud==destroyed{Some(detach_hud(s))}else{None}
    }).flatten();
    if let Some((_,main,button))=adoption{
        if !main.is_null() && IsWindow(main)!=0{
            KillTimer(main,T_FOREGROUND);
            refresh_hud_off(main,button);
        }
    }
}
unsafe fn close_hud(w: HWND) {
    KillTimer(w,T_FOREGROUND);
    if let Some((hud,main,button))=with(detach_hud){
        // No State borrow spans DestroyWindow; the resulting callback cannot
        // clear a replacement, report a second dismissal, or destroy twice.
        if !hud.is_null(){DestroyWindow(hud);}
        refresh_hud_off(main,button);
    }
}

unsafe fn follow(w: HWND) {
    let hud=with(|s|s.hud).unwrap_or(null_mut());
    if !hud.is_null() {
        if let Err(error)=follow_hud(w,hud) {
            close_hud(w);
            with(|s| s.error=Some(error));
            InvalidateRect(w,null(),0);
        } else {
            let passed=with(|s|{
                let pid=s.target.as_ref().map(|t|t.pid);
                let Some((first,second,seen_first))=s.fixture_focus else {return false;};
                if seen_first && pid==Some(second) { return true; }
                if pid==Some(first) { s.fixture_focus=Some((first,second,true)); }
                false
            }).unwrap_or_default();
            if passed { conclude_smoke(w,false); }
        }
    }
}

unsafe fn follow_hud(w: HWND, hud: HWND) -> Result<(),String> {
    let target=foreground();
    let current=target.as_ref().map(|t|t.window);
    let (old,changed)=with(|s|{
        let changed=s.target.as_ref().map(|t|(&t.display,t.window))!=target.as_ref().map(|t|(&t.display,t.window));
        s.target=target;
        (s.placement,changed)
    }).unwrap_or((None,false));
    let rect=if let Some(window)=current {
        work_rect(window).map(|a|model::hud_rect(a,dpi(window)))
    } else { None }.or(old).or_else(||work_rect(w).map(|a|model::hud_rect(a,dpi(w))));
    if let Some(place)=rect {
        if old!=Some(place) {
            if SetWindowPos(hud,(-1isize) as HWND,place.x,place.y,place.w,place.h,SWP_NOACTIVATE)==0 {
                return Err(os_error("Overlay reposition failed"));
            }
            with(|s|if s.hud==hud{s.placement=Some(place);});
        }
    } else { return Err("No display work area was available.".into()); }
    if changed && with(|s|s.hud==hud).unwrap_or_default() { InvalidateRect(hud,null(),0); InvalidateRect(w,null(),0); }
    Ok(())
}

unsafe fn work_rect(w: HWND) -> Option<Rect> {
    let monitor=MonitorFromWindow(w,if w.is_null(){1}else{2});
    if monitor.is_null() { return None; }
    let mut m: MONITOR=zeroed();
    m.size=size_of::<MONITOR>() as u32;
    if GetMonitorInfoW(monitor,&mut m)==0 { return None; }
    let r=m.work;
    Some(Rect::new(r.left,r.top,r.right-r.left,r.bottom-r.top))
}
unsafe fn foreground() -> Option<Target> {
    let w=GetForegroundWindow();
    if w.is_null() || w==GetShellWindow() || w==GetDesktopWindow()
        || IsWindowVisible(w)==0 || IsIconic(w)!=0 { return None; }
    let mut pid=0u32;
    if GetWindowThreadProcessId(w,&mut pid)==0 || pid<=4 || pid==std::process::id() { return None; }
    let mut kind=[0u16;96];
    let len=GetClassNameW(w,kind.as_mut_ptr(),kind.len() as i32);
    let kind=String::from_utf16_lossy(&kind[..len.max(0) as usize]).to_ascii_lowercase();
    if matches!(kind.as_str(),"progman"|"workerw"|"shell_traywnd"|"shell_secondarytraywnd"|"#32768"|"taskswitchwnd") { return None; }
    // Query only the executable basename. No title, memory read or extra rights.
    let process=OpenProcess(0x1000,0,pid);
    if process.is_null() { return None; }
    let mut buffer=[0u16;2048];
    let mut len=buffer.len() as u32;
    let found=QueryFullProcessImageNameW(process,0,buffer.as_mut_ptr(),&mut len)!=0;
    CloseHandle(process);
    let mut current_pid=0;
    if GetForegroundWindow()!=w || GetWindowThreadProcessId(w,&mut current_pid)==0 || current_pid!=pid { return None; }
    let exe=if found {
        String::from_utf16_lossy(&buffer[..len as usize]).rsplit(['\\','/']).next()
            .unwrap_or("").chars().take(100).collect::<String>()
    } else { String::new() };
    if matches!(exe.to_ascii_lowercase().as_str(),"shellexperiencehost.exe"|"startmenuexperiencehost.exe"|"searchhost.exe"|"lockapp.exe") { return None; }
    Some(Target { window:w, pid, display: if exe.is_empty() { format!("PID {pid}") } else { exe } })
}
unsafe fn tick_metrics() {
    let (mut idle,mut kernel,mut user)=(FILETIME::default(),FILETIME::default(),FILETIME::default());
    let counters=(GetSystemTimes(&mut idle,&mut kernel,&mut user)!=0).then(||
        Counters { idle:idle.ticks(),kernel:kernel.ticks(),user:user.ticks() });
    let mut mem: MEM=zeroed();
    mem.size=size_of::<MEM>() as u32;
    let ram=(GlobalMemoryStatusEx(&mut mem)!=0).then(||model::ram_percent(mem.physical_total,mem.physical_avail)).flatten();
    let changed=with(|s|{
        let cpu=counters.zip(s.past).and_then(|(now,before)| model::cpu_percent(before,now));
        let changed=cpu!=s.cpu || ram!=s.ram;
        s.past=counters; s.cpu=cpu; s.ram=ram;
        (changed,s.main,s.hud)
    });
    if let Some((true,main,hud))=changed {
        if !main.is_null() && IsIconic(main)==0 { InvalidateRect(main,null(),0); }
        if !hud.is_null() { InvalidateRect(hud,null(),0); }
    }
}

unsafe fn dpi(w: HWND) -> u32 { GetDpiForWindow(w).max(96) }
unsafe fn dp(w: HWND, value:i32)->i32 { design::px(value,dpi(w)) }
unsafe fn client(w: HWND)->RECT { let mut r=RECT::default(); GetClientRect(w,&mut r); r }
unsafe fn logical(w: HWND)->design::ShellLayout {
    let c=client(w); let scale=dpi(w) as i32;
    design::shell_layout(c.right.saturating_mul(96)/scale,c.bottom.saturating_mul(96)/scale)
}
unsafe fn layout_control(w: HWND) {
    let (b,selector)=with(|s| (s.button,s.selector)).unwrap_or((null_mut(),null_mut()));
    if b.is_null() { return; }
    let layout=logical(w);
    let r=layout.hero;
    SetWindowPos(b,null_mut(),dp(w,r.x+18),dp(w,r.y+112),dp(w,192.min((r.w-36).max(1))),dp(w,design::CONTROL_H),
                 SWP_NOACTIVATE | SWP_NOZORDER);
    if !selector.is_null() {
        SetWindowPos(selector,null_mut(),dp(w,layout.header.right()-134),dp(w,22),dp(w,108),dp(w,160),
                     SWP_NOACTIVATE | SWP_NOZORDER);
    }
    csv_ui::layout(w);
    steam_ui::layout(w);
    preset_ui::layout(w);
    compare_ui::layout(w);
}

unsafe fn rect_pixels(r: Rect, scale: u32) -> RECT {
    RECT { left:design::px(r.x,scale), top:design::px(r.y,scale),
           right:design::px(r.right(),scale), bottom:design::px(r.bottom(),scale) }
}
unsafe fn fill(dc: HDC, area: RECT, color: Rgb) {
    let brush=CreateSolidBrush(color.colorref());
    if !brush.is_null() { FillRect(dc,&area,brush); DeleteObject(brush); }
}
unsafe fn block(dc:HDC,r:Rect,scale:u32,color:Rgb) { fill(dc,rect_pixels(r,scale),color); }
unsafe fn card(dc:HDC,r:Rect,scale:u32,color:Rgb,radius:i32) {
    if r.w<=0 || r.h<=0 { return; }
    let area=rect_pixels(r,scale);
    let b=CreateSolidBrush(color.colorref());
    if b.is_null() { return; }
    let previous_brush=SelectObject(dc,b);
    let previous_pen=SelectObject(dc,GetStockObject(8)); // NULL_PEN, owned by Windows.
    let diameter=design::px(radius*2,scale);
    RoundRect(dc,area.left,area.top,area.right,area.bottom,diameter,diameter);
    if !previous_pen.is_null() { SelectObject(dc,previous_pen); }
    if !previous_brush.is_null() { SelectObject(dc,previous_brush); }
    DeleteObject(b);
}
unsafe fn mark(dc:HDC,d:u32,pulse:f32) {
    let gold=p::ACCENT.mix(p::ACCENT_HOVER,pulse);
    let pen=CreatePen(0,design::px(2,d).max(1),gold.colorref());
    if pen.is_null() { return; }
    let prior=SelectObject(dc,pen);
    for line in [&[(6,11),(6,5),(15,5)][..], &[(18,13),(18,19),(9,19)][..],
                 &[(5,15),(9,15),(12,9),(15,13),(19,13)][..]] {
        if let Some((head,tail))=line.split_first() {
            MoveToEx(dc,design::px(head.0+15,d),design::px(head.1+16,d),null_mut());
            for &(x,y) in tail { LineTo(dc,design::px(x+15,d),design::px(y+16,d)); }
        }
    }
    if !prior.is_null() { SelectObject(dc,prior); }
    DeleteObject(pen);
}
unsafe fn text(dc:HDC,r:Rect,scale:u32,label:&str,size:i32,strong:bool,color:Rgb,center:bool) {
    let mut area=rect_pixels(r,scale);
    let family=utf16("Segoe UI");
    let font=CreateFontW(-design::px(size,scale),0,0,0,if strong { 650 } else {400},0,0,0,1,0,0,5,0,family.as_ptr());
    let previous=if font.is_null() { null_mut() } else { SelectObject(dc,font) };
    SetBkMode(dc,1);
    SetTextColor(dc,color.colorref());
    let mut words=utf16(label);
    DrawTextW(dc,words.as_mut_ptr(),-1,&mut area,0x8824|if center {1} else {0});
    if !font.is_null() {
        if !previous.is_null() && previous as isize != -1 { SelectObject(dc,previous); }
        DeleteObject(font);
    }
}
fn datum(value:Option<u8>)->String { value.map_or_else(||"—".into(),|x|format!("{x}%")) }
unsafe fn paint_main(w: HWND) {
    let mut ps: PAINT=zeroed();
    let dc=BeginPaint(w,&mut ps);
    if dc.is_null() { return; }
    let c=client(w);
    let d=dpi(w);
    let l=logical(w);
    let Some((on, cpu,ram,target,pulse,error))=with(|s|(
        !s.hud.is_null(),s.cpu,s.ram,s.target.as_ref().map(|t|t.display.clone()),
        s.motion.map_or(0.0,|t|design::startup_frame(t.elapsed().as_millis() as u64,s.allow_motion,false).pulse),
        s.error.clone())) else { EndPaint(w,&ps); return; };
    let c0=copy();
    let t=|r:Rect,str_:&str,size:i32,strong:bool,col:Rgb|text(dc,r,d,str_,size,strong,col,false);
    fill(dc,c,p::CANVAS);
    block(dc,l.sidebar,d,p::SIDEBAR);
    block(dc,l.header,d,p::PANEL_INSET);
    mark(dc,d,pulse);
    t(Rect::new(49,16,146,34),if l.compact {"FP"} else {"FramePreset"},16,true,p::TEXT);
    if !l.compact {
        block(dc,Rect::new(12,82,184,39),d,p::ACCENT_WASH);
        block(dc,Rect::new(12,82,3,39),d,p::ACCENT);
        t(Rect::new(22,87,165,27),c0.overview,13,true,p::ACCENT);
    }
    t(Rect::new(l.header.x+20,12,l.header.w-150,39),c0.header,13,true,p::MUTED);
    if with(|s|s.preference_error).unwrap_or_default(){
        let notes=["Language changed for this session; it could not be saved.","Язык изменён на эту сессию. Сохранить настройки не удалось.",
            "El idioma se cambió para esta sesión, pero no se pudo guardar.","Idioma alterado nesta sessão, mas não foi possível salvar.",
            "Sprache für diese Sitzung geändert, aber nicht gespeichert.","Langue changée pour cette session, sans enregistrement.",
            "语言已为本次会话切换，但无法保存。","このセッションの言語を変更しましたが、保存できませんでした。",
            "Dil bu oturum için değişti ancak kaydedilemedi.","Język zmieniono na tę sesję, ale nie udało się go zapisać."];
        let language=with(|s|s.language).unwrap_or(0);
        t(Rect::new(l.header.x+20,46,l.header.w-150,18),notes[language],11,false,p::WARN);
    }
    if ps.rect.bottom<=dp(w,66) { EndPaint(w,&ps); return; }
    if preset_ui::visible() {preset_ui::paint(w,dc);EndPaint(w,&ps);return;}
    if steam_ui::visible() {steam_ui::paint(w,dc);EndPaint(w,&ps);return;}
    if csv_ui::visible() { csv_ui::paint(w,dc); EndPaint(w,&ps);return; }
    if compare_ui::visible() {compare_ui::paint(w,dc);EndPaint(w,&ps);return;}
    card(dc,l.hero,d,p::PANEL,design::CARD_RADIUS);
    let h=l.hero;
    t(Rect::new(h.x+18,h.y+12,h.w-36,37),c0.hero,25,true,p::TEXT);
    t(Rect::new(h.x+18,h.y+56,h.w-36,25),c0.hint,13,false,p::MUTED);
    t(Rect::new(h.x+18,h.y+81,h.w-36,22),if on {c0.enabled}else{c0.disabled},12,true,if on {p::GOOD}else{p::SUBTLE});
    let r=l.telemetry;
    card(dc,r,d,p::PANEL,design::CARD_RADIUS);
    t(Rect::new(r.x+18,r.y+12,r.w-36,30),c0.metrics,13,true,p::SUBTLE);
    let column=(r.w-32)/2;
    for (i,(label,value)) in [(c0.cpu,cpu),(c0.memory,ram)].into_iter().enumerate() {
        let x=r.x+16+i as i32*column;
        t(Rect::new(x,r.y+54,column-6,43),&datum(value),30,true,p::TEXT);
        t(Rect::new(x,r.y+104,column-6,25),label,13,false,p::MUTED);
        block(dc,Rect::new(x,r.y+145,(column-14).max(0),3),d,p::BORDER);
        if let Some(v)=value { block(dc,Rect::new(x,r.y+145,(column-14).max(0)*i32::from(v)/100,3),d,p::ACCENT); }
    }
    let q=l.details;
    card(dc,q,d,p::PANEL_INSET,design::CARD_RADIUS);
    t(Rect::new(q.x+14,q.y+10,q.w-28,28),c0.foreground,12,true,p::SUBTLE);
    t(Rect::new(q.x+14,q.y+42,q.w-28,28),target.as_deref().unwrap_or(c0.no_target),14,true,p::TEXT);
    t(Rect::new(q.x+14,q.y+76,q.w-28,23),c0.system,12,false,p::WARN);
    if error.is_some() {
        t(Rect::new(h.x+218,h.y+112,h.w-238,39),c0.failed,12,false,p::ERROR);
    }
    EndPaint(w,&ps);
}
unsafe fn paint_button(w:HWND,item:&DRAWITEM) {
    let is_active=with(|s|!s.hud.is_null()).unwrap_or_default();
    let d=dpi(w);
    let focus=item.state&0x10!=0;
    let pressed=item.state&1!=0;
    fill(item.dc,item.rect,if focus {p::FOCUS}else{p::ACCENT});
    let width=(item.rect.right-item.rect.left)*96/d as i32;
    let height=(item.rect.bottom-item.rect.top)*96/d as i32;
    card(item.dc,Rect::new(2,2,width-4,height-4),d,if pressed {p::ACCENT_PRESSED}else{p::ACCENT},design::CONTROL_RADIUS);
    let id=item.control as u16;
    let label=if item.control==u32::from(TOGGLE) {if is_active {copy().stop}else{copy().start}}
        else if matches!(id,preset_ui::OPEN|preset_ui::RUN|preset_ui::BACK){preset_ui::label(id)}
        else if matches!(id,steam_ui::NAV|steam_ui::SCAN|steam_ui::PICK|steam_ui::BACK|steam_ui::GAME_EXE|steam_ui::FOLDER){steam_ui::label(id)}
        else if compare_ui::is_button(id){compare_ui::caption(id,logical(w).compact)}
        else{csv_ui::label(id)};
    text(item.dc,Rect::new(0,0,width,height),d,label,14,true,p::ON_ACCENT,true);
    let _=item.hwnd;
}
unsafe fn paint_hud(w:HWND) {
    let mut ps:PAINT=zeroed();
    let dc=BeginPaint(w,&mut ps);
    if dc.is_null() { return; }
    let c=client(w); let d=dpi(w);
    let (cpu,ram,target)=with(|s|(s.cpu,s.ram,s.target.as_ref().map(|t|t.display.clone()))).unwrap_or_default();
    fill(dc,c,p::PANEL_INSET);
    block(dc,Rect::new(0,0,3,118),d,p::ACCENT);
    text(dc,Rect::new(14,7,290,24),d,copy().hud_header,12,true,p::ACCENT,false);
    text(dc,Rect::new(14,36,292,30),d,&format!("{} {}    {} {}",copy().cpu_short,datum(cpu),copy().ram_short,datum(ram)),21,true,p::TEXT,false);
    text(dc,Rect::new(14,76,292,25),d,target.as_deref().unwrap_or(copy().awaiting),12,false,p::MUTED,false);
    EndPaint(w,&ps);
}

#[cfg(test)]
#[test]
fn window_timer_routes_have_distinct_ids() {
    let mut ids=[T_SENSOR,T_FOREGROUND,T_MOTION,T_SMOKE, csv_ui::TIMER,csv_ui::DEADLINE,
        steam_ui::TIMER,steam_ui::DEADLINE,preset_ui::TIMER,preset_ui::SMOKE,
        compare_ui::TIMER,compare_ui::DEADLINE,hud_lifetime::TIMER];
    ids.sort_unstable();
    assert!(ids[0]!=0 && ids.windows(2).all(|pair|pair[0]!=pair[1]));
}
