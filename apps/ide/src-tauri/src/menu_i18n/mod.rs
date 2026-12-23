//! Localized native OS menu titles and item labels for FR, ES, PL, and RU (Design 041).
//!
//! Exempt from the ASCII-only text rule per `AGENTS.md` Section 3 Rule 7 so native OS menus
//! render genuine target-language typography (accents, diacritics, Cyrillic).

mod es;
mod fr;
mod pl;
mod ru;

use crate::menu::MenuLocale;

pub(crate) fn menu_title(title_en: &'static str, locale: MenuLocale) -> &'static str {
    match locale {
        MenuLocale::Fr => fr::menu_title(title_en).unwrap_or(title_en),
        MenuLocale::Es => es::menu_title(title_en).unwrap_or(title_en),
        MenuLocale::Pl => pl::menu_title(title_en).unwrap_or(title_en),
        MenuLocale::Ru => ru::menu_title(title_en).unwrap_or(title_en),
        MenuLocale::En | MenuLocale::De => title_en,
    }
}

pub(crate) fn item_label(
    action_id: &'static str,
    label_en: &'static str,
    locale: MenuLocale,
) -> &'static str {
    match locale {
        MenuLocale::Fr => fr::item_label(action_id).unwrap_or(label_en),
        MenuLocale::Es => es::item_label(action_id).unwrap_or(label_en),
        MenuLocale::Pl => pl::item_label(action_id).unwrap_or(label_en),
        MenuLocale::Ru => ru::item_label(action_id).unwrap_or(label_en),
        MenuLocale::En | MenuLocale::De => label_en,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_app_menu_labels(
    locale: MenuLocale,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
) {
    match locale {
        MenuLocale::En => (
            "About Dev Commander",
            "Settings...",
            "Services",
            "Hide Dev Commander",
            "Hide Others",
            "Show All",
            "Quit Dev Commander",
        ),
        MenuLocale::De => (
            "Über Dev Commander",
            "Einstellungen...",
            "Dienste",
            "Dev Commander ausblenden",
            "Andere ausblenden",
            "Alle einblenden",
            "Dev Commander beenden",
        ),
        MenuLocale::Fr => (
            "À propos de Dev Commander",
            "Paramètres...",
            "Services",
            "Masquer Dev Commander",
            "Masquer les autres",
            "Tout afficher",
            "Quitter Dev Commander",
        ),
        MenuLocale::Es => (
            "Acerca de Dev Commander",
            "Configuración...",
            "Servicios",
            "Ocultar Dev Commander",
            "Ocultar otros",
            "Mostrar todo",
            "Salir de Dev Commander",
        ),
        MenuLocale::Pl => (
            "O programie Dev Commander",
            "Ustawienia...",
            "Usługi",
            "Ukryj Dev Commander",
            "Ukryj pozostałe",
            "Pokaż wszystko",
            "Zakończ Dev Commander",
        ),
        MenuLocale::Ru => (
            "О Dev Commander",
            "Настройки...",
            "Службы",
            "Скрыть Dev Commander",
            "Скрыть остальные",
            "Показать все",
            "Завершить Dev Commander",
        ),
    }
}

pub(crate) fn edit_clipboard_labels(
    locale: MenuLocale,
) -> (&'static str, &'static str, &'static str, &'static str) {
    match locale {
        MenuLocale::En => ("Cut", "Copy", "Paste", "Select All"),
        MenuLocale::De => ("Ausschneiden", "Kopieren", "Einfügen", "Alles auswählen"),
        MenuLocale::Fr => ("Couper", "Copier", "Coller", "Tout sélectionner"),
        MenuLocale::Es => ("Cortar", "Copiar", "Pegar", "Seleccionar todo"),
        MenuLocale::Pl => ("Wytnij", "Kopiuj", "Wklej", "Zaznacz wszystko"),
        MenuLocale::Ru => ("Вырезать", "Копировать", "Вставить", "Выделить всё"),
    }
}

#[cfg(test)]
pub(crate) fn has_explicit_item_label(action_id: &str, locale: MenuLocale) -> bool {
    match locale {
        MenuLocale::Fr => fr::item_label(action_id).is_some(),
        MenuLocale::Es => es::item_label(action_id).is_some(),
        MenuLocale::Pl => pl::item_label(action_id).is_some(),
        MenuLocale::Ru => ru::item_label(action_id).is_some(),
        MenuLocale::En | MenuLocale::De => true,
    }
}
