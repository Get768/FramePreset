//! Compile-time catalogs for the native preview, with stable IDs for the parity roadmap.

pub const LOCALES: [(&str, &str); 10] = [
    ("en-US","English"), ("ru","Русский"), ("es","Español"), ("pt-BR","Português (Brasil)"),
    ("de","Deutsch"), ("fr","Français"), ("zh-Hans","简体中文"), ("ja","日本語"), ("tr","Türkçe"), ("pl","Polski"),
];
pub const SHIPPED: usize = LOCALES.len();

pub fn id(name: &str) -> Option<usize> {
    if name.len()>96 || !name.is_ascii() { return None; }
    let base=name.trim().split(['.','@']).next()?.to_ascii_lowercase().replace('_',"-");
    let mut parts=base.split('-');
    let language=parts.next()?;
    let mut traditional=false;
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b|b.is_ascii_alphanumeric()) { return None; }
        traditional |= matches!(part,"hant"|"tw"|"hk"|"mo");
    }
    LOCALES.iter().position(|(tag,_)|
        tag.split('-').next()==Some(language) && !(language=="zh"&&traditional))
}
pub fn best<'a>(tags: impl IntoIterator<Item=&'a str>) -> usize {
    tags.into_iter().filter_map(id).find(|n|*n<SHIPPED).unwrap_or(0)
}

#[derive(Clone, Copy)]
pub struct Copy {
    pub title:&'static str, pub overview:&'static str, pub header:&'static str,
    pub hero:&'static str, pub hint:&'static str, pub enabled:&'static str, pub disabled:&'static str,
    pub start:&'static str, pub stop:&'static str, pub metrics:&'static str,
    pub cpu:&'static str, pub memory:&'static str, pub foreground:&'static str,
    pub no_target:&'static str, pub system:&'static str, pub hud_header:&'static str,
    pub awaiting:&'static str, pub cpu_short:&'static str, pub ram_short:&'static str, pub failed:&'static str,
}
pub fn copy(language:usize)->Copy { PACKS.get(language).copied().unwrap_or(PACKS[0]) }
static PACKS:[Copy;10]=[
    Copy {
        title:"FramePreset Rust Preview",
        overview:"Overview",
        header:"SYSTEM MONITOR   /   RUST PREVIEW",
        hero:"Performance HUD",
        hint:"One click. Automatic foreground detection.",
        enabled:"Overlay is running",
        disabled:"Overlay is off",
        start:"Start overlay",
        stop:"Stop overlay",
        metrics:"SYSTEM METRICS",
        cpu:"CPU load",
        memory:"Memory in use",
        foreground:"FOREGROUND",
        no_target:"No tracked window",
        system:"System metrics only",
        hud_header:"FRAMEPRESET   /   SYSTEM ONLY",
        awaiting:"Waiting for a foreground app",
        cpu_short:"CPU",
        ram_short:"RAM",
        failed:"Could not start the overlay.",
    },
    Copy {
        title:"FramePreset — версия на Rust",
        overview:"Обзор",
        header:"МОНИТОР СИСТЕМЫ   /   ВЕРСИЯ НА RUST",
        hero:"Оверлей производительности",
        hint:"Один клик. Активное приложение определяется автоматически.",
        enabled:"Оверлей запущен",
        disabled:"Оверлей выключен",
        start:"Запустить оверлей",
        stop:"Остановить оверлей",
        metrics:"ПОКАЗАТЕЛИ СИСТЕМЫ",
        cpu:"Нагрузка ЦП",
        memory:"Использование памяти",
        foreground:"АКТИВНОЕ ОКНО",
        no_target:"Нет отслеживаемого окна",
        system:"Только показатели системы",
        hud_header:"FRAMEPRESET   /   ТОЛЬКО СИСТЕМА",
        awaiting:"Ожидание активного приложения",
        cpu_short:"ЦП",
        ram_short:"ОЗУ",
        failed:"Не удалось запустить оверлей.",
    },
    Copy {
        title:"FramePreset Rust (versión preliminar)",
        overview:"Resumen",
        header:"MONITOR DEL SISTEMA   /   VERSIÓN RUST",
        hero:"Superposición de rendimiento",
        hint:"Detecta la aplicación activa con un solo clic.",
        enabled:"Superposición activa",
        disabled:"Superposición desactivada",
        start:"Iniciar superposición",
        stop:"Detener superposición",
        metrics:"MÉTRICAS DEL SISTEMA",
        cpu:"Carga de CPU",
        memory:"Memoria en uso",
        foreground:"PRIMER PLANO",
        no_target:"Sin ventana detectada",
        system:"Solo métricas del sistema",
        hud_header:"FRAMEPRESET   /   SOLO SISTEMA",
        awaiting:"Esperando una aplicación activa",
        cpu_short:"CPU",
        ram_short:"RAM",
        failed:"No se pudo iniciar la superposición.",
    },
    Copy {
        title:"FramePreset Rust (prévia)",
        overview:"Visão geral",
        header:"MONITOR DO SISTEMA   /   VERSÃO RUST",
        hero:"Overlay de desempenho",
        hint:"Detecta a janela ativa com um clique.",
        enabled:"Overlay ativo",
        disabled:"Overlay desligado",
        start:"Iniciar overlay",
        stop:"Parar overlay",
        metrics:"MÉTRICAS DO SISTEMA",
        cpu:"Carga da CPU",
        memory:"Memória em uso",
        foreground:"PRIMEIRO PLANO",
        no_target:"Nenhuma janela detectada",
        system:"Apenas métricas do sistema",
        hud_header:"FRAMEPRESET   /   APENAS SISTEMA",
        awaiting:"Aguardando um aplicativo em primeiro plano",
        cpu_short:"CPU",
        ram_short:"RAM",
        failed:"Não foi possível iniciar o overlay.",
    },
    Copy {
        title:"FramePreset Rust (Vorschau)",
        overview:"Übersicht",
        header:"SYSTEMMONITOR   /   RUST-VORSCHAU",
        hero:"Leistungs-Overlay",
        hint:"Erkennt das aktive Fenster mit einem Klick.",
        enabled:"Overlay läuft",
        disabled:"Overlay ist aus",
        start:"Overlay starten",
        stop:"Overlay beenden",
        metrics:"SYSTEMWERTE",
        cpu:"CPU-Auslastung",
        memory:"Belegter Arbeitsspeicher",
        foreground:"VORDERGRUND",
        no_target:"Kein erkanntes Fenster",
        system:"Nur Systemwerte",
        hud_header:"FRAMEPRESET   /   NUR SYSTEM",
        awaiting:"Warte auf eine App im Vordergrund",
        cpu_short:"CPU",
        ram_short:"RAM",
        failed:"Overlay konnte nicht starten.",
    },
    Copy {
        title:"FramePreset Rust (aperçu)",
        overview:"Vue d’ensemble",
        header:"MONITEUR SYSTÈME   /   APERÇU RUST",
        hero:"Superposition de performances",
        hint:"Détecte la fenêtre active en un clic.",
        enabled:"Superposition active",
        disabled:"Superposition désactivée",
        start:"Démarrer la superposition",
        stop:"Arrêter la superposition",
        metrics:"MESURES SYSTÈME",
        cpu:"Charge CPU",
        memory:"Mémoire utilisée",
        foreground:"PREMIER PLAN",
        no_target:"Aucune fenêtre détectée",
        system:"Mesures système uniquement",
        hud_header:"FRAMEPRESET   /   SYSTÈME UNIQUEMENT",
        awaiting:"En attente d’une application au premier plan",
        cpu_short:"CPU",
        ram_short:"RAM",
        failed:"La superposition n’a pas pu démarrer.",
    },
    Copy {
        title:"FramePreset Rust 预览版",
        overview:"概览",
        header:"系统监视器 / RUST 预览版",
        hero:"性能悬浮窗",
        hint:"一键启动，自动识别前台窗口。",
        enabled:"悬浮窗正在运行",
        disabled:"悬浮窗已关闭",
        start:"启动悬浮窗",
        stop:"停止悬浮窗",
        metrics:"系统指标",
        cpu:"CPU 负载",
        memory:"已用内存",
        foreground:"前台窗口",
        no_target:"未检测到窗口",
        system:"仅显示系统指标",
        hud_header:"FRAMEPRESET / 仅系统指标",
        awaiting:"正在等待前台应用",
        cpu_short:"CPU",
        ram_short:"内存",
        failed:"无法启动悬浮窗。",
    },
    Copy {
        title:"FramePreset Rust プレビュー",
        overview:"概要",
        header:"システムモニター / RUST プレビュー",
        hero:"パフォーマンスオーバーレイ",
        hint:"ワンクリックで前面のアプリを自動検出します。",
        enabled:"オーバーレイは実行中です",
        disabled:"オーバーレイは停止中です",
        start:"オーバーレイを起動",
        stop:"オーバーレイを停止",
        metrics:"システム指標",
        cpu:"CPU 使用率",
        memory:"使用中のメモリ",
        foreground:"前面のウィンドウ",
        no_target:"追従中のウィンドウはありません",
        system:"システム指標のみ",
        hud_header:"FRAMEPRESET / システム指標のみ",
        awaiting:"前面のアプリを待機しています",
        cpu_short:"CPU",
        ram_short:"メモリ",
        failed:"オーバーレイを起動できませんでした。",
    },
    Copy {
        title:"FramePreset Rust Önizleme",
        overview:"Genel bakış",
        header:"SİSTEM İZLEME / RUST ÖNİZLEME",
        hero:"Performans katmanı",
        hint:"Tek tıklamayla ön plandaki uygulamayı algılar.",
        enabled:"Ekran katmanı çalışıyor",
        disabled:"Ekran katmanı kapalı",
        start:"Ekran katmanını başlat",
        stop:"Ekran katmanını durdur",
        metrics:"SİSTEM ÖLÇÜMLERİ",
        cpu:"CPU yükü",
        memory:"Kullanılan bellek",
        foreground:"ÖN PLAN",
        no_target:"İzlenen pencere yok",
        system:"Yalnızca sistem ölçümleri",
        hud_header:"FRAMEPRESET / YALNIZCA SİSTEM",
        awaiting:"Ön planda bir uygulama bekleniyor",
        cpu_short:"CPU",
        ram_short:"RAM",
        failed:"Ekran katmanı başlatılamadı.",
    },
    Copy {
        title:"FramePreset Rust (wersja próbna)",
        overview:"Przegląd",
        header:"MONITOR SYSTEMU   /   WERSJA RUST",
        hero:"Nakładka wydajności",
        hint:"Wykrywa aktywne okno jednym kliknięciem.",
        enabled:"Nakładka działa",
        disabled:"Nakładka wyłączona",
        start:"Uruchom nakładkę",
        stop:"Zatrzymaj nakładkę",
        metrics:"PARAMETRY SYSTEMU",
        cpu:"Obciążenie CPU",
        memory:"Używana pamięć",
        foreground:"PIERWSZY PLAN",
        no_target:"Nie wykryto okna",
        system:"Tylko parametry systemu",
        hud_header:"FRAMEPRESET   /   TYLKO SYSTEM",
        awaiting:"Oczekiwanie na aktywną aplikację",
        cpu_short:"CPU",
        ram_short:"RAM",
        failed:"Nie udało się uruchomić nakładki.",
    },
];
static RECORDING:[[&str;10]; 21]=[
    ["Open CSV…","Открыть CSV…","Abrir CSV…","Abrir CSV…","CSV öffnen…","Ouvrir un CSV…","打开 CSV…","CSV を開く…","CSV’yi aç…","Otwórz CSV…"],
    ["Back to overview","Назад к обзору","Volver al resumen","Voltar à visão geral","Zur Übersicht","Retour à la vue d’ensemble","返回概览","概要に戻る","Genel bakışa dön","Wróć do przeglądu"],
    ["Apply PID","Выбрать PID","Aplicar PID","Aplicar PID","PID übernehmen","Appliquer le PID","应用 PID","PID を適用","PID’yi uygula","Zastosuj PID"],
    ["Choose a local .csv file, not a shortcut or redirected location.","Выберите локальный файл .csv без ярлыков и перенаправлений.","Elige un archivo .csv local, no un acceso directo ni una ubicación redirigida.","Escolha um .csv local, não um atalho ou local redirecionado.","Wähle eine lokale .csv-Datei ohne Verknüpfung oder Umleitung.","Choisissez un fichier .csv local, sans raccourci ni redirection.","请选择本地 .csv 文件，不要使用快捷方式或重定向位置。","ショートカットやリダイレクト先ではなくローカルの .csv ファイルを選んでください。","Kısayol veya yönlendirme yerine yerel bir .csv dosyası seçin.","Wybierz lokalny plik .csv, nie skrót ani przekierowaną lokalizację."],
    ["Cannot open the CSV. Close any program writing to it and try again.","Не удалось открыть CSV. Закройте программу, которая пишет в файл, и повторите.","No se pudo abrir el CSV. Cierra el programa que escribe en él y vuelve a intentarlo.","Não foi possível abrir o CSV. Feche o programa que grava nele e tente novamente.","CSV lässt sich nicht öffnen. Schließe Programme, die in die Datei schreiben, und versuche es erneut.","Impossible d’ouvrir le CSV. Fermez le programme qui y écrit, puis réessayez.","无法打开 CSV。请关闭正在写入该文件的程序后重试。","CSV を開けません。書き込み中のプログラムを閉じて再試行してください。","CSV açılamadı. Dosyaya yazan programı kapatıp yeniden deneyin.","Nie można otworzyć CSV. Zamknij program zapisujący plik i spróbuj ponownie."],
    ["CSV exceeds the 64 MiB limit.","Размер CSV превышает 64 МиБ.","El CSV supera el límite de 64 MiB.","O CSV excede o limite de 64 MiB.","CSV überschreitet das Limit von 64 MiB.","Le CSV dépasse la limite de 64 Mio.","CSV 超过 64 MiB 限制。","CSV が 64 MiB の上限を超えています。","CSV, 64 MiB sınırını aşıyor.","CSV przekracza limit 64 MiB."],
    ["More than 32 swap chains in the selected process. Record a shorter interval.","В выбранном процессе больше 32 цепочек кадров. Запишите более короткий интервал.","Más de 32 cadenas de intercambio en el proceso seleccionado. Graba un intervalo más corto.","Mais de 32 cadeias de apresentação no processo selecionado. Grave um intervalo mais curto.","Mehr als 32 Swapchains im gewählten Prozess. Zeichne einen kürzeren Zeitraum auf.","Plus de 32 chaînes de présentation dans le processus choisi. Enregistrez un intervalle plus court.","所选进程中有超过 32 个交换链。请缩短录制时间。","選択したプロセスに 32 個を超えるスワップチェーンがあります。より短い区間を記録してください。","Seçilen işlemde 32'den fazla takas zinciri var. Daha kısa bir aralık kaydedin.","Ponad 32 łańcuchy wymiany w wybranym procesie. Nagraj krótszy przedział."],
    ["Several processes are recorded. Enter a PID and choose Apply PID.","В записи несколько процессов. Введите PID и нажмите «Выбрать PID».","Hay varios procesos en la grabación. Introduce un PID y elige Aplicar PID.","Há vários processos na gravação. Informe o PID e escolha Aplicar PID.","Die Aufzeichnung enthält mehrere Prozesse. Gib eine PID ein und wähle PID übernehmen.","Plusieurs processus figurent dans l’enregistrement. Saisissez un PID, puis appliquez-le.","记录包含多个进程。请输入 PID 并选择应用 PID。","複数のプロセスが記録されています。PID を入力して適用してください。","Birden fazla işlem kaydedilmiş. PID girip uygulayın.","Nagranie zawiera kilka procesów. Wpisz PID i wybierz Zastosuj PID."],
    ["Enter a positive process ID or leave it blank.","Введите положительный PID или оставьте поле пустым.","Introduce un ID de proceso positivo o déjalo en blanco.","Insira um ID de processo positivo ou deixe o campo em branco.","Gib eine positive Prozess-ID ein oder lass das Feld leer.","Saisissez un ID de processus positif ou laissez le champ vide.","请输入正数 PID，或将此字段留空。","正のプロセス ID を入力するか、空欄のままにしてください。","Pozitif bir işlem kimliği girin veya alanı boş bırakın.","Wpisz dodatni identyfikator procesu albo pozostaw pole puste."],
    ["Expected a PresentMon CSV with v1 metrics.","Нужен CSV от PresentMon с метриками v1.","Se necesita un CSV de PresentMon con métricas v1.","É necessário um CSV do PresentMon com métricas v1.","Erwartet wird eine PresentMon-CSV mit v1-Metriken.","Un CSV de PresentMon avec des mesures v1 est requis.","需要包含 v1 指标的 PresentMon CSV。","v1 指標を含む PresentMon CSV が必要です。","v1 ölçümleri içeren bir PresentMon CSV dosyası gerekiyor.","Wymagany jest CSV PresentMon z metrykami v1."],
    ["No valid frame intervals for the selected process.","Для выбранного процесса нет подходящих интервалов кадра.","No hay intervalos de fotogramas válidos para el proceso seleccionado.","Sem intervalos de quadros válidos para o processo selecionado.","Keine gültigen Framezeiten für den gewählten Prozess.","Aucun intervalle d’image valide pour le processus sélectionné.","所选进程没有有效的帧间隔数据。","選択したプロセスに有効なフレーム間隔がありません。","Seçilen işlem için geçerli kare aralığı yok.","Brak prawidłowych odstępów klatek dla wybranego procesu."],
    ["Unsupported or damaged CSV recording.","Формат CSV не поддерживается или файл повреждён.","Grabación CSV no compatible o dañada.","Gravação CSV não compatível ou danificada.","CSV-Aufzeichnung wird nicht unterstützt oder ist beschädigt.","Enregistrement CSV non pris en charge ou endommagé.","CSV 记录格式不受支持或文件已损坏。","CSV 記録が未対応または破損しています。","CSV kaydı desteklenmiyor veya bozuk.","Nieobsługiwane lub uszkodzone nagranie CSV."],
    ["Open a PresentMon CSV","Открыть CSV от PresentMon","Abrir un CSV de PresentMon","Abrir um CSV do PresentMon","PresentMon-CSV öffnen","Ouvrir un CSV de PresentMon","打开 PresentMon CSV","PresentMon CSV を開く","PresentMon CSV dosyasını aç","Otwórz CSV PresentMon"],
    ["CSV recording","Запись CSV","Grabación CSV","Gravação CSV","CSV-Aufzeichnung","Enregistrement CSV","CSV 记录","CSV 記録","CSV kaydı","Nagranie CSV"],
    ["Recorded frames, not live FPS","Записанные кадры, не текущий FPS","Fotogramas grabados, no FPS en directo","Quadros gravados, não FPS ao vivo","Aufgezeichnete Frames, keine Live-FPS","Images enregistrées, pas de FPS en direct","历史帧数据，非实时帧率","記録済みフレーム（ライブ FPS ではありません）","Kaydedilmiş kareler, canlı FPS değil","Zapisane klatki, nie FPS na żywo"],
    ["CSV process ID (optional)","PID в CSV (необязательно)","ID de proceso del CSV (opcional)","ID do processo no CSV (opcional)","Prozess-ID in der CSV (optional)","ID de processus du CSV (facultatif)","CSV 进程 ID（可选）","CSV のプロセス ID（任意）","CSV işlem kimliği (isteğe bağlı)","ID procesu w CSV (opcjonalnie)"],
    ["Reading local CSV…","Чтение локального CSV…","Leyendo el CSV local…","Lendo CSV local…","Lokale CSV wird gelesen…","Lecture du CSV local…","正在读取本地 CSV…","ローカル CSV を読み込んでいます…","Yerel CSV okunuyor…","Odczytywanie lokalnego CSV…"],
    ["Average","Средний","Promedio","Média","Durchschnitt","Moyenne","平均值","平均","Ortalama","Średnia"],
    ["Samples","Измерения","Muestras","Amostras","Messwerte","Mesures","采样数","サンプル数","Örnekler","Próbki"],
    ["Last frame","Последний кадр","Último fotograma","Último quadro","Letzter Frame","Dernière image","最近一帧","直近のフレーム","Son kare","Ostatnia klatka"],
    ["Frame time (ms)","Время кадра (мс)","Tiempo de fotograma (ms)","Tempo de quadro (ms)","Framezeit (ms)","Temps d’image (ms)","帧时间（毫秒）","フレーム時間 (ms)","Kare süresi (ms)","Czas klatki (ms)"],
];

pub fn recording(language:usize,english:&str)->Option<&'static str> {
    RECORDING.iter().find(|row| row[0]==english).map(|row|row.get(language).copied().unwrap_or(row[0]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn stable_ids_and_names() {
        for (i,(tag,name)) in LOCALES.iter().enumerate() {
            assert_eq!(id(tag),Some(i)); assert!(!name.is_empty());
            assert!(!LOCALES[..i].iter().any(|(t,_)|t==tag));
        }
    }
    #[test] fn locale_fallback_is_honest() {
        assert_eq!(id("ru_RU.UTF-8"),Some(1)); assert_eq!(id("zh-CN"),Some(6));
        assert_eq!(id("zh-Hant-HK"),None); assert_eq!(id("..\\ru"),None);
        assert_eq!(best(["ja-JP","ru-RU","en-US"]),7); assert_eq!(best(["ko-KR"]),0);
        assert_eq!(copy(1).start,"Запустить оверлей");
        assert_eq!(copy(999).start,copy(0).start);
        for id in 0..SHIPPED {
            let lex=copy(id);
            assert!(!lex.stop.is_empty() && !lex.hud_header.is_empty());
            assert!(RECORDING.iter().all(|row|!row[id].trim().is_empty()));
            assert!(recording(id,"Open CSV…").is_some());
            assert!(recording(id,"More than 32 swap chains in the selected process. Record a shorter interval.").unwrap().contains("32"));
        }
        assert_eq!(recording(999,"Open CSV…"),Some("Open CSV…"));
    }
}


#[derive(Clone,Copy)]
pub enum SummaryText {Button,Title,TextFile,Saved,LocalFile,NameExists,Failed}

pub fn summary_text(language:usize,message:SummaryText)->&'static str {
    let labels=&SUMMARY_TEXT[message as usize];
    labels.get(language).copied().unwrap_or(labels[0])
}

// Same language order as LOCALES. The exported text itself uses stable English fields.
const SUMMARY_TEXT:[[&str;SHIPPED];7]=[
    ["Save summary…","Сохранить сводку…","Guardar resumen…","Salvar resumo…","Bericht speichern…","Enregistrer le résumé…","保存摘要…","概要を保存…","Özeti kaydet…","Zapisz podsumowanie…"],
    ["Save the offline frame summary","Сохранить сводку по записи","Guardar el resumen de la grabación","Salvar o resumo da gravação","Zusammenfassung der Aufzeichnung speichern","Enregistrer le résumé de l’enregistrement","保存离线帧摘要","記録したフレームの概要を保存","Kayıt özetini kaydet","Zapisz podsumowanie nagrania"],
    ["Text files","Текстовые файлы","Archivos de texto","Arquivos de texto","Textdateien","Fichiers texte","文本文件","テキスト ファイル","Metin dosyaları","Pliki tekstowe"],
    ["Summary saved.","Сводка сохранена.","Resumen guardado.","Resumo salvo.","Bericht gespeichert.","Résumé enregistré.","摘要已保存。","概要を保存しました。","Özet kaydedildi.","Zapisano podsumowanie."],
    ["Choose a new .txt file on a fixed local drive.","Выберите новый файл .txt на локальном диске.","Elige un archivo .txt nuevo en un disco local fijo.","Escolha um novo arquivo .txt em um disco local fixo.","Wähle eine neue .txt-Datei auf einem lokalen Laufwerk.","Choisissez un nouveau fichier .txt sur un disque local fixe.","请在本地固定驱动器上选择新的 .txt 文件。","ローカルの固定ドライブに新しい .txt ファイルを選んでください。","Sabit bir yerel sürücüde yeni bir .txt dosyası seçin.","Wybierz nowy plik .txt na lokalnym dysku stałym."],
    ["That file already exists. Choose a new name.","Такой файл уже есть. Выберите другое имя.","Ese archivo ya existe. Elige otro nombre.","Esse arquivo já existe. Escolha outro nome.","Die Datei existiert bereits. Wähle einen neuen Namen.","Ce fichier existe déjà. Choisissez un autre nom.","该文件已存在。请选择其他名称。","ファイルが既にあります。別の名前を選んでください。","Bu dosya zaten var. Başka bir ad seçin.","Ten plik już istnieje. Wybierz inną nazwę."],
    ["Could not save the summary.","Не удалось сохранить сводку.","No se pudo guardar el resumen.","Não foi possível salvar o resumo.","Der Bericht konnte nicht gespeichert werden.","Impossible d’enregistrer le résumé.","无法保存摘要。","概要を保存できませんでした。","Özet kaydedilemedi.","Nie udało się zapisać podsumowania."],
];

#[cfg(test)]
#[test]
fn summary_labels_cover_shipped_languages() {
    use SummaryText::*;
    for message in [Button,Title,TextFile,Saved,LocalFile,NameExists,Failed] {
        let english=summary_text(0,message);
        assert_eq!(summary_text(SHIPPED,message),english);
        for id in 1..SHIPPED {
            let text=summary_text(id,message);
            assert!(!text.is_empty() && text!=english);
        }
    }
}
