# Translating Apiary

Apiary's interface is translated at runtime. English literals live at the call
sites in the Rust code and are the lookup keys; every other language is a JSON
table in `locales/<code>.json` embedded at compile time.

## Adding or updating a language

1. Copy `locales/es.json` (the most complete table) to `locales/<code>.json`.
2. Translate the **values** only. Keys are English source strings, byte for
   byte - never edit a key.
3. Keep every `{placeholder}` exactly as it appears in the key (same name,
   same count). They are filled in by `ui_text_with`.
4. Keep the `·` separator and the punctuation style of the target language.
5. Leave product and protocol names untranslated: OpenAPI, JSON, YAML, HTTP,
   OAuth2, Bearer, Vim, GPUI, Markdown, URL, API.
6. Register the language in `LOCALES` in `src/i18n.rs` (`code`,
   `english_name`, `native_name`, `include_str!`).

Missing keys fall back to English, so a partial table still works - but the
language picker lists it as available, so aim for full coverage.

## Validating

```sh
cargo test i18n
```

The tests check that every table is valid JSON with unique keys, that
translations preserve placeholders, and that the core settings strings exist
in every language.

To sweep the UI for untranslated strings, switch to the `⟦Pseudo⟧` locale
(debug builds): every mapped string is wrapped in brackets, so English
literals stand out immediately.
