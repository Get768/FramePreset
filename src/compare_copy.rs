//! Comparison labels ordered by the application's stable locale table.
use crate::i18n::SHIPPED;

#[derive(Clone,Copy)]
pub enum Text {
    Title,ChooseBefore,ChooseAfter,Back,Run,Before,After,Window,NotDisplayed,
    ChooseBoth,Reading,Measure,Samples,Rate,Mean,P95,Coverage,Conditions,Metadata,
    SameFile,Failed,OpenError,InvalidTrace,MixedStreams,ChangedStream,TooShort,
    Gap,TooDense,DifferentApp,DifferentApi,
}

pub fn copy(locale:usize,id:Text)->&'static str {
    let labels=&CATALOG[id as usize];
    labels.get(locale).copied().unwrap_or(labels[0])
}

const CATALOG:[[&str;SHIPPED];30]=[
    ["Compare recordings","Сравнение записей","Comparar grabaciones","Comparar gravações","Aufzeichnungen vergleichen","Comparer les captures","比较记录","記録を比較","Kayıtları karşılaştır","Porównaj nagrania"],
    ["Choose before…","Выбрать «до»…","Elegir antes…","Escolher antes…","Vorher wählen…","Choisir avant…","选择前测…","変更前を選択…","Önceyi seç…","Wybierz przed…"],
    ["Choose after…","Выбрать «после»…","Elegir después…","Escolher depois…","Nachher wählen…","Choisir après…","选择后测…","変更後を選択…","Sonrayı seç…","Wybierz po…"],
    ["Back","Назад","Volver","Voltar","Zurück","Retour","返回","戻る","Geri","Wróć"],
    ["Compare","Сравнить","Comparar","Comparar","Vergleichen","Comparer","比较","比較","Karşılaştır","Porównaj"],
    ["Before","До","Antes","Antes","Vorher","Avant","前测","変更前","Önce","Przed"],
    ["After","После","Después","Depois","Nachher","Après","后测","変更後","Sonra","Po"],
    ["Matched window: first 5 seconds after each recording’s first Present.","Срез: первые 5 секунд от первого Present каждой записи.","Tramo: 5 segundos desde el primer Present de cada grabación.","Trecho: 5 segundos a partir do primeiro Present de cada gravação.","Abschnitt: 5 Sekunden ab dem ersten Present jeder Aufnahme.","Fenêtre : 5 secondes après le premier Present de chaque capture.","统一窗口：每份记录首次 Present 后的 5 秒。","比較区間：各記録の最初の Present から 5 秒間。","Eşit aralık: her kayıttaki ilk Present sonrası 5 saniye.","Zakres: 5 sekund od pierwszego Present każdego nagrania."],
    ["Present calls, not displayed FPS. Use the same test scenario.","Вызовы Present, не FPS на экране. Повторите один и тот же тест.","Llamadas Present, no FPS mostrados. Repite el mismo escenario.","Chamadas Present, não FPS exibidos. Repita o mesmo cenário.","Present-Aufrufe, keine angezeigten FPS. Nutze dieselbe Testszene.","Appels Present, pas FPS affichés. Reprenez la même scène de test.","统计 Present 调用而非显示帧率。请使用相同测试场景。","表示 FPS ではなく Present 呼び出し。同じ場面でテストしてください。","Ekran FPS’si değil, Present çağrıları. Aynı test sahnesini kullanın.","Wywołania Present, nie wyświetlane FPS. Użyj tej samej sceny."],
    ["Choose the two local CSV recordings.","Выберите две локальные записи CSV.","Elige dos grabaciones CSV locales.","Escolha duas gravações CSV locais.","Wähle zwei lokale CSV-Aufnahmen.","Choisissez deux captures CSV locales.","请选择两个本地 CSV 记录。","ローカルの CSV 記録を 2 つ選択します。","İki yerel CSV kaydı seçin.","Wybierz dwa lokalne nagrania CSV."],
    ["Reading both recordings…","Чтение обеих записей…","Leyendo ambas grabaciones…","Lendo as duas gravações…","Beide Aufnahmen werden gelesen…","Lecture des deux captures…","正在读取两份记录…","2 つの記録を読み込み中…","İki kayıt okunuyor…","Odczyt obu nagrań…"],
    ["Measurement","Показатель","Medición","Medida","Messwert","Mesure","测量值","測定値","Ölçüm","Pomiar"],
    ["Measured samples","Измерений","Muestras medidas","Amostras medidas","Messproben","Mesures utilisées","测量样本","測定サンプル","Ölçüm sayısı","Liczba próbek"],
    ["Present calls/s","Вызовы Present/с","Llamadas Present/s","Chamadas Present/s","Present-Aufrufe/s","Appels Present/s","Present 调用/秒","Present 回数/秒","Present çağrısı/sn","Wywołania Present/s"],
    ["Mean interval (ms)","Средний интервал (мс)","Intervalo medio (ms)","Intervalo médio (ms)","Mittleres Intervall (ms)","Intervalle moyen (ms)","平均间隔（毫秒）","平均間隔（ms）","Ortalama aralık (ms)","Średni odstęp (ms)"],
    ["P95 interval (ms)","Интервал P95 (мс)","Intervalo P95 (ms)","Intervalo P95 (ms)","P95-Intervall (ms)","Intervalle P95 (ms)","P95 间隔（毫秒）","P95 間隔（ms）","P95 aralığı (ms)","Odstęp P95 (ms)"],
    ["Measured duration (s)","Длительность измерений (с)","Duración medida (s)","Duração medida (s)","Gemessene Dauer (s)","Durée mesurée (s)","实测时长（秒）","測定時間（秒）","Ölçülen süre (sn)","Czas pomiaru (s)"],
    ["The difference does not establish a performance gain.","Разница сама по себе не доказывает прирост производительности.","La diferencia no demuestra una mejora de rendimiento.","A diferença não comprova ganho de desempenho.","Der Unterschied belegt keinen Leistungsgewinn.","L’écart ne démontre pas un gain de performances.","差异不能证明性能提升。","差が性能向上の証明になるわけではありません。","Fark, performans artışını kanıtlamaz.","Różnica nie dowodzi wzrostu wydajności."],
    ["App or API metadata is missing. Verify test conditions yourself.","Нет метаданных приложения или API. Сверьте условия теста.","Faltan datos de la app o la API. Comprueba las condiciones.","Faltam dados do aplicativo ou API. Confira as condições.","App- oder API-Daten fehlen. Prüfe die Testbedingungen.","Métadonnées d’application ou d’API manquantes. Vérifiez le test.","缺少应用或 API 元数据。请确认测试条件。","アプリまたは API の情報がありません。テスト条件を確認してください。","Uygulama veya API bilgisi eksik. Test koşullarını doğrulayın.","Brak danych aplikacji lub API. Sprawdź warunki testu."],
    ["Choose two different files; both choices point to one recording.","Выберите два разных файла: сейчас выбрана одна запись.","Elige dos archivos distintos; ambos apuntan a la misma grabación.","Escolha dois arquivos diferentes: é a mesma gravação.","Wähle zwei Dateien; beide Verweise zeigen auf dieselbe Aufnahme.","Choisissez deux fichiers distincts : c’est la même capture.","请选择两个不同文件：当前两项指向同一记录。","同じ記録が選択されています。別々のファイルを選んでください。","İki ayrı dosya seçin; seçimler aynı kayda işaret ediyor.","Wybierz dwa różne pliki; oba wskazują to samo nagranie."],
    ["Could not start the comparison.","Не удалось запустить сравнение.","No se pudo iniciar la comparación.","Não foi possível iniciar a comparação.","Der Vergleich konnte nicht gestartet werden.","Impossible de lancer la comparaison.","无法启动比较。","比較を開始できませんでした。","Karşılaştırma başlatılamadı.","Nie można uruchomić porównania."],
    ["Cannot read this local CSV (maximum 64 MiB).","Не удалось прочитать локальный CSV (до 64 МиБ).","No se puede leer este CSV local (máximo 64 MiB).","Não foi possível ler o CSV local (máximo de 64 MiB).","Lokale CSV nicht lesbar (maximal 64 MiB).","Impossible de lire ce CSV local (64 Mio maximum).","无法读取此本地 CSV（上限 64 MiB）。","ローカル CSV を読み込めません（最大 64 MiB）。","Yerel CSV okunamıyor (en çok 64 MiB).","Nie można odczytać lokalnego CSV (maks. 64 MiB)."],
    ["Expected a valid PresentMon v1 CSV with a Present timestamp.","Нужен корректный CSV PresentMon v1 с временем Present.","Se necesita un CSV PresentMon v1 válido con tiempo de Present.","É necessário um CSV PresentMon v1 válido com tempo de Present.","Eine gültige PresentMon-v1-CSV mit Present-Zeitstempel ist nötig.","Un CSV PresentMon v1 valide avec horodatage Present est requis.","需要包含 Present 时间戳的有效 PresentMon v1 CSV。","Present の時刻を含む有効な PresentMon v1 CSV が必要です。","Present zamanı içeren geçerli bir PresentMon v1 CSV gerekli.","Wymagany jest poprawny CSV PresentMon v1 z czasem Present."],
    ["Multiple PIDs or swap chains. Use a single-stream recording.","Несколько PID или цепочек кадров. Нужна запись одного потока.","Hay varios PID o cadenas de intercambio. Usa un solo flujo.","Há vários PIDs ou cadeias de troca. Use um único fluxo.","Mehrere PIDs oder Swapchains. Nutze eine Aufnahme mit einem Stream.","Plusieurs PID ou swap chains. Utilisez une capture monoflux.","存在多个 PID 或交换链。请使用单流记录。","複数の PID またはスワップチェーン。単一ストリームを使ってください。","Birden çok PID veya takas zinciri. Tek akışlı kayıt kullanın.","Wiele PID lub łańcuchów wymiany. Użyj nagrania jednego strumienia."],
    ["The app or graphics API changes during this recording.","В записи меняется приложение или графический API.","La app o API gráfica cambia en esta grabación.","O aplicativo ou a API gráfica muda durante a gravação.","App oder Grafik-API wechselt während der Aufnahme.","L’application ou l’API graphique change pendant la capture.","记录中的应用或图形 API 发生变化。","記録中にアプリまたはグラフィックス API が変化します。","Kayıt sırasında uygulama veya grafik API’si değişiyor.","W trakcie nagrania zmienia się aplikacja lub API graficzne."],
    ["This recording does not cover the full five-second window.","Запись не покрывает полное пятисекундное окно.","La grabación no cubre los cinco segundos completos.","A gravação não cobre os cinco segundos completos.","Die Aufnahme deckt keine vollen fünf Sekunden ab.","La capture ne couvre pas les cinq secondes complètes.","记录未覆盖完整的 5 秒窗口。","記録が 5 秒間の区間全体をカバーしていません。","Kayıt beş saniyelik aralığın tamamını kapsamıyor.","Nagranie nie obejmuje pełnych pięciu sekund."],
    ["Missing or inconsistent intervals in the matched window.","В окне пропущены интервалы или расходятся временные метки.","Faltan intervalos o no concuerdan dentro del tramo.","Há intervalos ausentes ou inconsistentes no trecho.","Fehlende oder widersprüchliche Intervalle im Abschnitt.","Intervalles manquants ou incohérents dans la fenêtre.","统一窗口内存在缺失或不一致的间隔。","比較区間に欠落または矛盾した間隔があります。","Eşit aralıkta eksik veya tutarsız süreler var.","W porównywanym zakresie brakuje odstępów lub są niespójne."],
    ["Too many measured intervals in this window.","Слишком много измеренных интервалов в окне.","Demasiados intervalos medidos en este tramo.","Há intervalos medidos demais neste trecho.","Zu viele gemessene Intervalle in diesem Abschnitt.","Trop d’intervalles mesurés dans cette fenêtre.","此窗口内的测量间隔过多。","区間内の測定間隔が多すぎます。","Aralıkta çok fazla ölçüm var.","Zbyt wiele odstępów pomiarowych w tym zakresie."],
    ["These recordings identify different applications.","В записях указаны разные приложения.","Las grabaciones identifican aplicaciones distintas.","As gravações identificam aplicativos diferentes.","Die Aufnahmen nennen verschiedene Anwendungen.","Les captures identifient des applications différentes.","两份记录标识了不同应用。","記録のアプリケーションが異なります。","Kayıtlar farklı uygulamaları gösteriyor.","Nagrania wskazują różne aplikacje."],
    ["These recordings identify different graphics APIs.","В записях указаны разные графические API.","Las grabaciones identifican API gráficas distintas.","As gravações identificam APIs gráficas diferentes.","Die Aufnahmen nennen verschiedene Grafik-APIs.","Les captures identifient des API graphiques différentes.","两份记录标识了不同的图形 API。","記録のグラフィックス API が異なります。","Kayıtlar farklı grafik API’lerini gösteriyor.","Nagrania wskazują różne API graficzne."],
];

#[cfg(test)]
#[test]
fn comparison_copy_exists_for_every_locale(){
    assert_eq!(CATALOG.len(),Text::DifferentApi as usize+1);
    for row in CATALOG{
        assert!(row.iter().all(|label|!label.trim().is_empty()));
    }
    assert_eq!(copy(SHIPPED,Text::Before),"Before");
}
