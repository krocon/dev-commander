# Design 041 - Six-Language Runtime i18n (EN / DE / FR / ES / PL / RU) (3.3c)

> **Status:** Done (`2026-12-23`)
> **Origin:** Follow-up item 3.3c - align Dev Commander IDE runtime localization (previously EN/DE) with the 6-language support of the promo website and Tool Commander (`EN`, `DE`, `FR`, `ES`, `PL`, `RU`).

## 1. Architecture & Bundle Budget

- **Zero initial-bundle impact:** `I18nService` continues to lazy-load locale chunks dynamically via `import('./catalogs/<lang>')`, so adding `fr`, `es`, `pl`, and `ru` adds `0` bytes to the IDE initial bundle (`main.js`).
- **CLDR-accurate formatting & pluralization:**
  - `icu-format.ts` uses `Intl.PluralRules(locale)` (supporting French `0/1 -> one`, Spanish `one/other`, and Slavic `one/few/many/other` for Polish & Russian) and maps all 6 locales to BCP-47 tags (`en-US`, `de-DE`, `fr-FR`, `es-ES`, `pl-PL`, `ru-RU`) for `Intl.NumberFormat`, `Intl.DateTimeFormat`, and `Intl.RelativeTimeFormat`.
- **Native OS Menu Bar parity:**
  - `crates/dc-core/src/settings.rs` extends `VALID_LOCALE_PREFERENCES`, `normalize_locale_tag`, and `resolve_effective_locale` to `en | de | fr | es | pl | ru`.
  - `apps/ide/src-tauri/src/menu.rs` extends `MenuLocale` to all 6 locales while keeping `menu.rs` well under 1,000 lines by delegating FR/ES/PL/RU labels to `apps/ide/src-tauri/src/menu_i18n/{mod,fr,es,pl,ru}.rs`.
- **UI Pickers:**
  - `Settings > Appearance > Language` and `Onboarding Wizard > Step 1` expose all 6 languages plus `Automatic (OS)` with native autonyms (`EN`, `DE`, `FR`, `ES`, `PL`, `RU`) and instant restart-free switching.
- **Settings Sync & Onboarding Backend:**
  - `crates/dc-core/src/settings_sync.rs`, `apps/ide/src-tauri/src/sync_onboarding_commands.rs`, and `packages/ui-kit/src/theme.service.ts` accept all 6 locales via `VALID_LOCALE_PREFERENCES` / `LocalePreference`.
- **Automated Verification (`pnpm i18n:check`, `pnpm ipc:check`, `i18n-six-languages.spec.ts`):**
  - `scripts/check-i18n.mjs` enforces 100% key parity across all 6 locales (`1,413` keys x `6` = `8,478` strings), zero duplicates/empty values, genuine target-language diacritics/Cyrillic per locale, `{param}` placeholder parity, and CLDR-aware ICU plural branch checks (`one`/`few`/`many`/`other` for `pl`/`ru`).
  - `scripts/check-ipc-wiring.mjs` verifies native menu parity across all 6 `*-actions.ts` catalogs.
  - `apps/ide/src/app/i18n-six-languages.spec.ts` and `apps/ide/src-tauri/src/menu.rs` unit tests verify runtime catalog loading, Slavic CLDR plurals, native OS menu translations (12 titles + 84 items x 6 locales), and Settings/Onboarding language pickers.
