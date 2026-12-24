//! Themes the user made with the live color editor (`user_themes.json`, design 042).
//!
//! A user theme holds every color token of one look and the ids of the built-in themes it
//! came from: corner radii, spacing, shadows, and light/dark mode stay with those. Names,
//! token names, and values end up in a stylesheet, so all of them are checked here before
//! anything is written, and again when the file is read.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_json;
use crate::settings::AppearanceSettings;
use crate::theme::{builtin_themes, find_theme};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub const USER_THEMES_FILE_NAME: &str = "user_themes.json";
pub const MAX_USER_THEMES: usize = 100;
pub const MAX_THEME_NAME_CHARS: usize = 80;
pub const MAX_THEME_TOKENS: usize = 200;
pub const MAX_THEME_VALUE_CHARS: usize = 120;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const SCHEMA_VERSION: u32 = 1;
const MAX_BAD_FILES: u32 = 20;
const ID_PREFIX: &str = "user-";
const MAX_ID_CHARS: usize = 64;

/// A complete look saved by the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UserTheme {
    pub id: String,
    pub name: String,
    /// Built-in IDE theme that provides radii, spacing, shadows, and the mode.
    pub base_theme_id: String,
    /// Built-in editor scheme that provides the editor's mode.
    pub base_scheme_id: String,
    pub tokens: BTreeMap<String, String>,
}

/// What the frontend asks to save; without an `id` a new theme is created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserThemeDraft {
    pub id: Option<String>,
    pub name: String,
    pub base_theme_id: String,
    pub base_scheme_id: String,
    pub tokens: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThemesFile {
    version: u32,
    themes: Vec<Value>,
}

// --- Checks (same rules as `packages/ui-kit/src/theme/theme-values.ts`) ---

/// Tokens in the color prefixes that are no colors, or belong to the project.
const NOT_A_COLOR: [&str; 17] = [
    "--dc-shadow",
    "--dc-font",
    "--dc-radius",
    "--dc-focus-ring",
    "--dc-island-border",
    "--dc-chrome-border",
    "--dc-project-accent",
    "--dc-icon-",
    "--dc-gap-",
    "--dc-sash-",
    "--dc-toolbar-h",
    "--dc-statusbar-h",
    "--dc-stripe-w",
    "--dc-ui-zoom",
    "--ed-font",
    "--ed-line-height",
    "--ed-letter-spacing",
];

/// A color token of `themes.css` by its form.
pub fn theme_token_name_ok(name: &str) -> bool {
    let Some(rest) = ["--dc-", "--ed-", "--syn-", "--term-"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
    else {
        return false;
    };
    !rest.is_empty()
        && rest.len() <= 60
        && rest
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !NOT_A_COLOR.iter().any(|prefix| name.starts_with(prefix))
}

/// A color, a link to another color token, or a mix of two - nothing else reaches the DOM.
pub fn theme_color_value_ok(value: &str) -> bool {
    if value.len() > MAX_THEME_VALUE_CHARS || value.chars().any(char::is_control) {
        return false;
    }
    let v = value.trim();
    if simple_color_ok(v) {
        return true;
    }
    let Some(inner) = call(v, "color-mix") else {
        return false;
    };
    let Some(rest) = inner.trim_start().strip_prefix("in srgb,") else {
        return false;
    };
    // `<color> <n>%, <color>`: the percent sign ends the first part
    let Some((first, second)) = rest.split_once('%') else {
        return false;
    };
    let Some((color, share)) = first.trim().rsplit_once(' ') else {
        return false;
    };
    let Some(second) = second.trim_start().strip_prefix(',') else {
        return false;
    };
    simple_color_ok(color.trim())
        && number(share).is_some_and(|n| (0.0..=100.0).contains(&n))
        && simple_color_ok(second.trim())
}

/// `name(inner)` -> `inner`
fn call<'a>(v: &'a str, name: &str) -> Option<&'a str> {
    v.strip_prefix(name)?.strip_prefix('(')?.strip_suffix(')')
}

fn number(text: &str) -> Option<f64> {
    let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    plain.then(|| text.parse::<f64>().ok()).flatten()
}

fn channel_ok(text: &str) -> bool {
    number(text.strip_suffix('%').unwrap_or(text)).is_some()
}

fn simple_color_ok(v: &str) -> bool {
    if v == "transparent" {
        return true;
    }
    if let Some(hex) = v.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    if let Some(name) = call(v, "var") {
        return theme_token_name_ok(name.trim());
    }
    let Some(inner) = call(v, "rgba").or_else(|| call(v, "rgb")) else {
        return false;
    };
    if inner.contains(',') {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        return matches!(parts.len(), 3 | 4) && parts.iter().all(|p| channel_ok(p));
    }
    let (channels, alpha) = match inner.split_once('/') {
        Some((channels, alpha)) => (channels, Some(alpha.trim())),
        None => (inner, None),
    };
    let channels: Vec<&str> = channels.split_whitespace().collect();
    channels.len() == 3 && channels.iter().all(|p| channel_ok(p)) && alpha.is_none_or(channel_ok)
}

/// `user-<slug>`: the form of the id, not whether such a theme is saved here.
pub fn is_user_theme_id(id: &str) -> bool {
    id.strip_prefix(ID_PREFIX).is_some_and(|slug| {
        !slug.is_empty()
            && id.len() <= MAX_ID_CHARS
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

pub fn theme_name_ok(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_THEME_NAME_CHARS
        && !name.chars().any(char::is_control)
}

fn theme_ok(theme: &UserTheme) -> bool {
    is_user_theme_id(&theme.id)
        && theme_name_ok(&theme.name)
        && find_theme(&theme.base_theme_id).is_some()
        && find_theme(&theme.base_scheme_id).is_some()
        && !theme.tokens.is_empty()
        && theme.tokens.len() <= MAX_THEME_TOKENS
        && theme
            .tokens
            .iter()
            .all(|(name, value)| theme_token_name_ok(name) && theme_color_value_ok(value))
}

// --- File ---

/// Reading, changing, and writing the file is one step for every caller of this process.
static FILE: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    FILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Default)]
struct Saved {
    themes: Vec<UserTheme>,
    /// Entries that do not pass the checks (edited by hand, or on a base this version does not
    /// have). Nobody sees them, but they stay in the file.
    left_out: Vec<Value>,
}

impl Saved {
    fn has_id(&self, id: &str) -> bool {
        self.themes.iter().any(|theme| theme.id == id)
            || self
                .left_out
                .iter()
                .any(|entry| entry.get("id").and_then(Value::as_str) == Some(id))
    }
}

/// Reads the saved themes; entries that do not pass the checks are left out. A file that
/// cannot be read as themes is set aside as `user_themes.json.bad`, so the app always starts
/// and nothing of the user is overwritten.
pub fn load_user_themes(config_dir: &Path) -> DcResult<Vec<UserTheme>> {
    let _guard = lock();
    Ok(read(config_dir)?.themes)
}

/// The first free name for a file set aside; after many of them the last one is used again.
fn bad_path(config_dir: &Path) -> PathBuf {
    let name = |n: u32| match n {
        1 => config_dir.join(format!("{USER_THEMES_FILE_NAME}.bad")),
        n => config_dir.join(format!("{USER_THEMES_FILE_NAME}.bad-{n}")),
    };
    (1..MAX_BAD_FILES)
        .map(name)
        .find(|path| !path.exists())
        .unwrap_or_else(|| name(MAX_BAD_FILES))
}

fn read(config_dir: &Path) -> DcResult<Saved> {
    let path = config_dir.join(USER_THEMES_FILE_NAME);
    let size = match std::fs::metadata(&path) {
        Ok(meta) => meta.len(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Saved::default()),
        Err(err) => return Err(DcError::from_io(err, &path)),
    };
    let file = if size > MAX_FILE_BYTES {
        None
    } else {
        let raw = std::fs::read(&path).map_err(|err| DcError::from_io(err, &path))?;
        serde_json::from_slice::<ThemesFile>(&raw).ok()
    };
    let Some(file) = file else {
        std::fs::rename(&path, bad_path(config_dir)).map_err(|err| DcError::from_io(err, &path))?;
        return Ok(Saved::default());
    };
    if file.version > SCHEMA_VERSION {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "The saved themes were written by a newer version of Dev Commander",
            &path,
        ));
    }
    let mut saved = Saved::default();
    for value in file.themes {
        match serde_json::from_value::<UserTheme>(value.clone()) {
            Ok(theme)
                if theme_ok(&theme)
                    && !saved.themes.iter().any(|known| known.id == theme.id)
                    && saved.themes.len() < MAX_USER_THEMES =>
            {
                saved.themes.push(theme);
            }
            _ => saved.left_out.push(value),
        }
    }
    Ok(saved)
}

fn write(config_dir: &Path, saved: Saved) -> DcResult<()> {
    let internal = |err: serde_json::Error| DcError::new(DcErrorCode::Internal, err.to_string());
    let path = config_dir.join(USER_THEMES_FILE_NAME);
    let mut themes = saved
        .themes
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(internal)?;
    let own = themes.len();
    themes.extend(saved.left_out);
    let mut file = ThemesFile {
        version: SCHEMA_VERSION,
        themes,
    };
    if file.themes.len() > own
        && serde_json::to_vec_pretty(&file).map_err(internal)?.len() as u64 > MAX_FILE_BYTES
    {
        // together too large to be read again: the left out entries move to a copy
        std::fs::copy(&path, bad_path(config_dir)).map_err(|err| DcError::from_io(err, &path))?;
        file.themes.truncate(own);
    }
    atomic_write_json(&path, &file)
}

/// Creates a theme (no `id`) or replaces a saved one, and returns it as it was written: the
/// name gets a number if another theme has it.
pub fn save_user_theme(config_dir: &Path, draft: UserThemeDraft) -> DcResult<UserTheme> {
    let _guard = lock();
    let mut saved = read(config_dir)?;
    let at = match &draft.id {
        Some(id) => Some(
            saved
                .themes
                .iter()
                .position(|theme| &theme.id == id)
                .ok_or_else(|| not_found(id))?,
        ),
        None => None,
    };
    if at.is_none() && saved.themes.len() >= MAX_USER_THEMES {
        return Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.tooManyThemes",
            BTreeMap::from([("max".to_string(), MAX_USER_THEMES.to_string())]),
            format!("There are {MAX_USER_THEMES} saved themes already"),
        ));
    }
    let name = unique_name(draft.name.trim(), &saved.themes, draft.id.as_deref());
    let theme = UserTheme {
        id: draft.id.unwrap_or_else(|| new_id(&name, &saved)),
        name,
        base_theme_id: draft.base_theme_id,
        base_scheme_id: draft.base_scheme_id,
        tokens: draft.tokens,
    };
    if !theme_ok(&theme) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "The theme has an invalid name, base, or color",
        ));
    }
    match at {
        Some(at) => saved.themes[at] = theme.clone(),
        None => saved.themes.push(theme.clone()),
    }
    write(config_dir, saved)?;
    Ok(theme)
}

pub fn delete_user_theme(config_dir: &Path, id: &str) -> DcResult<()> {
    let _guard = lock();
    let mut saved = read(config_dir)?;
    let before = saved.themes.len();
    saved.themes.retain(|theme| theme.id != id);
    if saved.themes.len() == before {
        return Err(not_found(id));
    }
    // a second entry with this id would come back in its place
    saved
        .left_out
        .retain(|entry| entry.get("id").and_then(Value::as_str) != Some(id));
    write(config_dir, saved)
}

fn not_found(id: &str) -> DcError {
    let shown = if is_user_theme_id(id) { id } else { "?" };
    DcError::new(
        DcErrorCode::NotFound,
        format!("Saved theme not found: {shown}"),
    )
}

fn unique_name(wanted: &str, themes: &[UserTheme], own_id: Option<&str>) -> String {
    let taken = |name: &str| {
        builtin_themes().iter().any(|theme| theme.name == name)
            || themes
                .iter()
                .any(|theme| theme.name == name && Some(theme.id.as_str()) != own_id)
    };
    if !taken(wanted) {
        return wanted.to_string();
    }
    let short: String = wanted.chars().take(MAX_THEME_NAME_CHARS - 6).collect();
    let mut number = 2;
    loop {
        let name = format!("{} ({number})", short.trim_end());
        if !taken(&name) {
            return name;
        }
        number += 1;
    }
}

fn new_id(name: &str, saved: &Saved) -> String {
    let mut slug = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let slug = match slug.trim_end_matches('-') {
        "" => "theme",
        slug => slug,
    };
    let mut id = format!("{ID_PREFIX}{slug}");
    let mut number = 2;
    while saved.has_id(&id) {
        id = format!("{ID_PREFIX}{slug}-{number}");
        number += 1;
    }
    id
}

// --- Settings sync ---

/// User themes stay on this computer: what is synced names the built-in themes under them.
pub fn to_portable_theme_ids(
    config_dir: &Path,
    appearance: &mut AppearanceSettings,
    ide_settings: Option<&mut Value>,
) {
    let themes = load_user_themes(config_dir).unwrap_or_default();
    let base = |id: &str, scheme: bool| -> Option<String> {
        if !is_user_theme_id(id) {
            return None;
        }
        let theme = themes.iter().find(|theme| theme.id == id);
        Some(match theme {
            Some(theme) if scheme => theme.base_scheme_id.clone(),
            Some(theme) => theme.base_theme_id.clone(),
            None => "islands-light".to_string(),
        })
    };
    let linked = appearance.link_editor_to_ide_theme;
    if let Some(id) = base(&appearance.ide_theme_id, false) {
        appearance.ide_theme_id = id;
    }
    if linked {
        appearance.editor_scheme_id = appearance.ide_theme_id.clone();
    } else if let Some(id) = base(&appearance.editor_scheme_id, true) {
        appearance.editor_scheme_id = id;
    }
    let Some(doc) = ide_settings else {
        return;
    };
    for (path, scheme) in DOC_THEME_IDS {
        if let Some(slot) = doc.pointer_mut(path)
            && let Some(id) = slot.as_str().and_then(|id| base(id, scheme && !linked))
        {
            *slot = Value::String(id);
        }
    }
    for scheme in named_schemes(doc) {
        if let Some(id) = scheme.1.as_str().and_then(|id| base(id, true)) {
            *scheme.1 = Value::String(id);
        }
    }
}

/// The color schemes the user named in the settings, and the scheme each stands on.
fn named_schemes(doc: &mut Value) -> impl Iterator<Item = (&String, &mut Value)> {
    doc.pointer_mut("/colorSchemeOverrides/customSchemes")
        .and_then(Value::as_object_mut)
        .into_iter()
        .flatten()
        .filter_map(|(name, scheme)| Some((name, scheme.get_mut("baseSchemeId")?)))
}

/// A named scheme that stands on a user theme here and comes back on the built-in one under it
/// stays on the user theme.
fn keep_local_scheme_bases(config_dir: &Path, doc: &mut Value) {
    let Some(mut local) = std::fs::read(config_dir.join("ide_settings.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
    else {
        return;
    };
    let themes = load_user_themes(config_dir).unwrap_or_default();
    let local: BTreeMap<String, String> = named_schemes(&mut local)
        .filter_map(|(name, id)| Some((name.clone(), id.as_str()?.to_string())))
        .collect();
    for (name, base) in named_schemes(doc) {
        let mine = local
            .get(name)
            .and_then(|id| themes.iter().find(|theme| &theme.id == id));
        if let Some(theme) = mine
            && base.as_str() == Some(&theme.base_scheme_id)
        {
            *base = Value::String(theme.id.clone());
        }
    }
}

/// Where `ide_settings.json` names a theme, and whether it means its editor scheme.
const DOC_THEME_IDS: [(&str, bool); 3] = [
    ("/appearance/ideThemeId", false),
    ("/appearance/editorSchemeId", true),
    ("/colorSchemeOverrides/baseSchemeId", true),
];

/// The other way round: if the synced settings name exactly the built-in themes under the
/// user theme that is active here, that user theme stays active.
pub fn keep_local_theme_ids(
    config_dir: &Path,
    appearance: &mut AppearanceSettings,
    mut ide_settings: Option<&mut Value>,
) -> DcResult<()> {
    if let Some(doc) = ide_settings.as_deref_mut() {
        keep_local_scheme_bases(config_dir, doc);
    }
    let local = crate::settings::load_appearance_settings(config_dir)?;
    if !is_user_theme_id(&local.ide_theme_id) && !is_user_theme_id(&local.editor_scheme_id) {
        return Ok(());
    }
    let mut portable = local.clone();
    to_portable_theme_ids(config_dir, &mut portable, None);
    if portable.ide_theme_id != appearance.ide_theme_id
        || portable.editor_scheme_id != appearance.editor_scheme_id
        || portable.link_editor_to_ide_theme != appearance.link_editor_to_ide_theme
    {
        return Ok(());
    }
    appearance.ide_theme_id = local.ide_theme_id.clone();
    appearance.editor_scheme_id = local.editor_scheme_id.clone();
    let Some(doc) = ide_settings else {
        return Ok(());
    };
    for (path, scheme) in DOC_THEME_IDS {
        if let Some(slot) = doc.pointer_mut(path) {
            *slot = Value::String(if scheme {
                local.editor_scheme_id.clone()
            } else {
                local.ide_theme_id.clone()
            });
        }
    }
    Ok(())
}
