//! UI string tables.
//!
//! English literals live at the call sites and are the lookup keys. Every
//! other language is a JSON table (`locales/<code>.json`, English key →
//! translation) embedded at compile time, with English as the fallback for
//! missing keys. `ui_text_with` fills `{placeholder}` templates.

use std::collections::HashMap;
use std::sync::OnceLock;

/// One registered interface language.
pub(crate) struct Language {
    /// BCP-47 code persisted in settings (`en`, `es`, `pt-BR`, ...).
    pub code: &'static str,
    /// Name in English, for search and secondary labels.
    pub english_name: &'static str,
    /// Name in the language itself, shown in the picker.
    pub native_name: &'static str,
    /// Embedded JSON table; `{}` for English (the identity language).
    table: &'static str,
}

const LOCALES: &[Language] = &[
    Language {
        code: "en",
        english_name: "English",
        native_name: "English",
        table: "{}",
    },
    Language {
        code: "es",
        english_name: "Spanish",
        native_name: "Español",
        table: include_str!("../locales/es.json"),
    },
    Language {
        code: "pt-BR",
        english_name: "Portuguese (Brazil)",
        native_name: "Português (Brasil)",
        table: include_str!("../locales/pt-BR.json"),
    },
    Language {
        code: "fr",
        english_name: "French",
        native_name: "Français",
        table: include_str!("../locales/fr.json"),
    },
    Language {
        code: "de",
        english_name: "German",
        native_name: "Deutsch",
        table: include_str!("../locales/de.json"),
    },
    Language {
        code: "ja",
        english_name: "Japanese",
        native_name: "日本語",
        table: include_str!("../locales/ja.json"),
    },
    Language {
        code: "zh-Hans",
        english_name: "Chinese (Simplified)",
        native_name: "简体中文",
        table: include_str!("../locales/zh-Hans.json"),
    },
    Language {
        code: "ru",
        english_name: "Russian",
        native_name: "Русский",
        table: include_str!("../locales/ru.json"),
    },
    Language {
        code: "ko",
        english_name: "Korean",
        native_name: "한국어",
        table: include_str!("../locales/ko.json"),
    },
    Language {
        code: "eo",
        english_name: "Esperanto",
        native_name: "Esperanto",
        table: include_str!("../locales/eo.json"),
    },
    Language {
        code: "it",
        english_name: "Italian",
        native_name: "Italiano",
        table: include_str!("../locales/it.json"),
    },
];

/// Every registered language.
pub(crate) fn languages() -> &'static [Language] {
    LOCALES
}

/// Languages offered in the picker: the registry plus the pseudo locale in
/// debug builds (it wraps every mapped string for QA sweeps).
pub(crate) fn selectable_languages() -> Vec<&'static Language> {
    let mut selectable: Vec<&'static Language> = LOCALES.iter().collect();
    if cfg!(debug_assertions) {
        selectable.push(&PSEUDO);
    }
    selectable
}

/// Debug locale: wraps every mapped string so untranslated literals stand
/// out immediately during a manual sweep or in a snapshot.
static PSEUDO: Language = Language {
    code: "pseudo",
    english_name: "Pseudo locale (debug)",
    native_name: "⟦Pseudo⟧",
    table: "{}",
};

/// The interface language for a persisted code, falling back to English.
pub(crate) fn language(code: &str) -> &'static Language {
    LOCALES
        .iter()
        .find(|language| language.code == code)
        .unwrap_or(&LOCALES[0])
}

fn tables() -> &'static HashMap<&'static str, HashMap<String, String>> {
    static TABLES: OnceLock<HashMap<&'static str, HashMap<String, String>>> = OnceLock::new();
    TABLES.get_or_init(|| {
        LOCALES
            .iter()
            .map(|language| {
                let table: HashMap<String, String> =
                    serde_json::from_str(language.table).unwrap_or_default();
                (language.code, table)
            })
            .collect()
    })
}

pub(crate) fn ui_text(language: &str, english: &str) -> String {
    // Debug locale: wraps every mapped string so untranslated literals stand
    // out immediately during a manual sweep or in a snapshot.
    if language == "pseudo" {
        return format!("⟦{english}⟧");
    }
    if language != "en"
        && let Some(table) = tables().get(language)
        && let Some(translated) = table.get(english)
    {
        return translated.clone();
    }
    english.to_string()
}

/// Looks up a parameterized template and fills its `{placeholders}` in a single pass.
/// Templates keep the placeholders in every language, so word order can
/// differ without changing call sites.
pub(crate) fn ui_text_with(language: &str, english: &str, replacements: &[(&str, &str)]) -> String {
    let template = ui_text(language, english);
    if replacements.is_empty() || !template.contains('{') {
        return template;
    }
    let mut output = String::with_capacity(template.len());
    let mut rest = template.as_str();
    while let Some(start) = rest.find('{') {
        output.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find('}') else {
            output.push_str(after);
            return output;
        };
        let token = &after[..=end];
        if let Some((_, value)) = replacements.iter().find(|(key, _)| *key == token) {
            output.push_str(value);
        } else {
            output.push_str(token);
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    output
}

#[cfg(test)]
mod tests {
    use super::{LOCALES, language, ui_text};
    use std::collections::{HashMap, HashSet};

    /// Locale JSON as an ordered pair list, so duplicate keys are visible
    /// (a plain `HashMap` parse would silently collapse them).
    fn pairs(json: &str) -> Vec<(String, String)> {
        struct Pairs(Vec<(String, String)>);
        impl<'de> serde::Deserialize<'de> for Pairs {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct Visitor;
                impl<'de> serde::de::Visitor<'de> for Visitor {
                    type Value = Pairs;
                    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                        formatter.write_str("a string table")
                    }
                    fn visit_map<A: serde::de::MapAccess<'de>>(
                        self,
                        mut map: A,
                    ) -> Result<Self::Value, A::Error> {
                        let mut entries = Vec::new();
                        while let Some((key, value)) = map.next_entry::<String, String>()? {
                            entries.push((key, value));
                        }
                        Ok(Pairs(entries))
                    }
                }
                deserializer.deserialize_map(Visitor)
            }
        }
        serde_json::from_str::<Pairs>(json)
            .expect("valid locale JSON")
            .0
    }

    fn placeholders(text: &str) -> HashSet<&str> {
        let mut found = HashSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let after = &rest[start..];
            let Some(end) = after.find('}') else { break };
            found.insert(&after[..=end]);
            rest = &after[end..];
        }
        found
    }

    #[test]
    fn locale_tables_are_valid_and_unique() {
        for entry in LOCALES {
            let pairs = pairs(entry.table);
            let keys: HashSet<&String> = pairs.iter().map(|(key, _)| key).collect();
            assert_eq!(keys.len(), pairs.len(), "{}: duplicate keys", entry.code);
        }
    }

    #[test]
    fn translations_preserve_template_placeholders() {
        let english = pairs(LOCALES[0].table);
        assert!(english.is_empty());
        for entry in &LOCALES[1..] {
            for (key, value) in pairs(entry.table) {
                assert_eq!(
                    placeholders(&key),
                    placeholders(&value),
                    "{}: placeholders differ for {key:?}",
                    entry.code
                );
            }
        }
    }

    #[test]
    fn every_language_translates_the_core_strings() {
        const CORE: &[&str] = &[
            "Settings",
            "Appearance",
            "Interface",
            "Editor",
            "Theme",
            "Vim mode",
            "Save settings",
            "Cancel",
        ];
        for entry in &LOCALES[1..] {
            let table: HashMap<String, String> =
                serde_json::from_str(entry.table).unwrap_or_default();
            for key in CORE {
                assert!(
                    table.contains_key(*key),
                    "{}: missing core string {key:?}",
                    entry.code
                );
            }
        }
    }

    #[test]
    fn unknown_languages_fall_back_to_english() {
        assert_eq!(ui_text("en", "Settings"), "Settings");
        assert_eq!(ui_text("xx", "Settings"), "Settings");
        assert_eq!(language("xx").code, "en");
        assert_eq!(ui_text("es", "Settings"), "Configuración");
        assert_eq!(ui_text("pseudo", "Settings"), "⟦Settings⟧");
    }

    #[test]
    fn ui_text_with_replaces_placeholders_in_a_single_pass() {
        assert_eq!(
            super::ui_text_with(
                "en",
                "{first} -> {second}",
                &[("{first}", "{second}"), ("{second}", "done")],
            ),
            "{second} -> done"
        );
    }
}
