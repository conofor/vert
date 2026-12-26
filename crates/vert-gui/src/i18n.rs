//! The interface in English (the default) and in Russian.

/// Every string the window shows.
pub struct Strings {
    /// The code of the language these strings are in: `en` or `ru`.
    pub code: &'static str,
    pub translate: &'static str,
    pub speak: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
    pub swap: &'static str,
    pub clear: &'static str,
    pub settings: &'static str,
    pub history: &'static str,
    pub close: &'static str,
    pub offline: &'static str,
    pub detected: &'static str,
    pub auto: &'static str,
    pub dictionary: &'static str,
    pub forms: &'static str,
    pub not_found: &'static str,
    pub did_you_mean: &'static str,
    pub no_packs: &'static str,
    pub no_packs_hint: &'static str,
    /// The shell command that installs the first pack, shown in a well.
    pub no_packs_command: &'static str,
    /// The short "no packs" label of the title-bar pill.
    pub no_packs_short: &'static str,
    pub no_voice: &'static str,
    pub interface_language: &'static str,
    pub theme: &'static str,
    pub dark: &'static str,
    pub light: &'static str,
    pub system: &'static str,
    pub cloud_provider: &'static str,
    pub none: &'static str,
    pub keys_note: &'static str,
    pub packs: &'static str,
    pub reload_packs: &'static str,
    pub history_empty: &'static str,
    pub clear_history: &'static str,
    pub placeholder: &'static str,
    /// The quiet hint inside the empty translation card.
    pub target_placeholder: &'static str,
    pub route: &'static str,
    pub route_dictionary: &'static str,
    pub route_model: &'static str,
    pub route_cloud: &'static str,
    /// The keyboard shortcut that translates, e.g. `Ctrl+Enter`.
    pub translate_hint: &'static str,
    /// Stop the sound that is being played.
    pub stop: &'static str,
    /// The voice is being loaded.
    pub preparing_voice: &'static str,
    /// Nothing to read aloud yet.
    pub nothing_to_say: &'static str,
    /// The heading of the voices in the settings.
    pub voices: &'static str,
    /// That no voice is installed, with the command that installs the first.
    pub no_voices: &'static str,
    /// The sound could not be played; the lines below say what was tried.
    pub sound_failed: &'static str,
    /// What was tried, by way of the title of that list.
    pub what_was_tried: &'static str,
    /// The sound is in this file.
    pub saved_to: &'static str,
    /// Open the file with the program of the desktop.
    pub open_file: &'static str,
    /// The language of the text to pronounce could not be told.
    pub undetectable: &'static str,
    /// How the last sound was heard, followed by the name of the way.
    pub played_through: &'static str,
    /// The name of the window about a pronunciation.
    pub pronunciation: &'static str,
    /// The name of a message that has something to say.
    pub notice: &'static str,
    /// To the page before this one.
    pub back: &'static str,
    /// The heading of the settings that are about the window itself.
    pub general: &'static str,
    /// What the setting of the interface language changes.
    pub interface_language_note: &'static str,
    /// What the "system" theme does.
    pub theme_note: &'static str,
    /// What a setting of a voice chooses.
    pub voice_note: &'static str,
    /// What the history is, under its empty state.
    pub history_hint: &'static str,
    /// Unfolds what a notice has to say.
    pub details: &'static str,
    /// What the application is, under its settings.
    pub tagline: &'static str,
}

/// English, the default interface language.
pub const ENGLISH: Strings = Strings {
    code: "en",
    translate: "Translate",
    speak: "Pronounce",
    copy: "Copy",
    copied: "Copied",
    swap: "Swap languages",
    clear: "Clear",
    settings: "Settings",
    history: "History",
    close: "Close",
    offline: "Offline",
    detected: "detected",
    auto: "Detect",
    dictionary: "Dictionary",
    forms: "forms",
    not_found: "not in the dictionary",
    did_you_mean: "did you mean",
    no_packs: "No language pack is installed",
    no_packs_hint: "Install one from the command line:",
    no_packs_command: "vert lang add en-ru",
    no_packs_short: "No packs",
    no_voice: "No voice is installed for this language",
    interface_language: "Interface language",
    theme: "Theme",
    dark: "Dark",
    light: "Light",
    system: "System",
    cloud_provider: "Cloud provider",
    none: "None (offline only)",
    keys_note: "Keys come from the environment: DEEPL_API_KEY or OPENAI_API_KEY.",
    packs: "Language packs",
    reload_packs: "Reload packs",
    history_empty: "Nothing translated yet.",
    clear_history: "Clear history",
    placeholder: "Type a word or a sentence…",
    target_placeholder: "The translation appears here.",
    route: "via",
    route_dictionary: "dictionary",
    route_model: "offline model",
    route_cloud: "cloud",
    translate_hint: "Ctrl+Enter",
    stop: "Stop",
    preparing_voice: "Preparing the voice…",
    nothing_to_say: "Type something first",
    voices: "Voices",
    no_voices: "No voice is installed. Add one, for example:",
    sound_failed: "The sound could not be played.",
    what_was_tried: "What was tried:",
    saved_to: "The pronunciation is saved in this file:",
    open_file: "Open",
    undetectable: "The language of the text is unclear; choose the source language",
    played_through: "last played through",
    pronunciation: "Pronunciation",
    notice: "Notice",
    back: "Back",
    general: "General",
    interface_language_note: "The language of the window",
    theme_note: "System follows the desktop",
    voice_note: "The voice that reads the language",
    history_hint: "What you translate is kept on this computer, a hundred at most.",
    details: "Details",
    tagline: "Offline translator for words and sentences",
};

/// Russian, for `vert config set ui_lang ru`.
pub const RUSSIAN: Strings = Strings {
    code: "ru",
    translate: "Перевести",
    speak: "Озвучить",
    copy: "Копировать",
    copied: "Скопировано",
    swap: "Поменять языки",
    clear: "Очистить",
    settings: "Настройки",
    history: "История",
    close: "Закрыть",
    offline: "Офлайн",
    detected: "определён",
    auto: "Определять",
    dictionary: "Словарь",
    forms: "формы",
    not_found: "нет в словаре",
    did_you_mean: "возможно, вы имели в виду",
    no_packs: "Языковой пакет не установлен",
    no_packs_hint: "Установите его командой:",
    no_packs_command: "vert lang add en-ru",
    no_packs_short: "Нет пакетов",
    no_voice: "Для этого языка голос не установлен",
    interface_language: "Язык интерфейса",
    theme: "Тема",
    dark: "Тёмная",
    light: "Светлая",
    system: "Системная",
    cloud_provider: "Облачный сервис",
    none: "Нет (только офлайн)",
    keys_note: "Ключи берутся из окружения: DEEPL_API_KEY или OPENAI_API_KEY.",
    packs: "Языковые пакеты",
    reload_packs: "Перечитать пакеты",
    history_empty: "Переводов пока нет.",
    clear_history: "Очистить историю",
    placeholder: "Введите слово или предложение…",
    target_placeholder: "Здесь появится перевод.",
    route: "через",
    route_dictionary: "словарь",
    route_model: "офлайн-модель",
    route_cloud: "облако",
    translate_hint: "Ctrl+Enter",
    stop: "Остановить",
    preparing_voice: "Готовлю голос…",
    nothing_to_say: "Сначала введите текст",
    voices: "Голоса",
    no_voices: "Голос не установлен. Добавьте его командой, например:",
    sound_failed: "Не удалось воспроизвести звук.",
    what_was_tried: "Что пробовалось:",
    saved_to: "Произношение сохранено в файл:",
    open_file: "Открыть",
    undetectable: "Язык текста не понят; выберите исходный язык",
    played_through: "в прошлый раз звучало через",
    pronunciation: "Произношение",
    notice: "Сообщение",
    back: "Назад",
    general: "Общие",
    interface_language_note: "Язык окна",
    theme_note: "«Системная» — как на рабочем столе",
    voice_note: "Голос, который читает этот язык",
    history_hint: "Переводы хранятся на этом компьютере, не больше сотни.",
    details: "Подробнее",
    tagline: "Офлайн-переводчик слов и предложений",
};

/// The number of characters, with the plural of the interface language.
pub fn characters(strings: &Strings, count: usize) -> String {
    if strings.code == "ru" {
        // Russian has three plural forms; the teens take the last of them.
        let ending = match count % 100 {
            11..=14 => "символов",
            _ => match count % 10 {
                1 => "символ",
                2..=4 => "символа",
                _ => "символов",
            },
        };
        format!("{count} {ending}")
    } else if count == 1 {
        "1 character".to_owned()
    } else {
        format!("{count} characters")
    }
}

/// The number of translations in the history, with the plural of the interface language.
pub fn translations(strings: &Strings, count: usize) -> String {
    if strings.code == "ru" {
        let ending = russian_plural(count, "перевод", "перевода", "переводов");
        if count == 0 {
            return "Переводов пока нет".to_owned();
        }
        format!("{count} {ending}")
    } else {
        match count {
            0 => "No translations yet".to_owned(),
            1 => "1 translation".to_owned(),
            _ => format!("{count} translations"),
        }
    }
}

/// The number of installed language packs, with the plural of the interface language.
pub fn packs(strings: &Strings, count: usize) -> String {
    if strings.code == "ru" {
        let ending = russian_plural(
            count,
            "языковой пакет",
            "языковых пакета",
            "языковых пакетов",
        );
        return format!("{count} {ending}");
    }
    if count == 1 {
        "1 language pack".to_owned()
    } else {
        format!("{count} language packs")
    }
}

/// The Russian form of a counted noun: one, a few, or many.
fn russian_plural<'a>(count: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match count % 100 {
        11..=14 => many,
        _ => match count % 10 {
            1 => one,
            2..=4 => few,
            _ => many,
        },
    }
}

/// The name of the language `code` as the interface shows it.
pub fn language_name(code: &str, strings: &Strings) -> String {
    if strings.code == "ru" {
        let name = match code {
            "en" => "Английский",
            "ru" => "Русский",
            "de" => "Немецкий",
            "fr" => "Французский",
            "es" => "Испанский",
            "it" => "Итальянский",
            "pt" => "Португальский",
            "pl" => "Польский",
            "uk" => "Украинский",
            "tr" => "Турецкий",
            "zh" => "Китайский",
            "ja" => "Японский",
            _ => return vert_core::lang::Lang::new(code).english_name().to_owned(),
        };
        return name.to_owned();
    }
    vert_core::lang::Lang::new(code).english_name().to_owned()
}

/// The name of a part of speech as the interface shows it.
pub fn pos_name(strings: &Strings, pos: vert_core::dict::Pos) -> &'static str {
    use vert_core::dict::Pos;
    if strings.code == "ru" {
        return match pos {
            Pos::Noun => "сущ.",
            Pos::Verb => "гл.",
            Pos::Adjective => "прил.",
            Pos::Adverb => "нареч.",
            Pos::Pronoun => "местоим.",
            Pos::Preposition => "предлог",
            Pos::Conjunction => "союз",
            Pos::Determiner => "артикль",
            Pos::Numeral => "числ.",
            Pos::Interjection => "межд.",
            Pos::Phrase => "фраза",
            Pos::Particle => "частица",
            Pos::Other => "прочее",
            Pos::Name => "имя собств.",
        };
    }
    pos.name()
}

/// The strings of the interface language `code`.
pub fn strings(code: &str) -> &'static Strings {
    match code {
        "ru" => &RUSSIAN,
        _ => &ENGLISH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_english() {
        assert_eq!(strings("en").translate, "Translate");
        assert_eq!(strings("ru").translate, "Перевести");
        assert_eq!(strings("de").translate, "Translate");
        // The Russian strings also name the languages and the parts of speech.
        assert_eq!(language_name("en", &RUSSIAN), "Английский");
        assert_eq!(language_name("en", &ENGLISH), "English");
        assert_eq!(pos_name(&RUSSIAN, vert_core::dict::Pos::Noun), "сущ.");
    }

    #[test]
    fn characters_agree_with_their_number() {
        assert_eq!(characters(&ENGLISH, 1), "1 character");
        assert_eq!(characters(&ENGLISH, 22), "22 characters");
        assert_eq!(characters(&RUSSIAN, 1), "1 символ");
        assert_eq!(characters(&RUSSIAN, 22), "22 символа");
        assert_eq!(characters(&RUSSIAN, 11), "11 символов");
        assert_eq!(characters(&RUSSIAN, 0), "0 символов");
    }

    #[test]
    fn counted_things_agree_with_their_number() {
        assert_eq!(translations(&ENGLISH, 1), "1 translation");
        assert_eq!(translations(&ENGLISH, 12), "12 translations");
        assert_eq!(translations(&ENGLISH, 0), "No translations yet");
        assert_eq!(translations(&RUSSIAN, 1), "1 перевод");
        assert_eq!(translations(&RUSSIAN, 12), "12 переводов");
        assert_eq!(translations(&RUSSIAN, 22), "22 перевода");
        assert_eq!(translations(&RUSSIAN, 0), "Переводов пока нет");
        assert_eq!(packs(&ENGLISH, 1), "1 language pack");
        assert_eq!(packs(&ENGLISH, 3), "3 language packs");
        assert_eq!(packs(&RUSSIAN, 3), "3 языковых пакета");
        assert_eq!(packs(&RUSSIAN, 21), "21 языковой пакет");
    }
}
