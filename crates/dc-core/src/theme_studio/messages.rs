//! What the two windows may say to each other. Each direction has its own type, unknown fields
//! are refused, and every text, count, and color is bounded. The TypeScript types are generated
//! from here (`pnpm ipc:types:generate`); `testdata/theme-studio-messages.json` holds one example
//! of every message.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::theme::find_theme;
use crate::user_themes::{
    MAX_THEME_NAME_CHARS, MAX_THEME_TOKENS, is_user_theme_id, theme_color_value_ok, theme_name_ok,
    theme_token_name_ok,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_PICK_ITEMS: usize = 16;
pub const MAX_TAKEN_NAMES: usize = 200;
pub const MAX_DELAY_MS: u32 = 10_000;
pub const MAX_MESSAGE_CHARS: usize = 300;
pub const MAX_SHORTCUT_CHARS: usize = 40;
const LANGUAGES: [&str; 6] = ["en", "de", "fr", "es", "pl", "ru"];
const PLATFORMS: [&str; 3] = ["macos", "windows", "linux"];

/// `Token`: point at an area to find its color of the theme; `Color`: take the color itself
/// (eyedropper).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum StudioPickMode {
    Off,
    Token,
    Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum StudioPickRole {
    Text,
    Icon,
    Background,
    Border,
    Outline,
    Fill,
    Stroke,
    Declared,
}

/// One color of the spot the user pointed at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StudioPickItem {
    pub role: StudioPickRole,
    /// `None`: not a color of the theme.
    pub token: Option<String>,
    pub value: String,
    /// The color is mixed from this token and others.
    pub mixed: bool,
}

/// The look the app shows, as the starting point of the draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StudioTheme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub built_in: bool,
    pub tokens: BTreeMap<String, String>,
}

/// Unsaved changes, for a studio whose page was loaded again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StudioDraft {
    pub name: String,
    pub tokens: BTreeMap<String, String>,
}

/// Studio -> main window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum StudioMsg {
    Draft {
        name: String,
        tokens: BTreeMap<String, String>,
        dirty: bool,
    },
    /// Only what changed (while a slider moves).
    Patch {
        tokens: BTreeMap<String, String>,
        dirty: bool,
    },
    Pick {
        mode: StudioPickMode,
        delay_ms: u32,
    },
    /// The color shown in the editor.
    Editing {
        token: Option<String>,
    },
    Flash {
        token: String,
    },
    Save {
        request_id: u32,
        name: String,
        as_copy: bool,
    },
    /// Answer to `CloseRequested`: heard, the user is being asked. For the hub only.
    Asked {},
    /// Answer to `CloseRequested`: go on editing. For the hub only, never forwarded.
    KeepOpen {},
    /// Drop the draft, the session is over.
    End {},
}

/// Main window -> studio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum StudioHostMsg {
    Init {
        theme: StudioTheme,
        draft: Option<StudioDraft>,
        taken_names: Vec<String>,
        language: String,
        platform: String,
        pick_shortcut: Option<String>,
    },
    PickState {
        mode: StudioPickMode,
        countdown_ms: u32,
    },
    Picked {
        purpose: StudioPickMode,
        items: Vec<StudioPickItem>,
        selected: u8,
    },
    Saved {
        request_id: u32,
        id: String,
        name: String,
    },
    SaveFailed {
        request_id: u32,
        message: String,
    },
    Language {
        language: String,
    },
}

/// What a window hears on its channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum StudioRelayEvent {
    PeerReady {},
    PeerClosed {},
    CloseRequested {
        quit: bool,
    },
    /// To the main window: the studio has (lost) the keyboard focus.
    StudioFocus {
        focused: bool,
    },
    Studio {
        msg: StudioMsg,
    },
    Host {
        msg: StudioHostMsg,
    },
}

fn check(ok: bool, what: &str) -> DcResult<()> {
    if ok {
        Ok(())
    } else {
        Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Color editor message out of bounds: {what}"),
        ))
    }
}

fn short(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.chars().any(char::is_control)
}

fn tokens_ok(tokens: &BTreeMap<String, String>) -> bool {
    tokens.len() <= MAX_THEME_TOKENS
        && tokens
            .iter()
            .all(|(name, value)| theme_token_name_ok(name) && theme_color_value_ok(value))
}

fn token_or_none(token: &Option<String>) -> bool {
    token.as_deref().is_none_or(theme_token_name_ok)
}

/// The limits of what the studio may say.
pub fn check_studio(msg: &StudioMsg) -> DcResult<()> {
    match msg {
        StudioMsg::Draft { name, tokens, .. } => {
            check(short(name, MAX_THEME_NAME_CHARS), "name")?;
            check(tokens_ok(tokens), "tokens")
        }
        StudioMsg::Patch { tokens, .. } => check(tokens_ok(tokens), "tokens"),
        StudioMsg::Pick { delay_ms, .. } => check(*delay_ms <= MAX_DELAY_MS, "delay"),
        StudioMsg::Editing { token } => check(token_or_none(token), "token name"),
        StudioMsg::Flash { token } => check(theme_token_name_ok(token), "token name"),
        StudioMsg::Save { name, .. } => check(theme_name_ok(name), "name"),
        StudioMsg::Asked {} | StudioMsg::KeepOpen {} | StudioMsg::End {} => Ok(()),
    }
}

/// The limits of what the main window may say.
pub fn check_host(msg: &StudioHostMsg) -> DcResult<()> {
    let language_ok = |language: &String| LANGUAGES.contains(&language.as_str());
    match msg {
        StudioHostMsg::Init {
            theme,
            draft,
            taken_names,
            language,
            platform,
            pick_shortcut,
        } => {
            check(
                is_user_theme_id(&theme.id) || find_theme(&theme.id).is_some(),
                "theme id",
            )?;
            check(short(&theme.name, MAX_THEME_NAME_CHARS), "theme name")?;
            check(tokens_ok(&theme.tokens), "tokens")?;
            if let Some(draft) = draft {
                check(short(&draft.name, MAX_THEME_NAME_CHARS), "draft name")?;
                check(tokens_ok(&draft.tokens), "draft tokens")?;
            }
            check(
                taken_names.len() <= MAX_TAKEN_NAMES
                    && taken_names.iter().all(|n| short(n, MAX_THEME_NAME_CHARS)),
                "taken names",
            )?;
            check(language_ok(language), "language")?;
            check(PLATFORMS.contains(&platform.as_str()), "platform")?;
            check(
                pick_shortcut
                    .as_deref()
                    .is_none_or(|keys| short(keys, MAX_SHORTCUT_CHARS)),
                "shortcut",
            )
        }
        StudioHostMsg::PickState { countdown_ms, .. } => {
            check(*countdown_ms <= MAX_DELAY_MS, "countdown")
        }
        StudioHostMsg::Picked {
            items, selected, ..
        } => {
            check(items.len() <= MAX_PICK_ITEMS, "items")?;
            check(
                items
                    .iter()
                    .all(|item| theme_color_value_ok(&item.value) && token_or_none(&item.token)),
                "item",
            )?;
            check(
                items.is_empty() || usize::from(*selected) < items.len(),
                "selected",
            )
        }
        StudioHostMsg::Saved { id, name, .. } => {
            check(is_user_theme_id(id), "theme id")?;
            check(short(name, MAX_THEME_NAME_CHARS), "theme name")
        }
        StudioHostMsg::SaveFailed { message, .. } => {
            check(message.chars().count() <= MAX_MESSAGE_CHARS, "message")
        }
        StudioHostMsg::Language { language } => check(language_ok(language), "language"),
    }
}
