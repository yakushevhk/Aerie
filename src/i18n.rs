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
        "Find duplicates: all" => "Найти дубликаты: все",
        "Find duplicates: current list" => "Найти дубликаты: текущий список",
        "Find duplicates: selected" => "Найти дубликаты: выбранные",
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
        "Cancel backup" => "Отменить копию",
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
        "Add URL" => "Добавить URL",
        "Add condition group" => "Добавить группу условий",
        "Add rule" => "Добавить правило",
        "Apply rename" => "Применить переименование",
        "Cancel" => "Отмена",
        "Change" => "Изменить",
        "Clear" => "Очистить",
        "Clear input" => "Очистить поле",
        "Clipboard thumb" => "Миниатюра из буфера",
        "Copy" => "Копировать",
        "Copy file" => "Копировать файл",
        "Copy image" => "Копировать изображение",
        "Copy path" => "Копировать путь",
        "Crop 16:9" => "Кадрировать 16:9",
        "Crop 1:1" => "Кадрировать 1:1",
        "Delete" => "Удалить",
        "Delete folder" => "Удалить папку",
        "Delete smart folder" => "Удалить умную папку",
        "Delete tag" => "Удалить тег",
        "Dismiss" => "Скрыть",
        "Down" => "Вниз",
        "Duplicate" => "Дублировать",
        "Replace with file…" => "Заменить файлом…",
        "Load subtitles…" => "Загрузить субтитры…",
        "Remove subtitles" => "Удалить субтитры",
        "Replace file?" => "Заменить файл?",
        "Replace file" => "Заменить файл",
        "This will overwrite the current file content" => {
            "Текущее содержимое файла будет перезаписано"
        }
        "Duplicate scan" => "Поиск дубликатов",
        "Edit" => "Редактировать",
        "Edit selected smart folder" => "Редактировать выбранную умную папку",
        "Export" => "Экспорт",
        "Fit" => "По размеру",
        "Flip H" => "Отразить горизонтально",
        "Frame thumb" => "Кадр в миниатюру",
        "Import images, videos, fonts and design files. Aerie copies them into an open library you control." => {
            "Импортируйте изображения, видео, шрифты и design-файлы. Aerie копирует их в открытую библиотеку под вашим контролем."
        }
        "Keep newest" => "Оставить новые",
        "Keep oldest" => "Оставить старые",
        "Keyboard shortcuts" => "Горячие клавиши",
        "Merge into input" => "Объединить с введённым",
        "Missing dependencies disable only the matching preview or plugin capability; the library remains usable offline." => {
            "Отсутствующие зависимости отключают только соответствующий preview или возможность плагина; библиотека остаётся доступной offline."
        }
        "Move" => "Переместить",
        "Move down" => "Переместить вниз",
        "Move up" => "Переместить вверх",
        "Next" => "Далее",
        "No comments yet" => "Комментариев пока нет",
        "None yet" => "Пока нет",
        "Open" => "Открыть",
        "Palette" => "Палитра",
        "Paste" => "Вставить",
        "Plugin view" => "Открыть плагин",
        "Prev" => "Назад",
        "Protect / unlock selected folder" => "Защитить / разблокировать выбранную папку",
        "RECENT SEARCHES" => "НЕДАВНИЕ ПОИСКИ",
        "Redo edit" => "Повторить правку",
        "Reference library" => "Библиотека референсов",
        "Refresh thumb" => "Обновить миниатюру",
        "Remove group" => "Удалить группу",
        "Remove lock" => "Снять защиту",
        "Rename" => "Переименовать",
        "Rename from input" => "Переименовать из поля",
        "Reset default" => "Сбросить по умолчанию",
        "Rotate left" => "Повернуть влево",
        "Rotate right" => "Повернуть вправо",
        "Save note" => "Сохранить заметку",
        "Save shortcut" => "Сохранить клавишу",
        "Save tag group" => "Сохранить группу тегов",
        "Select an action, edit its GPUI keystroke syntax, then save. Changes apply immediately and persist in shortcuts.json." => {
            "Выберите действие, измените синтаксис клавиши GPUI и сохраните. Изменения применяются сразу и сохраняются в shortcuts.json."
        }
        "Set cover" => "Сделать обложкой",
        "Similar" => "Похожие",
        "Star / unstar" => "В избранное / убрать",
        "Toggle quick access" => "Быстрый доступ вкл/выкл",
        "Undo edit" => "Отменить правку",
        "Up" => "Вверх",
        "Vol+" => "Громче",
        "Vol-" => "Тише",
        "Edit image" => "Редактировать изображение",
        "Edit smart folder…" => "Редактировать умную папку…",
        "Export selected…" => "Экспортировать выбранное…",
        "Export to CSV" => "Экспорт в CSV",
        "Export spreadsheet-safe CSV" => "Экспорт CSV с защитой таблиц",
        "Export to Computer" => "Экспорт на компьютер",
        "Export as .eaglepack" => "Экспорт как .eaglepack",
        "Export in Specified Format/Dimension …" => "Экспорт в формате/размере…",
        "Export in specified format/dimension" => "Экспорт в указанном формате/размере",
        "Raster images are resized proportionally when dimensions are set" => {
            "Растровые изображения масштабируются пропорционально при указании размеров"
        }
        "Selected raster images" => "Выбрано растровых изображений",
        "Empty keeps original dimensions; one value limits width; width x height fits inside both" => {
            "Пусто — исходный размер; одно число ограничивает ширину; ширина x высота вписывает в оба размера"
        }
        "Find similar" => "Найти похожие",
        "Move to trash" => "В корзину",
        "Open containing folder" => "Открыть содержащую папку",
        "Open externally" => "Открыть во внешнем приложении",
        "Pin / unpin in folder" => "Закрепить/открепить в папке",
        "Protect / unlock…" => "Защитить / разблокировать…",
        "Rating" => "Рейтинг",
        "Restore" => "Восстановить",
        "Set as folder cover" => "Сделать обложкой папки",
        "Thumbnail" => "Миниатюра",
        "· Clear folders" => "· Очистить папки",
        "· Clear tags" => "· Очистить теги",
        "· Convert image to WebP" => "· Конвертировать изображение в WebP",
        "· Combine images vertically" => "· Объединить вертикально",
        "· Combine images horizontally" => "· Объединить горизонтально",
        "· Copy Eagle link" => "· Копировать ссылку Eagle",
        "· Copy base64 data" => "· Копировать base64-данные",
        "· Copy current frame" => "· Копировать текущий кадр",
        "· Copy file" => "· Копировать файл",
        "· Copy folder path" => "· Копировать путь к папке",
        "· Copy folders" => "· Копировать папки",
        "· Copy image" => "· Копировать изображение",
        "· Copy name" => "· Копировать имя",
        "· Copy path" => "· Копировать путь",
        "· Copy tags" => "· Копировать теги",
        "· Copy thumbnail" => "· Копировать миниатюру",
        "· Flip horizontal" => "· Отразить горизонтально",
        "· No rating" => "· Без рейтинга",
        "· Paste folders" => "· Вставить папки",
        "· Paste tags" => "· Вставить теги",
        "· Rating 1" => "· Рейтинг 1",
        "· Rating 2" => "· Рейтинг 2",
        "· Rating 3" => "· Рейтинг 3",
        "· Rating 4" => "· Рейтинг 4",
        "· Rating 5" => "· Рейтинг 5",
        "· Refresh thumbnail" => "· Обновить миниатюру",
        "· Reset thumbnail" => "· Сбросить миниатюру",
        "· Rotate left" => "· Повернуть влево",
        "· Rotate right" => "· Повернуть вправо",
        "· Save current frame to library" => "· Сохранить текущий кадр в библиотеку",
        "· Use clipboard as thumbnail" => "· Использовать буфер как миниатюру",
        "· Use current video frame" => "· Использовать текущий кадр видео",
        "· Use image file as thumbnail" => "· Использовать файл изображения как миниатюру",
        "· Remove from this folder" => "· Убрать из этой папки",
        "· Re-analyze colors" => "· Переанализировать цвета",
        "· Background: none" => "· Фон: нет",
        "· Background: white" => "· Фон: белый",
        "· Background: gray" => "· Фон: серый",
        "· Background: black" => "· Фон: чёрный",
        "· Background: grid" => "· Фон: сетка",
        "None" => "Нет",
        "White" => "Белый",
        "Gray" => "Серый",
        "Black" => "Чёрный",
        "Grid" => "Сетка",
        "· Add to last used folder" => "· Добавить в последнюю папку",
        _ => english,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_translation_covers_context_and_library_controls() {
        set_interface_language(InterfaceLanguage::Russian);
        assert_eq!(tr("Move to trash"), "В корзину");
        assert_eq!(tr("Refresh thumb"), "Обновить миниатюру");
        assert_eq!(tr("Keep newest"), "Оставить новые");
        assert_eq!(tr("RECENT SEARCHES"), "НЕДАВНИЕ ПОИСКИ");
        set_interface_language(InterfaceLanguage::English);
        assert_eq!(tr("Move to trash"), "Move to trash");
    }
}
