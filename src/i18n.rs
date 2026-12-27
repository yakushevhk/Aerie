use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceLanguage {
    English = 0,
    Russian = 1,
}

static UI_LANGUAGE: AtomicU8 = AtomicU8::new(InterfaceLanguage::English as u8);

pub fn system_language() -> InterfaceLanguage {
    let locale = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    if locale.starts_with("ru") {
        InterfaceLanguage::Russian
    } else {
        InterfaceLanguage::English
    }
}

pub fn language_from_name(name: &str) -> Option<InterfaceLanguage> {
    match name.to_ascii_uppercase().as_str() {
        "EN" | "ENGLISH" => Some(InterfaceLanguage::English),
        "RU" | "RUSSIAN" => Some(InterfaceLanguage::Russian),
        _ => None,
    }
}

pub fn set_interface_language(language: InterfaceLanguage) {
    UI_LANGUAGE.store(language as u8, Ordering::Relaxed);
}

pub fn interface_language() -> InterfaceLanguage {
    if UI_LANGUAGE.load(Ordering::Relaxed) == InterfaceLanguage::Russian as u8 {
        InterfaceLanguage::Russian
    } else {
        InterfaceLanguage::English
    }
}

impl InterfaceLanguage {
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "EN",
            Self::Russian => "RU",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::English => Self::Russian,
            Self::Russian => Self::English,
        }
    }
}

pub fn tr(english: &'static str) -> &'static str {
    if interface_language() != InterfaceLanguage::Russian {
        return english;
    }
    match english {
        "URL" => "URL",
        "Import files" => "Импорт файлов",
        "Import folder" => "Импорт папки",
        "Sort" => "Сортировка",
        "Layout" => "Вид",
        "Library" => "Библиотека",
        "All" => "Все",
        "Unfiled" => "Без папки",
        "Untagged" => "Без тегов",
        "Random" => "Случайные",
        "Trash" => "Корзина",
        "Library tools" => "Инструменты",
        "Smart folders" => "Умные папки",
        "Folders" => "Папки",
        "Tags" => "Теги",
        "Tag groups" => "Группы тегов",
        "Add" => "Добавить",
        "New smart folder" => "Новая умная папка",
        "Open library…" => "Открыть библиотеку…",
        "Backup library…" => "Резервная копия…",
        "Restore backup…" => "Восстановить копию…",
        "Confirm destructive restore" => "Подтвердить разрушающее восстановление",
        "Set library icon…" => "Иконка библиотеки…",
        "Auto-import folder…" => "Папка автоимпорта…",
        "Keyboard shortcuts…" => "Горячие клавиши…",
        "Copy API pairing code" => "Копировать код сопряжения API",
        "Plugins…" => "Плагины…",
        "Dependencies…" => "Зависимости…",
        "System dependencies" => "Системные зависимости",
        "Close" => "Закрыть",
        "Local API: On" => "Локальный API: вкл.",
        "Local API: Off" => "Локальный API: выкл.",
        "Cache budget" => "Лимит кэша",
        "AI model: Cached" => "AI-модель: в кэше",
        "AI model: Download enabled" => "AI-модель: загрузка разрешена",
        "Enable AI model download…" => "Разрешить загрузку AI-модели…",
        "Language" => "Язык",
        "Cancel import" => "Отменить импорт",
        "Resume import" => "Продолжить импорт",
        "Clear filters" => "Сбросить фильтры",
        "Hide filters" => "Скрыть фильтры",
        "Color" => "Цвет",
        "Shape" => "Форма",
        "Annotations" => "Аннотации",
        "Fonts" => "Шрифты",
        "Cameras" => "Камеры",
        "Notes" => "Заметки",
        "Select an asset to inspect metadata, tags, folders, notes and rating." => {
            "Выберите объект для просмотра метаданных, тегов, папок, заметок и рейтинга."
        }
        "No assets match" => "Нет подходящих объектов",
        "All types" => "Все типы",
        _ => english,
    }
}
