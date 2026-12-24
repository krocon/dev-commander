use dc_core::{
    AppearanceSettings, DcErrorCode, MAX_USER_THEMES, UserTheme, UserThemeDraft,
    build_sync_profile_bundle, delete_user_theme, export_sync_profile_bundle,
    import_sync_profile_json, is_user_theme_id, load_appearance_settings, load_user_themes,
    save_appearance_settings, save_user_theme, theme_color_value_ok, theme_token_name_ok,
};
use std::collections::BTreeMap;
use std::path::Path;

fn draft(name: &str) -> UserThemeDraft {
    UserThemeDraft {
        id: None,
        name: name.to_string(),
        base_theme_id: "darcula".to_string(),
        base_scheme_id: "nord".to_string(),
        tokens: BTreeMap::from([
            ("--dc-accent".to_string(), "#ff0000".to_string()),
            ("--ed-match-fg".to_string(), "var(--dc-accent)".to_string()),
        ]),
    }
}

fn saved(dir: &Path, name: &str) -> UserTheme {
    save_user_theme(dir, draft(name)).unwrap()
}

#[test]
fn values_and_tokens_follow_the_table_shared_with_typescript() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("../testdata/theme-colors.json")).unwrap();
    let list = |key: &str| -> Vec<String> { serde_json::from_value(table[key].clone()).unwrap() };
    for value in list("good") {
        assert!(theme_color_value_ok(&value), "{value}");
    }
    for value in list("bad") {
        assert!(!theme_color_value_ok(&value), "{value:?}");
    }
    for name in list("goodTokens") {
        assert!(theme_token_name_ok(&name), "{name}");
    }
    for name in list("badTokens") {
        assert!(!theme_token_name_ok(&name), "{name:?}");
    }
    assert!(!theme_color_value_ok(&format!("#fff{}", " ".repeat(200))));
}

#[test]
fn saves_loads_replaces_and_deletes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    assert!(load_user_themes(dir).unwrap().is_empty());
    let mine = saved(dir, "My Theme");
    assert_eq!(mine.id, "user-my-theme");
    assert_eq!(load_user_themes(dir).unwrap(), std::slice::from_ref(&mine));

    let renamed = save_user_theme(
        dir,
        UserThemeDraft {
            id: Some(mine.id.clone()),
            ..draft("Other")
        },
    )
    .unwrap();
    assert_eq!(
        (renamed.id.as_str(), renamed.name.as_str()),
        ("user-my-theme", "Other")
    );
    assert_eq!(load_user_themes(dir).unwrap().len(), 1);

    delete_user_theme(dir, &mine.id).unwrap();
    assert!(load_user_themes(dir).unwrap().is_empty());
    let gone = delete_user_theme(dir, &mine.id).unwrap_err();
    assert_eq!(gone.code, DcErrorCode::NotFound);
    let gone = save_user_theme(
        dir,
        UserThemeDraft {
            id: Some(mine.id),
            ..draft("x")
        },
    );
    assert_eq!(gone.unwrap_err().code, DcErrorCode::NotFound);
}

#[test]
fn names_and_ids_are_unique_and_a_theme_may_keep_its_name() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let a = saved(dir, "Farbe");
    let b = saved(dir, "Farbe");
    assert_eq!(
        (b.name.as_str(), b.id.as_str()),
        ("Farbe (2)", "user-farbe-2")
    );
    assert_eq!(
        saved(dir, "Darcula").name,
        "Darcula (2)",
        "a built-in has it"
    );
    assert_eq!(saved(dir, "\u{65e5}\u{672c}").id, "user-theme");
    let same = save_user_theme(
        dir,
        UserThemeDraft {
            id: Some(a.id),
            ..draft("Farbe")
        },
    )
    .unwrap();
    assert_eq!(same.name, "Farbe");
    let long = saved(dir, &"x".repeat(80));
    let longer = saved(dir, &"x".repeat(80));
    assert_eq!(long.name.chars().count(), 80);
    assert!(longer.name.ends_with(" (2)") && longer.name.chars().count() <= 80);
}

#[test]
fn refuses_what_must_not_reach_a_stylesheet() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let token = |name: &str, value: &str| UserThemeDraft {
        tokens: BTreeMap::from([(name.to_string(), value.to_string())]),
        ..draft("x")
    };
    for bad in [
        draft(""),
        draft("a\nb"),
        draft(&"x".repeat(81)),
        token("--dc-accent", "red;}"),
        token("--dc-shadow", "#fff"),
        UserThemeDraft {
            tokens: BTreeMap::new(),
            ..draft("x")
        },
        UserThemeDraft {
            base_theme_id: "user-x".into(),
            ..draft("x")
        },
        UserThemeDraft {
            tokens: (0..201)
                .map(|i| (format!("--dc-x{i}"), "#fff".to_string()))
                .collect(),
            ..draft("x")
        },
    ] {
        let shown = format!("{:?}", bad.name);
        assert_eq!(
            save_user_theme(dir, bad).unwrap_err().code,
            DcErrorCode::InvalidInput,
            "{shown}"
        );
    }
    assert!(load_user_themes(dir).unwrap().is_empty());
}

#[test]
fn a_broken_file_is_set_aside_and_a_bad_entry_left_out() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let file = dir.join("user_themes.json");
    std::fs::write(&file, "{ not json").unwrap();
    assert!(load_user_themes(dir).unwrap().is_empty());
    assert!(!file.exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("user_themes.json.bad")).unwrap(),
        "{ not json"
    );

    let good = saved(dir, "Good");
    let mut raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let mut evil = raw["themes"][0].clone();
    evil["id"] = "user-evil".into();
    evil["tokens"]["--dc-accent"] = "url(https://x)".into();
    let list = raw["themes"].as_array_mut().unwrap();
    list.insert(0, evil);
    list.push(serde_json::json!(7));
    list.push(list[1].clone());
    std::fs::write(&file, raw.to_string()).unwrap();
    assert_eq!(load_user_themes(dir).unwrap(), std::slice::from_ref(&good));

    // the entries left out survive every change: a later version may read them again
    let entries = || -> Vec<serde_json::Value> {
        let file: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        file["themes"].as_array().unwrap().clone()
    };
    let left_out = |list: &[serde_json::Value]| {
        list.iter().any(|entry| entry["id"] == "user-evil") && list.contains(&7.into())
    };
    let other = saved(dir, "Evil");
    assert_ne!(
        other.id, "user-evil",
        "the id of an entry left out is taken"
    );
    assert!(left_out(&entries()));
    delete_user_theme(dir, &good.id).unwrap();
    assert!(left_out(&entries()));
    assert_eq!(load_user_themes(dir).unwrap(), [other]);
}

#[test]
fn a_second_broken_file_does_not_replace_the_first() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("user_themes.json");
    for broken in ["{ one", "{ two"] {
        std::fs::write(&file, broken).unwrap();
        assert!(load_user_themes(tmp.path()).unwrap().is_empty());
    }
    let read = |name: &str| std::fs::read_to_string(tmp.path().join(name)).unwrap();
    assert_eq!(read("user_themes.json.bad"), "{ one");
    assert_eq!(read("user_themes.json.bad-2"), "{ two");
}

#[test]
fn sync_names_the_base_in_named_color_schemes_too() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mine = saved(dir, "Mine");
    let schemes = serde_json::json!({
        "colorSchemeOverrides": { "customSchemes": {
            "Own": { "baseSchemeId": mine.id },
            "Plain": { "baseSchemeId": "darcula" }
        } }
    });
    std::fs::write(dir.join("ide_settings.json"), schemes.to_string()).unwrap();
    let base = |doc: &serde_json::Value, name: &str| {
        doc["colorSchemeOverrides"]["customSchemes"][name]["baseSchemeId"].clone()
    };
    let (bundle, _) = build_sync_profile_bundle(dir, None).unwrap();
    let doc = bundle.ide_settings_doc.unwrap();
    assert_eq!(base(&doc, "Own"), "nord");
    assert_eq!(base(&doc, "Plain"), "darcula");

    // back on this computer the scheme still stands on the own theme
    let json = export_sync_profile_bundle(dir, None).unwrap().json;
    import_sync_profile_json(dir, &json).unwrap();
    let doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("ide_settings.json")).unwrap()).unwrap();
    assert_eq!(base(&doc, "Own"), mine.id);
    assert_eq!(base(&doc, "Plain"), "darcula");
}

#[test]
fn a_file_of_a_newer_version_is_never_overwritten() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("user_themes.json");
    let newer = r#"{"version":2,"themes":[]}"#;
    std::fs::write(&file, newer).unwrap();
    assert!(load_user_themes(tmp.path()).is_err());
    assert!(save_user_theme(tmp.path(), draft("x")).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
}

#[test]
fn holds_a_limited_number_also_with_several_writers() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::thread::scope(|scope| {
        for t in 0..4 {
            scope.spawn(move || {
                for i in 0..MAX_USER_THEMES / 4 {
                    saved(dir, &format!("t{t} {i}"));
                }
            });
        }
    });
    assert_eq!(load_user_themes(dir).unwrap().len(), MAX_USER_THEMES);
    let full = save_user_theme(dir, draft("one more")).unwrap_err();
    assert_eq!(full.message_key.as_deref(), Some("errors.tooManyThemes"));
}

#[test]
fn appearance_keeps_the_id_of_a_user_theme() {
    assert!(is_user_theme_id("user-x-2"));
    for bad in [
        "user-",
        "user-X",
        "x",
        "user-a b",
        &format!("user-{}", "x".repeat(80)),
    ] {
        assert!(!is_user_theme_id(bad), "{bad}");
    }
    let settings = |id: &str| {
        AppearanceSettings {
            ide_theme_id: id.to_string(),
            editor_scheme_id: "user-y".to_string(),
            link_editor_to_ide_theme: false,
            ..AppearanceSettings::default()
        }
        .sanitized()
    };
    assert_eq!(settings("user-x").ide_theme_id, "user-x");
    assert_eq!(settings("user-x").editor_scheme_id, "user-y");
    assert_eq!(settings("user-X").ide_theme_id, "islands-light");
}

#[test]
fn sync_names_the_built_in_base_and_keeps_the_local_theme() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mine = saved(dir, "Mine");
    let choose = |ide: &str, scheme: &str| {
        let settings = AppearanceSettings {
            ide_theme_id: ide.to_string(),
            editor_scheme_id: scheme.to_string(),
            link_editor_to_ide_theme: false,
            ..AppearanceSettings::default()
        };
        save_appearance_settings(dir, settings).unwrap();
        let doc = serde_json::json!({
            "appearance": { "ideThemeId": ide, "editorSchemeId": scheme },
            "colorSchemeOverrides": { "baseSchemeId": scheme }
        });
        std::fs::write(dir.join("ide_settings.json"), doc.to_string()).unwrap();
    };
    choose(&mine.id, &mine.id);
    let (bundle, _) = build_sync_profile_bundle(dir, None).unwrap();
    assert_eq!(bundle.appearance.ide_theme_id, "darcula");
    assert_eq!(bundle.appearance.editor_scheme_id, "nord");
    let doc = bundle.ide_settings_doc.unwrap();
    assert_eq!(doc["appearance"]["ideThemeId"], "darcula");
    assert_eq!(doc["appearance"]["editorSchemeId"], "nord");
    assert_eq!(doc["colorSchemeOverrides"]["baseSchemeId"], "nord");

    // the same settings come back: the own theme stays chosen
    let json = export_sync_profile_bundle(dir, None).unwrap().json;
    import_sync_profile_json(dir, &json).unwrap();
    assert_eq!(load_appearance_settings(dir).unwrap().ide_theme_id, mine.id);
    let doc = std::fs::read_to_string(dir.join("ide_settings.json")).unwrap();
    assert!(doc.contains(&mine.id) && !doc.contains("darcula"));

    // another choice from another computer wins
    choose("dracula", "dracula");
    let other = export_sync_profile_bundle(dir, None).unwrap().json;
    choose(&mine.id, &mine.id);
    import_sync_profile_json(dir, &other).unwrap();
    assert_eq!(
        load_appearance_settings(dir).unwrap().ide_theme_id,
        "dracula"
    );
}
