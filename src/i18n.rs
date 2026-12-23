//! Compile-time catalogs for the native preview, with stable IDs for the parity roadmap.

pub const LOCALES: [(&str, &str); 10] = [
    ("en-US","English"), ("ru","Русский"), ("es","Español"), ("pt-BR","Português (Brasil)"),
    ("de","Deutsch"), ("fr","Français"), ("zh-Hans","简体中文"), ("ja","日本語"), ("tr","Türkçe"), ("pl","Polski"),
];
pub const SHIPPED: usize = 2;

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
pub fn copy(language:usize)->Copy { if language==1 {RU}else{EN} }
static EN:Copy=Copy {
    title:"FramePreset Rust Preview",overview:"Overview",header:"SYSTEM MONITOR   /   RUST PREVIEW",
    hero:"Performance HUD",hint:"One click. Automatic foreground detection.",
    enabled:"Overlay is running",disabled:"Overlay is off",start:"Start overlay",stop:"Stop overlay",
    metrics:"SYSTEM METRICS",cpu:"CPU load",memory:"Memory in use",foreground:"FOREGROUND",
    no_target:"No tracked window",system:"System metrics only",hud_header:"FRAMEPRESET   /   SYSTEM ONLY",
    awaiting:"Waiting for a foreground app",cpu_short:"CPU",ram_short:"RAM",failed:"Could not start the overlay.",
};
static RU:Copy=Copy {
    title:"FramePreset — версия на Rust",overview:"Обзор",header:"МОНИТОР СИСТЕМЫ   /   ВЕРСИЯ НА RUST",
    hero:"Оверлей производительности",hint:"Один клик. Активное приложение определяется автоматически.",
    enabled:"Оверлей запущен",disabled:"Оверлей выключен",start:"Запустить оверлей",stop:"Остановить оверлей",
    metrics:"ПОКАЗАТЕЛИ СИСТЕМЫ",cpu:"Нагрузка ЦП",memory:"Использование памяти",foreground:"АКТИВНОЕ ОКНО",
    no_target:"Нет отслеживаемого окна",system:"Только показатели системы",hud_header:"FRAMEPRESET   /   ТОЛЬКО СИСТЕМА",
    awaiting:"Ожидание активного приложения",cpu_short:"ЦП",ram_short:"ОЗУ",failed:"Не удалось запустить оверлей.",
};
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
        assert_eq!(best(["ja-JP","ru-RU","en-US"]),1); assert_eq!(best(["de-DE"]),0);
        assert_eq!(copy(1).start,"Запустить оверлей");
        for i in SHIPPED..10 { assert_eq!(copy(i).start,copy(0).start); }
    }
}
