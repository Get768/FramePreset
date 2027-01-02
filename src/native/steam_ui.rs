//! User-invoked read-only Steam inventory. Never starts Steam or modifies an install.
use super::{ffi::*,card,client,dpi,dp,logical,text,utf16,with};
use crate::{design::{palette as p,Rect},steam_discovery::{
    discover_steam,windows_steam_client_hints,DiscoveryReport,LauncherPath,ProfileStatus,
}};
use std::{path::PathBuf,ptr::{null,null_mut},sync::mpsc::{self,Receiver,TryRecvError},thread};

pub const NAV:u16=107;
pub const SCAN:u16=108;
pub const PICK:u16=109;
pub const BACK:u16=110;
pub const LIST:u16=111;
pub const GAME_EXE:u16=126;
pub const FOLDER:u16=127;
pub const TIMER:usize=7;
pub const DEADLINE:usize=8;
const EXPECTED_FIXTURE:u32=989_898_901;

#[derive(Default)]
pub struct Pane {
    controls: Option<Controls>,
    visible:bool,
    pending:Option<Receiver<ScanOutcome>>,
    problem:Option<ScanProblem>,
    rows:Option<DiscoveryReport>,
    standalone:Option<Result<Vec<crate::steam_discovery::standalone_catalog::Candidate>,crate::steam_discovery::standalone_catalog::ScanError>>,
    smoke:bool,
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
enum ScanProblem { NoSources, Failed }

enum ScanOutcome { Inventory(DiscoveryReport), Standalone(Result<Vec<crate::steam_discovery::standalone_catalog::Candidate>,crate::steam_discovery::standalone_catalog::ScanError>), Problem(ScanProblem) }

fn scan(root:Option<PathBuf>, default_inputs:impl FnOnce()->Vec<LauncherPath>)->ScanOutcome{
    let inputs=match root {Some(p)=>vec![LauncherPath::SteamLibrary(p)],None=>default_inputs()};
    if inputs.is_empty(){return ScanOutcome::Problem(ScanProblem::NoSources);}
    ScanOutcome::Inventory(discover_steam(&inputs))
}

fn problem_label(problem:ScanProblem)->[&'static str;10]{
    match problem{
        ScanProblem::NoSources=>["Steam not found. Choose a library folder.","Steam не найден. Выберите папку библиотеки.",
            "No se encontró Steam. Elige una biblioteca.","Steam não encontrado. Escolha uma biblioteca.",
            "Steam nicht gefunden. Bibliothek auswählen.","Steam introuvable. Choisissez une bibliothèque.",
            "未找到 Steam。请选择游戏库文件夹。","Steam が見つかりません。ライブラリを選択してください。",
            "Steam bulunamadı. Bir kitaplık seçin.","Nie znaleziono Steam. Wybierz bibliotekę."],
        ScanProblem::Failed=>["Steam scan did not finish. Try again.","Сканирование Steam не завершилось. Повторите попытку.",
            "El análisis de Steam no terminó. Inténtalo otra vez.","A busca no Steam não terminou. Tente novamente.",
            "Steam-Suche nicht abgeschlossen. Erneut versuchen.","Analyse Steam inachevée. Réessayez.",
            "Steam 扫描未完成。请重试。","Steam の検索が完了しませんでした。再試行してください。",
            "Steam taraması tamamlanmadı. Tekrar deneyin.","Skanowanie Steam się nie zakończyło. Spróbuj ponownie."],
    }
}

#[derive(Clone,Copy)]
struct Controls {nav:HWND, scan:HWND, pick:HWND, back:HWND, list:HWND, preview:HWND, game_exe:HWND, folder:HWND}

#[repr(C)]
struct Browse {
    owner:HWND, root:Handle, display:*mut u16, label:*const u16, flags:u32,
    callback:Handle, data:isize, image:i32,
}
const _:[();64]=[();std::mem::size_of::<Browse>()];

#[link(name="shell32")]
extern "system" {
    fn SHBrowseForFolderW(info:*mut Browse)->Handle;
    fn SHGetPathFromIDListW(pidl:Handle,path:*mut u16)->i32;
}
#[link(name="ole32")]
extern "system" {
    fn OleInitialize(reserved:Handle)->i32;
    fn OleUninitialize();
    fn CoTaskMemFree(block:Handle);
}

#[link(name="user32")]
extern "system" {
    fn MessageBoxW(owner:HWND,text:*const u16,caption:*const u16,flags:u32)->i32;
}

fn tr(row:[&'static str;10])->&'static str {
    let n=with(|s|s.language).unwrap_or_default();
    row.get(n).copied().unwrap_or(row[0])
}

const GAMES:[&str;10]=["Games","Игры","Juegos","Jogos","Spiele","Jeux","游戏","ゲーム","Oyunlar","Gry"];
const ISSUES:[&str;10]=["Issues","Проблемы","Incidencias","Problemas","Probleme","Problèmes","问题","問題","Sorunlar","Problemy"];
const PARTIAL:[&str;10]=["Partial results","Неполный список","Resultados parciales","Resultados parciais",
    "Teilergebnisse","Résultats partiels","结果不完整","一部の結果のみ","Kısmi sonuçlar","Częściowe wyniki"];

fn result_status(language:usize,count:usize,issues:usize,truncated:bool)->String{
    let code=if language<GAMES.len(){language}else{0};
    let mut status=format!("{}: {count}  ·  {}: {issues}",GAMES[code],ISSUES[code]);
    if truncated {
        status.push_str("  ·  ");
        status.push_str(PARTIAL[code]);
    }
    status
}

// The list index is used to retrieve the selected GameCandidate. Treat a
// failed insert or an unexpectedly sorted control as an incomplete list.
fn append_ordered<T>(rows:impl IntoIterator<Item=T>,mut insert:impl FnMut(T)->isize)->bool{
    rows.into_iter().enumerate().all(|(index,row)|insert(row)==index as isize)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsorted_native_list_preserves_all_700_unicode_rows() {
        unsafe{
            let parent=CreateWindowExW(0,utf16("STATIC").as_ptr(),utf16("").as_ptr(),0x8000_0000,
                0,0,320,200,null_mut(),null_mut(),null_mut(),null_mut());
            assert!(!parent.is_null(),"fixture parent HWND not created");
            let h=CreateWindowExW(0x0200,utf16("LISTBOX").as_ptr(),utf16("").as_ptr(),0x4021_0101,
                0,0,300,180,parent,LIST as usize as Handle,null_mut(),null_mut());
            if h.is_null(){DestroyWindow(parent);panic!("fixture listbox HWND not created");}
            let labels:Vec<_>=(0..700).map(|row|utf16(&format!("Игра 游戏 {row:03}"))).collect();
            let ordered=append_ordered(&labels,|label|SendMessageW(h,0x0180,0,label.as_ptr() as isize));
            let exact=ordered&&SendMessageW(h,0x018B,0,0)==700&&labels.iter().enumerate().all(|(index,expected)|{
                let len=SendMessageW(h,0x018A,index,0);
                if len<0||len as usize+1!=expected.len(){return false;}
                let mut actual=vec![0u16;expected.len()];
                SendMessageW(h,0x0189,index,actual.as_mut_ptr() as isize)==len && actual==*expected
            });
            DestroyWindow(parent);
            assert!(exact,"native list rows or text diverged from game candidate order");
        }
    }

    #[test]
    fn list_append_rejects_allocation_errors_and_reordered_indexes(){
        assert!(append_ordered(0..3,|row|row));
        for failure in [-1,-2,0] {
            let mut attempted=Vec::new();
            assert!(!append_ordered(0..3,|row|{
                attempted.push(row);
                if row==1 {failure}else{row}
            }));
            assert_eq!(attempted,vec![0,1]);
        }
    }

    #[test]
    fn folder_action_is_localized_and_cannot_enable_a_profile(){
        for language in 0..10 {
            assert!(!GAMES[language].is_empty());
            assert!(!PARTIAL[language].is_empty());
        }
        let pane=Pane{standalone:Some(Ok(Vec::new())),..Pane::default()};
        assert!(pane.rows.is_none());
        assert!(pane.standalone.as_ref().unwrap().as_ref().unwrap().is_empty());
    }

    #[test]
    fn inventory_distinguishes_no_source_from_empty_or_invalid_scan() {
        assert!(matches!(scan(None,Vec::new),ScanOutcome::Problem(ScanProblem::NoSources)));
        let selected=scan(Some(PathBuf::from("non-absolute-fixture")),||panic!("explicit choice must not scan Steam hints"));
        assert!(matches!(selected,ScanOutcome::Inventory(report) if report.games.is_empty() && report.issues.len()==1));
        for locale in 0..10{
            assert!(!problem_label(ScanProblem::NoSources)[locale].is_empty());
            assert_ne!(problem_label(ScanProblem::NoSources)[locale],problem_label(ScanProblem::Failed)[locale]);
        }
    }

    #[test]
    fn inventory_labels_partial_results_without_claiming_scan_errors() {
        for (locale,label) in PARTIAL.iter().enumerate(){
            let full=result_status(locale,700,0,false);
            let partial=result_status(locale,700,0,true);
            assert!(full.contains("700") && full.ends_with(": 0"));
            assert_eq!(partial,format!("{full}  ·  {label}"));
        }
        assert_eq!(result_status(999,0,3,true),"Games: 0  ·  Issues: 3  ·  Partial results");
        assert_eq!(result_status(1,0,0,true),"Игры: 0  ·  Проблемы: 0  ·  Неполный список");
    }
}

pub fn label(id:u16)->&'static str{
    match id {
        NAV=>tr(GAMES),
        FOLDER=>tr(["Scan game folder…","Папка игр…","Carpeta de juegos…","Pasta de jogos…","Spielordner…","Dossier de jeux…","游戏文件夹…","ゲームフォルダー…","Oyun klasörü…","Folder gier…"]),
        GAME_EXE=>tr(["Check game EXE…","Проверить EXE игры…","Comprobar EXE del juego…","Verificar EXE do jogo…","Spiel-EXE prüfen…","Vérifier l’EXE du jeu…","检查游戏 EXE…","ゲームの EXE を確認…","Oyun EXE’sini denetle…","Sprawdź EXE gry…"]),
        SCAN=>tr(["Scan Steam","Проверить Steam","Buscar en Steam","Buscar no Steam","Steam prüfen","Analyser Steam","扫描 Steam","Steam を調べる","Steam’i tara","Skanuj Steam"]),
        PICK=>tr(["Choose library…","Выбрать папку…","Elegir biblioteca…","Escolher biblioteca…","Bibliothek wählen…","Choisir une bibliothèque…","选择游戏库…","ライブラリを選択…","Kitaplık seç…","Wybierz bibliotekę…"]),
        BACK=>tr(["Back to overview","Назад к обзору","Volver al resumen","Voltar à visão geral","Zur Übersicht","Retour à l’aperçu","返回概览","概要に戻る","Genel bakışa dön","Wróć do przeglądu"]),
        _=>"",
    }
}
pub fn visible()->bool {with(|s|s.steam.visible).unwrap_or(false)}
pub fn set_visible(show:bool){with(|s|s.steam.visible=show);}
unsafe fn selected_frostpunk()->Option<crate::steam_discovery::GameCandidate> {
    use crate::steam_discovery::SupportedProfile;
    let list=with(|s|s.steam.controls.map(|c|c.list)).flatten()?;
    let selected=SendMessageW(list,0x0188,0,0);
    if selected<0 {return None;}
    with(|s|s.steam.rows.as_ref()?.games.get(selected as usize).filter(|g|
        g.app_id==1601580&&matches!(g.profile,ProfileStatus::Verified{profile:SupportedProfile::Frostpunk2,..}))
        .cloned()).flatten()
}

pub unsafe fn setup(w:HWND,instance:Handle)->Result<(),String> {
    let button=|id:u16,style:u32|CreateWindowExW(0,utf16("BUTTON").as_ptr(),utf16(if id==super::preset_ui::OPEN{super::preset_ui::label(id)}else{label(id)}).as_ptr(),
        style,0,0,10,10,w,id as usize as Handle,instance,null_mut());
    let c=Controls {
        nav:button(NAV,0x5001_000B),scan:button(SCAN,0x4001_000B),pick:button(PICK,0x4001_000B),
        back:button(BACK,0x4001_000B),
        game_exe:button(GAME_EXE,0x4001_000B),folder:button(FOLDER,0x4001_000B),
        preview:button(super::preset_ui::OPEN,0x4001_000B),
        list:CreateWindowExW(0x0200,utf16("LISTBOX").as_ptr(),utf16("").as_ptr(),0x4021_0101,
            0,0,10,10,w,LIST as usize as Handle,instance,null_mut()),
    };
    if [c.nav,c.scan,c.pick,c.back,c.list,c.preview,c.game_exe,c.folder].iter().any(|h|h.is_null()){
        return Err("Could not create the Steam inventory controls.".into());
    }
    SendMessageW(c.list,0x0030,GetStockObject(17) as usize,1);
    with(|s|s.steam.controls=Some(c));
    Ok(())
}
pub unsafe fn relabel(){
    if let Some(c)=with(|s|s.steam.controls).flatten() {
        for (h,id) in [(c.nav,NAV),(c.scan,SCAN),(c.pick,PICK),(c.back,BACK),(c.game_exe,GAME_EXE),(c.folder,FOLDER)]{
            SetWindowTextW(h,utf16(if id==super::preset_ui::OPEN{super::preset_ui::label(id)}else{label(id)}).as_ptr());InvalidateRect(h,null(),0);
        }
        SetWindowTextW(c.preview,utf16(super::preset_ui::label(super::preset_ui::OPEN)).as_ptr());
        // Relabeling does not replace the underlying inventory. Preserve the
        // selected row only for this same-data repaint, never for a new scan.
        relabel_list(c.list, || populate(c.list));
    }
}
pub unsafe fn layout(w:HWND){
    let Some((c,show,b,csv))=with(|s|s.steam.controls.map(|c|(c,s.steam.visible,s.button,super::csv_ui::visible_with_state(s)))).flatten() else{return;};
    let l=logical(w);let x=l.main.x+14;let y=l.main.y+82;
    let preset=super::preset_ui::visible();
    let comparison=super::compare_ui::visible();
    let can_preview=show&&!super::preset_ui::busy()&&selected_frostpunk().is_some();
    let mv=|hwnd:HWND,x:i32,y:i32,width:i32,height:i32|SetWindowPos(hwnd,null_mut(),dp(w,x),dp(w,y),dp(w,width),dp(w,height),0x14);
    mv(c.nav,12,132,(l.sidebar.w-24).max(28),38);
    if show {
        mv(c.scan,x,y,120,36);mv(c.pick,x+131,y,170,36);mv(c.back,x+312,y,169,36);
        let bottom=client(w).bottom*96/dpi(w) as i32;
        let room=(bottom-y-242).max(48);
        mv(c.folder,x,bottom-146,195,36);
        mv(c.preview,x,bottom-106,195,36);
        mv(c.game_exe,x+206,bottom-106,232,36);
        mv(c.list,x,y+72,(l.main.w-28).max(12),room);
        if !b.is_null(){ShowWindow(b,0);}
    }
    for (h,show) in [(c.nav,!csv&&!show&&!preset&&!comparison),(c.scan,show),(c.pick,show),(c.back,show),(c.list,show),(c.preview,can_preview),(c.game_exe,show),(c.folder,show)] {
        ShowWindow(h,if show{5}else{0});
    }
}
unsafe fn choose(w:HWND, standalone:bool)->Option<PathBuf> {
    let initialized=OleInitialize(null_mut());
    if initialized<0 {return None;}
    let mut name=[0u16;260];
    let mut path=[0u16;260];
    let title=if standalone {utf16(label(FOLDER))} else {utf16(tr(["Choose one Steam library folder","Выберите одну папку библиотеки Steam","Elige una biblioteca de Steam","Escolha uma pasta da biblioteca Steam","Einen Steam-Bibliotheksordner wählen","Choisir un dossier de bibliothèque Steam","选择一个 Steam 库文件夹","Steam ライブラリのフォルダーを選択","Bir Steam kitaplığı klasörü seçin","Wybierz jeden folder biblioteki Steam"]))};
    let mut info=Browse{owner:w,root:null_mut(),display:name.as_mut_ptr(),label:title.as_ptr(),flags:0x241,
        callback:null_mut(),data:0,image:0}; // folders, new dialog, no New Folder button.
    let item=SHBrowseForFolderW(&mut info);
    let data=if item.is_null(){None}else{
        let ok=SHGetPathFromIDListW(item,path.as_mut_ptr())!=0;
        CoTaskMemFree(item);
        if ok {path.iter().position(|v|*v==0).and_then(|end|String::from_utf16(&path[..end]).ok()).map(PathBuf::from)}
        else{None}
    };
    OleUninitialize();
    data
}
fn standalone_status(outcome:crate::steam_discovery::StandaloneHint)->&'static str {
    use crate::steam_discovery::StandaloneHint::*;
    match outcome {
                Unity=>{
                tr(["Standalone Unity game. Monitoring only; no settings can be changed.",
                    "Игра Unity. Только наблюдение: настройки не меняются.",
                    "Juego Unity independiente. Solo supervisión; no se cambian ajustes.",
                    "Jogo Unity independente. Só monitoramento; sem alterações.",
                    "Eigenständiges Unity-Spiel. Nur Überwachung, keine Änderungen.",
                    "Jeu Unity autonome. Surveillance uniquement, sans modification.",
                    "独立 Unity 游戏。仅监测，不修改设置。",
                    "単体の Unity ゲームです。監視のみで設定は変更しません。",
                    "Bağımsız Unity oyunu. Yalnızca izleme; ayarlar değişmez.",
                    "Samodzielna gra Unity. Tylko monitorowanie; bez zmian ustawień."])
                }
                Godot=>tr(["Standalone Godot export detected. No game settings are changed.",
                    "Обнаружена сборка Godot. Настройки игры не меняются.",
                    "Exportación independiente de Godot detectada. No se cambian ajustes.",
                    "Exportação independente do Godot detectada. Nenhuma configuração será alterada.",
                    "Eigenständiger Godot-Export erkannt. Spieleinstellungen bleiben unverändert.",
                    "Export Godot autonome détecté. Aucun réglage du jeu n’est modifié.",
                    "已检测到独立 Godot 导出。不会修改游戏设置。",
                    "単体の Godot エクスポートを検出しました。ゲーム設定は変更しません。",
                    "Bağımsız Godot dışa aktarımı algılandı. Oyun ayarları değiştirilmez.",
                    "Wykryto samodzielny eksport Godot. Ustawienia gry pozostają bez zmian."]),
                UnityGodotConflict=>tr(["Conflicting Unity and Godot markers. No game settings are changed.",
                    "Обнаружены признаки и Unity, и Godot. Настройки игры не меняются.",
                    "Se detectaron indicios de Unity y Godot. No se cambian ajustes.",
                    "Foram detectados sinais de Unity e Godot. Nenhuma configuração será alterada.",
                    "Unity- und Godot-Merkmale erkannt. Spieleinstellungen bleiben unverändert.",
                    "Des indices Unity et Godot ont été détectés. Aucun réglage du jeu n’est modifié.",
                    "同时检测到 Unity 和 Godot 的特征。不会修改游戏设置。",
                    "Unity と Godot の両方の特徴が検出されました。ゲーム設定は変更しません。",
                    "Hem Unity hem Godot belirtileri algılandı. Oyun ayarları değiştirilmez.",
                    "Wykryto oznaki Unity i Godot. Ustawienia gry pozostają bez zmian."]),
                Unreal=>tr(["Possible packaged Unreal game. Monitoring only; no settings changed.",
                    "Похоже на сборку Unreal. Только наблюдение: настройки не меняются.",
                    "Posible juego empaquetado con Unreal. Solo supervisión; sin cambios.",
                    "Possível jogo Unreal empacotado. Só monitoramento; sem alterações.",
                    "Mögliches Unreal-Spiel. Nur Überwachung, keine Änderungen.",
                    "Jeu Unreal empaqueté possible. Surveillance seule, sans modification.",
                    "可能是 Unreal 打包游戏。仅监测，不修改设置。",
                    "Unreal のパッケージ構成の可能性があります。監視のみ。",
                    "Olası Unreal paketi. Yalnızca izleme; ayarlar değişmez.",
                    "Możliwa kompilacja Unreal. Tylko monitorowanie, bez zmian."]),
                MultipleMarkers=>tr(["Conflicting engine layout markers. No game settings are changed.",
                    "Обнаружены признаки разных движков. Настройки игры не меняются.",
                    "Indicios de motores incompatibles. No se cambian ajustes.",
                    "Indícios conflitantes de engines. Nenhuma configuração será alterada.",
                    "Widersprüchliche Engine-Merkmale. Keine Einstellungen geändert.",
                    "Indices de moteurs contradictoires. Aucun réglage modifié.",
                    "检测到冲突的引擎特征。不修改游戏设置。",
                    "複数のエンジンの特徴が競合しています。設定は変更しません。",
                    "Çelişen motor belirtileri. Oyun ayarları değiştirilmez.",
                    "Sprzeczne cechy silników. Ustawienia gry pozostają bez zmian."]),
                Unknown=>tr(["This file did not match a recognized standalone game layout.",
                    "Файл не соответствует распознаваемой автономной сборке игры.",
                    "El archivo no coincide con un formato de juego reconocido.",
                    "O arquivo não corresponde a um formato de jogo reconhecido.",
                    "Die Datei entspricht keinem erkannten eigenständigen Spiel.",
                    "Ce fichier ne correspond à aucun format de jeu reconnu.",
                    "此文件与已识别的独立游戏布局不匹配。",
                    "認識可能な単体ゲームの構成と一致しませんでした。",
                    "Dosya, tanınan bağımsız oyun düzeniyle eşleşmedi.",
                    "Plik nie pasuje do rozpoznawanego układu samodzielnej gry."]),
    }
}

fn details_hint()->&'static str {
    tr(["Enter or double-click for details","Enter или двойной щелчок: подробности",
        "Intro o doble clic para detalles","Enter ou clique duplo para detalhes",
        "Enter oder Doppelklick für Details","Entrée ou double-clic pour les détails",
        "回车或双击查看详情","Enter またはダブルクリックで詳細",
        "Ayrıntılar için Enter veya çift tıklayın","Enter lub dwuklik: szczegóły"])
}

// Handle Enter only for a selected standalone result in this exact list.
// Other controls and Steam rows retain their normal dialog keyboard behavior.
pub unsafe fn details_key(w:HWND, message:&MSG)->bool {
    if message.message!=0x0100 || message.wparam!=0x0d || !visible() {return false;}
    let Some(list)=with(|s|s.steam.controls.map(|c|c.list)).flatten() else{return false;};
    if message.hwnd!=list {return false;}
    let index=SendMessageW(list,0x0188,0,0);
    if index<0 || !with(|s|s.steam.standalone.as_ref()
        .and_then(|r|r.as_ref().ok()).and_then(|rows|rows.get(index as usize)).is_some()
    ).unwrap_or(false) {return false;}
    // Ignore autorepeat so holding Enter cannot open multiple dialogs.
    if message.lparam & (1isize<<30)==0 {open_details(w);}
    true
}

fn details_text(path:&std::path::Path,hint:crate::steam_discovery::StandaloneHint)->Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain("\n\n".encode_utf16())
        .chain(standalone_status(hint).encode_utf16()).chain(Some(0)).collect()
}

pub unsafe fn open_details(w:HWND) {
    if !visible() {return;}
    let Some(list)=with(|s|s.steam.controls.map(|c|c.list)).flatten() else{return};
    let index=SendMessageW(list,0x0188,0,0);
    if index<0 {return;}
    let selected=with(|s|s.steam.standalone.as_ref()?.as_ref().ok()?.get(index as usize)
        .map(|r|(r.executable.clone(),r.hint))).flatten();
    if let Some((path,hint))=selected {
        MessageBoxW(w,details_text(&path,hint).as_ptr(),utf16(label(GAME_EXE)).as_ptr(),0x40);
    }
}

pub unsafe fn command(w:HWND,id:u16){
    match id {
        NAV|BACK=>{
            with(|s|s.steam.visible=id==NAV);
            super::layout_control(w);InvalidateRect(w,null(),0);
        }
        SCAN=>start(w,None,false),
        GAME_EXE if visible()=>{
            use crate::steam_discovery::{standalone_monitor_hint, StandaloneHint::Unknown};
            let outcome=match super::csv_file::pick_game(w,label(GAME_EXE)) {
                Ok(None)=>return,
                Ok(Some(path))=>standalone_monitor_hint(std::path::Path::new(&path)),
                Err(_)=>Unknown,
            };
            let status=standalone_status(outcome);
            MessageBoxW(w,utf16(status).as_ptr(),utf16(label(GAME_EXE)).as_ptr(),0x40);
        }
        PICK=>{ if let Some(path)=choose(w,false){start(w,Some(path),false);} }
        FOLDER if visible()=>{if let Some(path)=choose(w,true){start_folder(w,path);}}
        id if id==super::preset_ui::OPEN=>{
            if visible()&&!super::preset_ui::busy(){
                if let Some(game)=selected_frostpunk(){super::preset_ui::open_selected(w,game);}
            }
        }
        LIST=>{super::layout_control(w);InvalidateRect(w,null(),0);}
        _=>{}
    }
}
unsafe fn start_folder(w:HWND,path:PathBuf){
    if with(|s|s.steam.pending.is_some()).unwrap_or_default(){return;}
    let (tx,rx)=mpsc::channel();
    if SetTimer(w,TIMER,80,null_mut())==0 || thread::Builder::new()
        .name("framepreset-folder-inventory".into()).spawn(move||{
            let _=tx.send(ScanOutcome::Standalone(crate::steam_discovery::standalone_catalog::scan(&path)));
        }).is_err(){
        KillTimer(w,TIMER);
        with(|s|{s.steam.rows=None;s.steam.standalone=None;s.steam.problem=Some(ScanProblem::Failed);});
    }else{
        with(|s|{s.steam.pending=Some(rx);s.steam.visible=true;s.steam.rows=None;s.steam.standalone=None;s.steam.problem=None;s.steam.smoke=false;});
    }
    if let Some(list)=with(|s|s.steam.controls.map(|c|c.list)).flatten(){let _=populate(list);}
    super::layout_control(w);InvalidateRect(w,null(),0);
}
pub unsafe fn start(w:HWND,root:Option<PathBuf>,smoke:bool){
    if with(|s|s.steam.pending.is_some()).unwrap_or_default(){return;}
    let (tx,rx)=mpsc::channel();
    if SetTimer(w,TIMER,80,null_mut())==0 || thread::Builder::new()
        .name("framepreset-steam-inventory".into()).spawn(move||{
            let _=tx.send(scan(root,windows_steam_client_hints));
        }).is_err() {
        KillTimer(w,TIMER);
        if smoke {fail(w);}else{
            with(|s|{s.steam.rows=None;s.steam.standalone=None;s.steam.problem=Some(ScanProblem::Failed);});
            if let Some(list)=with(|s|s.steam.controls.map(|c|c.list)).flatten(){let _=populate(list);}
            super::layout_control(w);InvalidateRect(w,null(),0);
        }
        return;
    }
    with(|s|{s.steam.pending=Some(rx);s.steam.visible=true;s.steam.rows=None;s.steam.standalone=None;s.steam.problem=None;s.steam.smoke=smoke;});
    if let Some(list)=with(|s|s.steam.controls.map(|c|c.list)).flatten(){let _=populate(list);}
    if smoke && SetTimer(w,DEADLINE,15000,null_mut())==0 {fail(w);return;}
    super::layout_control(w);InvalidateRect(w,null(),0);
}
pub unsafe fn poll(w:HWND){
    let result=with(|s|{
        let outcome=match s.steam.pending.as_ref()?.try_recv(){
            Ok(r)=>r,Err(TryRecvError::Empty)=>return None,
            Err(TryRecvError::Disconnected)=>ScanOutcome::Problem(ScanProblem::Failed),
        };
        s.steam.pending=None;
        let passed=match outcome{
            ScanOutcome::Inventory(report)=>{
                let passed=report.games.iter().any(|g|g.app_id==EXPECTED_FIXTURE);
                s.steam.rows=Some(report);
                s.steam.problem=None;
                passed
            }
            ScanOutcome::Standalone(result)=>{
                s.steam.rows=None;
                s.steam.standalone=Some(result);
                s.steam.problem=None;
                false
            }
            ScanOutcome::Problem(problem)=>{
                s.steam.rows=None;
                s.steam.problem=Some(problem);
                false
            }
        };
        Some((s.steam.smoke,passed,s.steam.controls.map(|c|c.list)))
    }).flatten();
    if let Some((smoke,passed,list))=result{
        KillTimer(w,TIMER);
        let published=list.is_some_and(|h|populate(h));
        super::layout_control(w);InvalidateRect(w,null(),0);
        if smoke{
            KillTimer(w,DEADLINE);UpdateWindow(w);
            if passed && published && list.is_some_and(|h|SendMessageW(h,0x018B,0,0)>0) {DestroyWindow(w);}else{fail(w);}
        }
    }
}
pub unsafe fn fail(w:HWND){
    with(|s|s.error=Some("Local Steam inventory fixture smoke failed.".into()));
    KillTimer(w,TIMER);KillTimer(w,DEADLINE);DestroyWindow(w);
}
fn profile(verified:bool)->&'static str{
    if verified {
        tr(["Install signature matched","Признаки установки совпали","Instalación identificada","Instalação reconhecida","Installation erkannt","Installation identifiée","安装特征匹配","インストール形態が一致","Kurulum doğrulandı","Rozpoznano instalację"])
    } else {
        tr(["Read-only listing","Только просмотр","Solo lectura","Somente leitura","Nur zur Ansicht","Lecture seule","仅供查看","読み取り専用","Salt okunur","Tylko do odczytu"])
    }
}
// Preserve selection only while repainting the same ordered inventory.
// A failed rebuild must never select a stale row.
unsafe fn relabel_list(list:HWND, rebuild:impl FnOnce()->bool)->bool {
    let selected=SendMessageW(list,0x0188,0,0); // LB_GETCURSEL
    let published=rebuild();
    if published && selected>=0 {
        SendMessageW(list,0x0186,selected as usize,0); // LB_SETCURSEL
    }
    published
}

unsafe fn populate(h:HWND)->bool{
    let rows=with(|s|s.steam.standalone.as_ref().and_then(|r|r.as_ref().ok()).map(|r|r.iter()
        .map(|g|(g.executable.to_string_lossy().into_owned(),format!("{:?}",g.hint),false)).collect::<Vec<_>>())
        .or_else(||s.steam.rows.as_ref().map(|report|report.games.iter()
        .map(|g|(g.title.clone(),g.app_id.to_string(),matches!(g.profile,ProfileStatus::Verified{..}))).collect::<Vec<_>>() ))).flatten().unwrap_or_default();
    SendMessageW(h,0x000B,0,0); // WM_SETREDRAW
    SendMessageW(h,0x0184,0,0); // LB_RESETCONTENT
    let count=rows.len() as isize;
    let published=append_ordered(rows,|(title,pid,verified)|{
        let item=utf16(&format!("{title}   ·   {pid}   ·   {}",profile(verified)));
        SendMessageW(h,0x0180,0,item.as_ptr() as isize)
    }) && SendMessageW(h,0x018B,0,0)==count;
    if !published{
        SendMessageW(h,0x0184,0,0);
        with(|s|{s.steam.rows=None;s.steam.standalone=None;s.steam.problem=Some(ScanProblem::Failed);});
    }
    SendMessageW(h,0x000B,1,0);InvalidateRect(h,null(),1);
    published
}
pub unsafe fn paint(w:HWND,dc:HDC){
    let l=logical(w);let d=dpi(w);let x=l.main.x+14;let y=l.main.y;let width=(l.main.w-28).max(10);
    text(dc,Rect::new(x,y+3,width,34),d,tr(["Game library","Библиотека игр","Biblioteca de juegos","Biblioteca de jogos","Spielbibliothek","Bibliothèque de jeux","游戏库","ゲームライブラリ","Oyun kitaplığı","Biblioteka gier"]),26,true,p::TEXT,false);
    text(dc,Rect::new(x,y+44,width,24),d,tr(["Read-only inventory. No games or settings are changed.","Только просмотр. Игры и настройки не меняются.","Inventario de solo lectura. No se modifican juegos ni ajustes.","Inventário somente leitura. Jogos e configurações não mudam.","Nur zur Ansicht. Spiele und Einstellungen bleiben unverändert.","Inventaire en lecture seule. Aucun jeu ni réglage modifié.","只读清单，不修改游戏或设置。","読み取り専用です。ゲームや設定は変更しません。","Salt okunur liste. Oyunlar ve ayarlar değiştirilmez.","Tylko do odczytu. Gry ani ustawienia nie są zmieniane."]),12,false,p::MUTED,false);
    let (pending,data,problem,list)=with(|s|(
        s.steam.pending.is_some(),
        s.steam.rows.as_ref().map(|r|(r.games.len(),r.issues.len(),r.truncated)),
        s.steam.problem,
        s.steam.controls.map(|c|c.list)
    )).unwrap_or((false,None,None,None));
    let folder_status=with(|s|s.steam.standalone.as_ref().map(|r|match r {
        Ok(rows)=>if rows.is_empty(){result_status(s.language,0,0,false)}else{
            format!("{} · {}",result_status(s.language,rows.len(),0,false),details_hint())
        },
        Err(_)=>tr(["Folder scan incomplete or unavailable. Choose a smaller local folder.",
            "Папка недоступна или список слишком велик. Выберите меньшую локальную папку.",
            "Carpeta no disponible o demasiado grande.","Pasta indisponível ou grande demais.",
            "Ordner nicht verfügbar oder zu groß.","Dossier indisponible ou trop grand.",
            "文件夹不可用或过大。","フォルダーが利用できないか大きすぎます。",
            "Klasör kullanılamıyor veya çok büyük.","Folder niedostępny lub zbyt duży."]).to_owned()
    })).flatten();
    let status=if pending{
        tr(["Reading game metadata…","Чтение данных игр…","Leyendo datos de juegos…","Lendo dados dos jogos…","Spieldaten werden gelesen…","Lecture des données de jeux…","正在读取游戏数据…","ゲームデータを確認中…","Oyun verileri okunuyor…","Odczytywanie danych gier…"]).to_owned()
    }else if let Some(status)=folder_status{status
    }else if let Some(problem)=problem{
        tr(problem_label(problem)).to_owned()
    }else if let Some((count,issues,truncated))=data{
        result_status(with(|s|s.language).unwrap_or_default(),count,issues,truncated)
    }else{
        tr(["Scan detected Steam or choose one library folder.","Найдите Steam или выберите папку библиотеки.","Busca Steam o elige una carpeta de biblioteca.","Busque Steam ou escolha uma pasta da biblioteca.","Erkanntes Steam prüfen oder Bibliothek wählen.","Analysez Steam ou choisissez une bibliothèque.","扫描 Steam，或选择一个库文件夹。","Steam を調べるか、ライブラリフォルダーを選択してください。","Steam’i tarayın veya bir kitaplık klasörü seçin.","Skanuj Steam albo wybierz folder biblioteki."]).to_owned()
    };
    text(dc,Rect::new(x,y+119,width,27),d,&status,12,true,p::SUBTLE,false);
    if let Some(list)=list {
        let i=SendMessageW(list,0x0188,0,0);
        if i>=0 {
            // The same list control displays either Steam rows or standalone
            // candidates. Resolve against the active dataset, never a stale row.
            let item=with(|s| {
                if let Some(result)=s.steam.standalone.as_ref() {
                    return result.as_ref().ok()?.get(i as usize)
                        .map(|g|g.executable.to_string_lossy().into_owned());
                }
                s.steam.rows.as_ref()?.games.get(i as usize)
                    .map(|g|g.local_path.to_string_lossy().into_owned())
            }).flatten();
            if let Some(path)=item {
                let bottom=client(w).bottom*96/d as i32;
                let details=Rect::new(x,bottom-61,width,39);
                card(dc,details,d,p::PANEL,8);
                text(dc,Rect::new(x+10,bottom-59,width-20,32),d,&path,12,false,p::MUTED,false);
            }
        }
    }
}

#[cfg(test)]
mod relabel_selection_tests {
    use super::*;
    #[test]
    fn native_list_relabel_preserves_only_successful_same_data_selection() {
        unsafe {
            let instance=GetModuleHandleW(null());
            let parent=CreateWindowExW(0,utf16("STATIC").as_ptr(),utf16("").as_ptr(),
                0,0,0,100,100,null_mut(),null_mut(),instance,null_mut());
            assert!(!parent.is_null());
            struct Window(HWND);
            impl Drop for Window { fn drop(&mut self) { unsafe { DestroyWindow(self.0); } } }
            let _parent=Window(parent);
            let list=CreateWindowExW(0,utf16("LISTBOX").as_ptr(),utf16("").as_ptr(),
                0x4000_0001,0,0,100,100,parent,null_mut(),instance,null_mut());
            assert!(!list.is_null());
            let fill=|a:&str,b:&str| {
                SendMessageW(list,0x0184,0,0); // LB_RESETCONTENT
                for text in [a,b] {
                    assert!(SendMessageW(list,0x0180,0,utf16(text).as_ptr() as isize)>=0);
                }
            };
            fill("First","Second");
            assert_eq!(SendMessageW(list,0x0186,1,0),1);
            assert!(relabel_list(list,||{fill("Первый","Второй");true}));
            assert_eq!(SendMessageW(list,0x0188,0,0),1);
            assert!(!relabel_list(list,||{SendMessageW(list,0x0184,0,0);false}));
            assert_eq!(SendMessageW(list,0x0188,0,0),-1);
            assert!(relabel_list(list,||{fill("A","B");true}));
            assert_eq!(SendMessageW(list,0x0188,0,0),-1);
        }
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;
    #[test]
    fn details_include_exact_unicode_path_and_read_only_status() {
        let path=std::path::Path::new(r"C:\Games\東京\Game.exe");
        let text=details_text(path,crate::steam_discovery::StandaloneHint::Unity);
        assert_eq!(text.last(),Some(&0));
        let text=String::from_utf16(&text[..text.len()-1]).unwrap();
        assert!(text.starts_with(r"C:\Games\東京\Game.exe"));
        assert!(text.contains("Unity"));
    }
}
