// Private acceptance fixture; not referenced by the application or its build.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

public static class FramePresetOwnedHud {
    public const string AppSha="806583955c4b0714d1f30f417ef84bb89f8570f643ac983c6ce484a618bf44d2";
    const string DashboardClass="FramePreset.Rust.Main", HudClass="FramePreset.Rust.Hud";
    const string StartCaption="Start overlay", StopCaption="Stop overlay";
    const int HudButton=101;
    const uint HudStyles=0x080800A8; // NOACTIVATE | LAYERED | TOOLWINDOW | TRANSPARENT | TOPMOST
    public sealed class ProbeException : Exception {
        public readonly string Code;
        public ProbeException(string code) : base("HUD qualification stage: "+code) { Code=code; }
    }
    public sealed class Sample { public long ms {get;set;} public long bytes {get;set;} }
    public sealed class Trial {
        public int pair {get;set;} public string hud {get;set;} public int start_gesture_count {get;set;}
        public bool initial_hud_absent {get;set;} public bool start_button_verified {get;set;}
        public bool caption_after_verified {get;set;} public bool visible_hud_proof {get;set;}
        public bool clean_close {get;set;} public bool dashboard_background {get;set;}
        public bool known_preferences_absent_before_and_after {get;set;}
        public int state_checks {get;set;} public long max_gap_ms {get;set;} public long warmup_ms {get;set;}
        public long wall_ms {get;set;} public long cpu_100ns {get;set;} public Sample[] samples {get;set;}
    }
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int l,t,r,b; }
    delegate bool EnumProc(IntPtr w,IntPtr l);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll")] static extern uint GetProcessId(IntPtr h);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h,uint ms);
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint f,bool inherit,uint access);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr h);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)] static extern bool GetUserObjectInformationW(IntPtr h,int index,StringBuilder text,uint bytes,out uint needed);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint tid,EnumProc cb,IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr w);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)] static extern int GetClassNameW(IntPtr h,StringBuilder name,int cap);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)] static extern int GetWindowTextW(IntPtr h,StringBuilder name,int cap);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsChild(IntPtr p,IntPtr w);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr parent,int id);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr child);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)] static extern bool PostMessageW(IntPtr w,uint msg,IntPtr wp,IntPtr lp);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint msg,IntPtr wp,IntPtr lp,uint flags,uint timeout,out IntPtr result);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW",ExactSpelling=true)] static extern IntPtr GetTextTimeout(IntPtr h,uint msg,IntPtr wp,StringBuilder text,uint flags,uint timeout,out IntPtr result);
    [DllImport("user32.dll",EntryPoint="GetWindowLongPtrW")] static extern IntPtr GetWindowLongPtr(IntPtr h,int index);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out RECT r);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h,uint flags);
    [DllImport("user32.dll")] static extern bool GetLayeredWindowAttributes(IntPtr h,out uint key,out byte alpha,out uint flags);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,uint attr,out uint value,uint size);
    [DllImport("shell32.dll",ExactSpelling=true)] static extern int SHGetKnownFolderPath(ref Guid id,uint flags,IntPtr token,out IntPtr path);
    [DllImport("ole32.dll",ExactSpelling=true)] static extern int CoInitializeEx(IntPtr reserved,uint mode);
    [DllImport("ole32.dll",ExactSpelling=true)] static extern void CoUninitialize();
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,SetLastError=true)] static extern uint GetFileAttributesW(string path);
    static void Need(bool b,string code) { if(!b) throw new ProbeException(code); }
    static string CurrentKnownPreferenceNode() {
        // Match the exact application's shell lookup, and do not create or
        // read data from a settings file. Environment overrides do not prove this.
        var id=new Guid("F1B32785-6FBA-4FCF-9D55-7B8E7F157091");
        IntPtr p=IntPtr.Zero;
        Need(CoInitializeEx(IntPtr.Zero,0x6)>=0,"RUNNER_PREFERENCE_COM");
        try {
            Need(SHGetKnownFolderPath(ref id,0x4000,IntPtr.Zero,out p)>=0&&p!=IntPtr.Zero,"RUNNER_PREFERENCE_ROOT");
            string known=Marshal.PtrToStringUni(p);
            Need(!String.IsNullOrEmpty(known)&&known.Length<1900,"RUNNER_PREFERENCE_ROOT");
            string drive=Path.GetPathRoot(known);
            Need(drive!=null&&drive.Length==3&&drive[1]==':'&&new DriveInfo(drive).DriveType==DriveType.Fixed,"RUNNER_PREFERENCE_ROOT");
            for(var parent=new DirectoryInfo(known);parent!=null;parent=parent.Parent){
                uint attr=GetFileAttributesW(parent.FullName);
                Need(attr!=UInt32.MaxValue&&(attr&0x410)==0x10,"RUNNER_PREFERENCE_ROOT");
            }
            return Path.Combine(known,"FramePresetRustPreview");
        } finally {
            if(p!=IntPtr.Zero)Marshal.FreeCoTaskMem(p);
            CoUninitialize();
        }
    }
    static void RequireKnownPreferenceAbsent(string node) {
        uint attr=GetFileAttributesW(node);
        int error=Marshal.GetLastWin32Error();
        Need(attr==UInt32.MaxValue&&error==2,"RUNNER_PREFERENCE_NODE_NOT_ABSENT");
    }
    static bool Empty(string directory) {
        using(var entries=Directory.EnumerateFileSystemEntries(directory).GetEnumerator()) {
            return !entries.MoveNext();
        }
    }
    static string DesktopName(IntPtr h) {
        uint needed; var b=new StringBuilder(128);
        return h!=IntPtr.Zero&&GetUserObjectInformationW(h,2,b,256,out needed)?b.ToString():"";
    }
    static bool InputDesktop() {
        IntPtr d=OpenInputDesktop(0,false,1);
        if(d==IntPtr.Zero)return false;
        try {
            string name=DesktopName(d);
            return name.Length>0&&name==DesktopName(GetThreadDesktop(GetCurrentThreadId()));
        } finally { CloseDesktop(d); }
    }
    static void Poll(int ms) { Application.DoEvents(); if(ms>0)Thread.Sleep(ms); }
    static void Until(Func<bool> f,int limit,string code) {
        var t=Stopwatch.StartNew();
        do { if(f())return; Poll(25); } while(t.ElapsedMilliseconds<limit);
        throw new ProbeException(code);
    }
    static bool Owned(IntPtr w,uint pid) { uint actual; return w!=IntPtr.Zero&&GetWindowThreadProcessId(w,out actual)!=0&&actual==pid; }
    static string Klass(IntPtr w) { var s=new StringBuilder(80); return GetClassNameW(w,s,s.Capacity)>0?s.ToString():""; }
    static string Title(IntPtr w) { var s=new StringBuilder(80); return GetWindowTextW(w,s,s.Capacity)>0?s.ToString():""; }
    static string VerifyButton(IntPtr dashboard,uint pid,out IntPtr button) {
        Need(Owned(dashboard,pid)&&Klass(dashboard)==DashboardClass,"DASHBOARD_IDENTITY");
        button=GetDlgItem(dashboard,HudButton);
        Need(Owned(button,pid)&&IsChild(dashboard,button)&&GetDlgCtrlID(button)==HudButton
            &&IsWindowVisible(button)&&IsWindowEnabled(button)
            &&String.Equals(Klass(button),"Button",StringComparison.OrdinalIgnoreCase),"BUTTON_IDENTITY");
        var caption=new StringBuilder(64); IntPtr returned;
        Need(GetTextTimeout(button,0x000D,new IntPtr(caption.Capacity),caption,0x22,500,out returned)!=IntPtr.Zero
            &&returned.ToInt64()>0&&returned.ToInt64()<caption.Capacity,"BUTTON_CAPTION");
        return caption.ToString();
    }
    static List<IntPtr> VisibleHud(IntPtr dashboard,uint pid) {
        uint nativePid; var hits=new List<IntPtr>();
        uint tid=GetWindowThreadProcessId(dashboard,out nativePid);
        if(tid==0||nativePid!=pid)throw new ProbeException("DASHBOARD_IDENTITY");
        bool sawDashboard=false;
        bool enumerated=EnumThreadWindows(tid,delegate(IntPtr w,IntPtr l) {
            if(w==dashboard) sawDashboard=true;
            else if(Owned(w,pid)&&Klass(w)==HudClass&&IsWindowVisible(w))hits.Add(w);
            return true;
        },IntPtr.Zero);
        Need(enumerated&&sawDashboard,"WINDOW_ENUM");
        return hits;
    }
    static bool VisiblyMapped(IntPtr w) {
        RECT r; uint key,flags,cloaked; byte alpha;
        return IsWindowVisible(w)&&!IsIconic(w)&&
            (unchecked((uint)GetWindowLongPtr(w,-20).ToInt64())&HudStyles)==HudStyles&&
            GetWindowRect(w,out r)&&r.r-r.l>=100&&r.b-r.t>=40&&
            MonitorFromWindow(w,0)!=IntPtr.Zero&&DwmGetWindowAttribute(w,14,out cloaked,4)==0&&cloaked==0&&
            GetLayeredWindowAttributes(w,out key,out alpha,out flags)&&(flags&2)!=0&&alpha>0&&
            GetForegroundWindow()!=w;
    }
    static bool SameHud(IntPtr dashboard,uint pid,IntPtr token,bool on) {
        var list=VisibleHud(dashboard,pid);
        return on?list.Count==1&&list[0]==token&&VisiblyMapped(token):list.Count==0;
    }
    static bool Stable(Process app,IntPtr dashboard,IntPtr fixture,uint fixturePid,IntPtr token,bool on) {
        return GetProcessId(app.Handle)==(uint)app.Id&&WaitForSingleObject(app.Handle,0)==0x102&&
            !app.HasExited&&Owned(dashboard,(uint)app.Id)&&Klass(dashboard)==DashboardClass&&
            Owned(fixture,fixturePid)&&GetForegroundWindow()==fixture&&IsWindowVisible(fixture)&&!IsIconic(fixture)&&IsZoomed(fixture)&&
            IsWindowVisible(dashboard)&&!IsIconic(dashboard)&&SameMonitor(dashboard,fixture)&&SameHud(dashboard,(uint)app.Id,token,on);
    }
    static bool SameMonitor(IntPtr dashboard,IntPtr fixture) {
        IntPtr m=MonitorFromWindow(fixture,0);
        return m!=IntPtr.Zero&&MonitorFromWindow(dashboard,0)==m;
    }
    static void ReachFocus(IntPtr fixture,uint pid) {
        Need(Owned(fixture,pid)&&IsWindowVisible(fixture),"FIXTURE_IDENTITY");
        if(GetForegroundWindow()!=fixture)SetForegroundWindow(fixture); // ordinary OS policy, no workaround
        Until(()=>GetForegroundWindow()==fixture,2000,"FIXTURE_FOCUS");
    }
    static Trial Measure(string exe,string slot,int pair,bool on,IntPtr fixture,uint own,string knownPreferenceNode) {
        RequireKnownPreferenceAbsent(knownPreferenceNode);
        string profile=Directory.CreateDirectory(Path.Combine(slot,"profile")).FullName;
        string temp=Directory.CreateDirectory(Path.Combine(slot,"tmp")).FullName;
        var start=new ProcessStartInfo(exe,"--language en-US");
        start.UseShellExecute=false; start.WorkingDirectory=Path.GetDirectoryName(exe);
        start.EnvironmentVariables.Clear();
        string win=Environment.GetFolderPath(Environment.SpecialFolder.Windows);
        Need(Directory.Exists(win),"SYSTEM_PATH");
        start.EnvironmentVariables["SystemRoot"]=win;
        start.EnvironmentVariables["WINDIR"]=win;
        start.EnvironmentVariables["PATH"]=Path.Combine(win,"System32");
        start.EnvironmentVariables["LOCALAPPDATA"]=profile;
        start.EnvironmentVariables["APPDATA"]=profile;
        start.EnvironmentVariables["TEMP"]=temp;
        start.EnvironmentVariables["TMP"]=temp;
        ReachFocus(fixture,own);
        var trial=new Trial {pair=pair,hud=on?"on":"off"};
        using (var app=Process.Start(start)) {
            Need(app!=null,"APP_START");
            try {
                IntPtr dashboard=IntPtr.Zero; uint pid=(uint)app.Id;
                Until(()=>{
                    Need(!app.HasExited,"APP_EXIT_EARLY");
                    app.Refresh(); dashboard=app.MainWindowHandle;
                    return Owned(dashboard,pid)&&Klass(dashboard)==DashboardClass&&Title(dashboard)=="FramePreset Rust Preview"
                        &&IsWindowVisible(dashboard)&&!IsIconic(dashboard)&&app.WaitForInputIdle(100);
                },12000,"DASHBOARD_READY");
                Need(VisibleHud(dashboard,pid).Count==0,"HUD_NOT_INITIALLY_OFF");
                trial.initial_hud_absent=true;
                IntPtr button; Need(VerifyButton(dashboard,pid,out button)==StartCaption,"START_CAPTION");
                trial.start_button_verified=true;
                IntPtr token=IntPtr.Zero;
                if(on) {
                    if(GetForegroundWindow()!=dashboard)SetForegroundWindow(dashboard); // only this new exact app
                    Until(()=>GetForegroundWindow()==dashboard,1600,"DASHBOARD_FOCUS");
                    IntPtr current,ignored;
                    Need(!app.HasExited&&VerifyButton(dashboard,pid,out current)==StartCaption&&current==button
                      &&GetForegroundWindow()==dashboard,"START_STALE");
                    Need(SendMessageTimeoutW(button,0x00F5,IntPtr.Zero,IntPtr.Zero,0x22,700,out ignored)!=IntPtr.Zero,"START_SEND");
                    trial.start_gesture_count=1; // no retry, fallback, or direct WM_COMMAND
                    Until(()=>{
                        var hud=VisibleHud(dashboard,pid);
                        if(hud.Count!=1||!VisiblyMapped(hud[0]))return false;
                        IntPtr b;
                        if(VerifyButton(dashboard,pid,out b)!=StopCaption)return false;
                        token=hud[0]; return true;
                    },3000,"VISIBLE_HUD_NOT_PROVED");
                    trial.visible_hud_proof=true;
                }
                else {
                    IntPtr b;
                    Need(VerifyButton(dashboard,pid,out b)==StartCaption&&b==button,"OFF_CAPTION");
                }
                trial.caption_after_verified=true;
                // Do not minimize or force-show an owned popup. The same
                // maximized synthetic fixture has focus in both conditions.
                ReachFocus(fixture,own);
                Need(Stable(app,dashboard,fixture,own,token,on),"BACKGROUND_STATE");
                trial.dashboard_background=true;
                var clock=Stopwatch.StartNew();
                do { Need(Stable(app,dashboard,fixture,own,token,on),"WARMUP_STATE"); Poll(100); }
                while(clock.ElapsedMilliseconds<8000);
                trial.warmup_ms=clock.ElapsedMilliseconds;
                app.Refresh(); long cpuStart=app.TotalProcessorTime.Ticks;
                clock.Restart(); long previous=0;
                var samples=new List<Sample>();
                for (;;) {
                    Need(Stable(app,dashboard,fixture,own,token,on),"OBSERVATION_STATE");
                    long now=clock.ElapsedMilliseconds, gap=now-previous; previous=now;
                    Need(gap<=900,"OBSERVATION_GAP");
                    trial.max_gap_ms=Math.Max(trial.max_gap_ms,gap); trial.state_checks++;
                    if(samples.Count<6&&now>=(samples.Count+1)*5000L){
                        Need(now<=(samples.Count+1)*5000L+800,"SAMPLE_TIME");
                        app.Refresh(); long bytes=app.PrivateMemorySize64;
                        Need(bytes>0,"PRIVATE_COMMIT");
                        samples.Add(new Sample{ms=now,bytes=bytes});
                    }
                    if(now>=30000)break;
                    Poll(200);
                }
                app.Refresh(); long cpuEnd=app.TotalProcessorTime.Ticks;
                trial.wall_ms=clock.ElapsedMilliseconds;
                Need(samples.Count==6&&trial.wall_ms>=30000&&trial.wall_ms<=31000&&cpuEnd>=cpuStart,"OBSERVATION_END");
                trial.cpu_100ns=cpuEnd-cpuStart; trial.samples=samples.ToArray();
                Need(Stable(app,dashboard,fixture,own,token,on),"FINAL_STATE");
                Need(Owned(dashboard,pid)&&PostMessageW(dashboard,0x0010,IntPtr.Zero,IntPtr.Zero)
                    &&app.WaitForExit(3500)&&app.ExitCode==0,"CLEAN_CLOSE");
                if(on)Need(!Owned(token,pid),"HUD_REMAINS");
                RequireKnownPreferenceAbsent(knownPreferenceNode);
                Need(Empty(profile)&&Empty(temp),"SCRATCH_PROFILE_OR_TEMP_CHANGED");
                trial.known_preferences_absent_before_and_after=true;
                trial.clean_close=true;
                return trial;
            } finally {
                if(!app.HasExited){ app.Kill(); Need(app.WaitForExit(2500),"CLEANUP_UNCONFIRMED"); }
                RequireKnownPreferenceAbsent(knownPreferenceNode);
            }
        }
    }
    public static Trial[] Run(string exe,string work) {
        // The workflow also pins the archive, verifies its full inventory, and extracts
        // into a fresh path. Hold a nonwriting/nondeleting sharing lock on the checked EXE.
        Need(IntPtr.Size==8&&Environment.GetEnvironmentVariable("GITHUB_ACTIONS")=="true"
            &&Environment.GetEnvironmentVariable("RUNNER_ENVIRONMENT")=="github-hosted"
            &&Environment.GetEnvironmentVariable("GITHUB_REF")=="refs/heads/rust-hud-validation-wip","RUNNER");
        Need(InputDesktop(),"INPUT_DESKTOP");
        string knownPreferenceNode=CurrentKnownPreferenceNode();
        RequireKnownPreferenceAbsent(knownPreferenceNode);
        using(var program=File.Open(exe,FileMode.Open,FileAccess.Read,FileShare.Read))
        using(var hasher=SHA256.Create()){
            Need(program.Length==646144&&BitConverter.ToString(hasher.ComputeHash(program)).Replace("-","").ToLowerInvariant()==AppSha,"APP_DIGEST");
            var rows=new List<Trial>();
            using(var fixture=new Form()) {
                fixture.Text="Owned HUD fixture"; fixture.WindowState=FormWindowState.Maximized; fixture.Show();
                uint own=(uint)Process.GetCurrentProcess().Id; IntPtr w=fixture.Handle;
                bool[] schedule={false,true,true,false,false,true};
                for(int i=0;i<schedule.Length;i++) {
                    int pair=i/2+1;
                    string slot=Path.Combine(work,"trial-"+(i+1).ToString());
                    Need(!Directory.Exists(slot),"TRIAL_EXISTS"); Directory.CreateDirectory(slot);
                    rows.Add(Measure(exe,slot,pair,schedule[i],w,own,knownPreferenceNode));
                }
                fixture.Close();
            }
            return rows.ToArray();
        }
    }
}
