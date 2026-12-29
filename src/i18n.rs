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
        "Delete permanently?" => "Удалить навсегда?",
        "This cannot be undone. Files, thumbnails, metadata, edit history, embeddings and sidecars will be removed:" => {
            "Это действие нельзя отменить. Файлы, миниатюры, метаданные, история правок, эмбеддинги и побочные файлы будут удалены:"
        }
        "Delete forever" => "Удалить навсегда",
        "Duplicate files found" => "Найдены дубликаты",
        "Keep both" => "Оставить оба",
        "Use existing" => "Использовать существующие",
        "Source URL" => "Исходный URL",
        "Save URL" => "Сохранить URL",
        "Open" => "Открыть",
        "Auto-import: On" => "Автоимпорт: вкл.",
        "Auto-import: Off" => "Автоимпорт: выкл.",
        "Library could not be opened" => "Не удалось открыть библиотеку",
        "AI" => "ИИ",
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
        "Cancel export" => "Отменить экспорт",
        "Retry export" => "Повторить экспорт",
        "Exporting custom images" => "Экспорт изображений",
        "Cancelling" => "Отмена…",
        "Cancelling custom export" => "Отмена экспорта",
        "Exporting Eaglepack" => "Экспорт Eaglepack",
        "Cancelling Eaglepack export" => "Отмена Eaglepack",
        "Eaglepack export cancelled" => "Eaglepack отменён",
        "Eaglepack export completed" => "Eaglepack готов",
        "Eaglepack export failed" => "Ошибка Eaglepack",
        "Exporting bundle" => "Экспорт набора",
        "Cancelling bundle export" => "Отмена экспорта набора",
        "Bundle export cancelled" => "Экспорт набора отменён",
        "Bundle export completed" => "Экспорт набора готов",
        "Bundle export completed with errors" => "Экспорт набора с ошибками",
        "Bundle export failed" => "Ошибка экспорта набора",
        "A bundle export is already running" => "Экспорт набора уже выполняется",
        "Bundle export has no selected assets" => "Для экспорта набора нет выбранных объектов",
        "Custom export cancelled" => "Экспорт отменён",
        "Custom export completed" => "Экспорт завершён",
        "Custom export completed with errors" => "Экспорт завершён с ошибками",
        "exported" => "готово",
        "remaining" => "осталось",
        "failed" => "ошибок",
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
        "Delete smart folder" => "Удалить",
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
        "Edit selected smart folder" => "Изменить",
        "Export" => "Экспорт",
        "Fit" => "По размеру",
        "Flip H" => "Отразить горизонтально",
        "Frame thumb" => "Кадр в миниатюру",
        "Import images, videos, fonts and design files. Aerie copies them into an open library you control." => {
            "Импортируйте изображения, видео, шрифты и файлы дизайна. Aerie копирует их в открытую библиотеку под вашим контролем."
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
        "Palette" => "Палитра",
        "Current" => "Текущие",
        "Newest" => "Сначала новые",
        "Oldest" => "Сначала старые",
        "Name" => "Имя",
        "Size" => "Размер",
        "Rating" => "Рейтинг",
        "Duration" => "Длительность",
        "Grid" => "Сетка",
        "Waterfall" => "Мозаика",
        "Justified" => "Строки",
        "List" => "Список",
        "Filters" => "Фильтры",
        "Advanced filters" => "Расширенные фильтры",
        "Active filters" => "Активные фильтры",
        "Apply" => "Применить",
        "Reset" => "Сбросить",
        "Inspector" => "Инспектор",
        "Exact scan" => "Точный поиск",
        "Similar scan" => "Похожие",
        "Exact rating" => "Точный рейтинг",
        "Include matches" => "Включать совпадения",
        "Exclude matches" => "Исключать совпадения",
        "Shape: include" => "Форма: включать",
        "Shape: exclude" => "Форма: исключать",
        "Notes: include" => "Заметки: включать",
        "Notes: exclude" => "Заметки: исключать",
        "Search references, tags, formats, ai:query…" => {
            "Поиск референсов, тегов, форматов, ai:запрос…"
        }
        "Images" => "Изображения",
        "Video" => "Видео",
        "Audio" => "Аудио",
        "Documents" => "Документы",
        "Design" => "Дизайн",
        "Bookmarks" => "Закладки",
        "Files" => "Файлы",
        "Landscape" => "Горизонтальные",
        "Portrait" => "Вертикальные",
        "Square" => "Квадратные",
        "Panoramic" => "Панорамные",
        "Has annotations" => "С аннотациями",
        "No annotations" => "Без аннотаций",
        "Rect annotations" => "Прямоугольные аннотации",
        "Fonts: active" => "Шрифты: активные",
        "Fonts: inactive" => "Шрифты: неактивные",
        "Library ready" => "Библиотека готова",
        "Library updated" => "Библиотека обновлена",
        "Image" => "Изображение",
        "Font" => "Шрифт",
        "Document" => "Документ",
        "3D model" => "3D-модель",
        "Raw" => "RAW",
        "Bookmark" => "Закладка",
        "File" => "Файл",
        "assets" => "объектов",
        "Duration sec · >10 or 10-120" => "Длит. сек · >10 или 10-120",
        "File size · >10MB or 1-50MB" => "Размер · >10МБ или 1-50МБ",
        "BPM · exact, >120 or 90-140" => "BPM · точно, >120 или 90-140",
        "Camera make or model" => "Производитель или модель камеры",
        "Notes/comments contain · ! excludes" => "Заметки/комментарии · ! исключает",
        "Source URL contains · ! excludes" => "URL источника · ! исключает",
        "Width px · >=1920, 800-2000 or !>=1920" => "Ширина px · >=1920, 800-2000 или !>=1920",
        "Height px · >=1080, 600-2000 or !>=1080" => "Высота px · >=1080, 600-2000 или !>=1080",
        "Imported · 7d or after:2024-01-01" => "Импорт · 7д или after:2024-01-01",
        "Modified · 7d or 2024-01-01..2024-12-31" => "Изменён · 7д или 2024-01-01..2024-12-31",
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
        "Add tag" => "Добавить тег",
        "Add folder" => "Добавить папку",
        "Annotation or note" => "Аннотация или заметка",
        "Add a comment" => "Добавить комментарий",
        "Add comment" => "Добавить комментарий",
        "Update comment" => "Обновить комментарий",
        "Annotation" => "Аннотация",
        "Comments" => "Комментарии",
        "Metadata" => "Метаданные",
        "Dimensions" => "Размеры",
        "Camera" => "Камера",
        "Aperture" => "Диафрагма",
        "Focal length" => "Фокусное расстояние",
        "Shutter" => "Выдержка",
        "Captured" => "Снято",
        "Format" => "Формат",
        "Attribution" => "Атрибуция",
        "License" => "Лицензия",
        "Imported" => "Импортировано",
        "File size" => "Размер файла",
        "Order" => "Порядок",
        "Menu" => "Меню",
        "Nothing found" => "Ничего не найдено",
        "Try changing the search, filters or current view." => {
            "Попробуйте изменить поиск, фильтры или текущий список."
        }
        "Clear search and filters" => "Очистить поиск и фильтры",
        "Show all assets" => "Показать все объекты",
        "Library navigation" => "Навигация библиотеки",
        "Quick access" => "Быстрый доступ",
        "Close builder" => "Закрыть конструктор",
        "Search scope: whole library" => "Область поиска: вся библиотека",
        "Search scope: current view" => "Область поиска: текущий список",
        "Default" => "По умолчанию",
        "Increase" => "По возрастанию",
        "Decrease" => "По убыванию",
        "Light" => "Светлая",
        "LightGray" => "Светло-серая",
        "Dark" => "Тёмная",
        "Blue" => "Синяя",
        "Purple" => "Фиолетовая",
        "Auto" => "Авто",
        "Build your reference library" => "Соберите свою библиотеку референсов",
        "Import files or folders to start collecting design references." => {
            "Импортируйте файлы или папки, чтобы начать собирать референсы."
        }
        "Folder, old -> new, or folder :: auto-tags" => {
            "Папка, старое -> новое или папка :: авто-теги"
        }
        "Tag or old -> new" => "Тег или старое -> новое",
        "Smart folder name" => "Название умной папки",
        "Group :: tag1, tag2 :: purple" => "Группа :: тег1, тег2 :: purple",
        "Width" => "Ширина",
        "Height" => "Высота",
        "Modified" => "Изменено",
        "Hide groups" => "Скрыть группы",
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
        "· Add to last used folder" => "· Добавить в последнюю папку",
        "Quick search all assets…" => "Быстрый поиск по всем объектам…",
        "Paste one or more URLs (whitespace separated)" => {
            "Вставьте один или несколько URL (через пробел)"
        }
        "New name · use {n} for numbering" => "Новое имя · {n} для нумерации",
        "Current folder password" => "Текущий пароль папки",
        "New password (for protecting/changing)" => "Новый пароль (защита/изменение)",
        "ctrl-shift-c, alt-1, space…" => "ctrl-shift-c, alt-1, space…",
        "Search shortcut actions" => "Поиск действий клавиш",
        "Invalid search query" => "Некорректный поисковый запрос",
        "AI…" => "ИИ…",
        "AI on" => "ИИ вкл.",
        "Close preview" => "Закрыть просмотр",
        "Save smart folder" => "Сохранить умную папку",
        "Update smart folder" => "Обновить умную папку",
        "Parent: none" => "Родитель: нет",
        "Parent" => "Родитель",
        "missing" => "нет",
        "Previous quick-search result" => "Предыдущий результат быстрого поиска",
        "Next quick-search result" => "Следующий результат быстрого поиска",
        "Another shortcut" => "Другой ярлык",
        "Saved filters" => "Сохранённые фильтры",
        "Save current filter" => "Сохранить текущий фильтр",
        "Filter name" => "Название фильтра",
        "No saved filters yet" => "Сохранённых фильтров пока нет",
        "Move into input" => "Переместить в указанную",
        "Recent tags" => "Недавние теги",
        "Alt+wheel focus zoom" => "Alt+колесо — масштаб к курсору",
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
