//! Limits of the messages between the live color editor and the main window.

use dc_core::theme_studio::messages::{
    StudioHostMsg, StudioMsg, StudioRelayEvent, check_host, check_studio,
};
use dc_core::{DcErrorCode, DcResult};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("../testdata/theme-studio-messages.json")).unwrap()
}

fn studio(value: Value) -> DcResult<()> {
    check_studio(&serde_json::from_value::<StudioMsg>(value).unwrap())
}

fn host(value: Value) -> DcResult<()> {
    check_host(&serde_json::from_value::<StudioHostMsg>(value).unwrap())
}

fn refused(result: DcResult<()>, what: &str) {
    assert_eq!(
        result.expect_err(what).code,
        DcErrorCode::InvalidInput,
        "{what}"
    );
}

fn many_tokens(count: usize) -> Value {
    (0..count)
        .map(|i| (format!("--dc-x{i}"), json!("#000")))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn round_trip<T: Serialize + DeserializeOwned>(values: &Value, check: impl Fn(&T)) {
    for value in values.as_array().unwrap() {
        let msg: T = serde_json::from_value(value.clone()).unwrap();
        check(&msg);
        assert_eq!(&serde_json::to_value(&msg).unwrap(), value);
    }
}

#[test]
fn examples_round_trip() {
    let all = fixture();
    round_trip(&all["studio"], |msg| check_studio(msg).unwrap());
    round_trip(&all["host"], |msg| check_host(msg).unwrap());
    round_trip(&all["relay"], |_: &StudioRelayEvent| ());
}

#[test]
fn refuses_unknown_fields_and_types() {
    for value in [
        json!({"type":"end","extra":1}),
        json!({"type":"patch","tokens":{},"dirty":true,"path":"/etc"}),
        json!({"type":"init"}),
        json!({"type":"nope"}),
    ] {
        assert!(
            serde_json::from_value::<StudioMsg>(value.clone()).is_err(),
            "{value}"
        );
    }
    let mut init = fixture()["host"][0].clone();
    init["theme"]["extra"] = json!(true);
    assert!(serde_json::from_value::<StudioHostMsg>(init).is_err());
}

#[test]
fn bounds_what_the_studio_says() {
    let draft = |name: &str, tokens: Value| {
        studio(json!({"type":"draft","name":name,"tokens":tokens,"dirty":true}))
    };
    draft("a", many_tokens(200)).unwrap();
    // an empty name is a state of the text field; saving needs one
    draft("", json!({})).unwrap();
    refused(draft(&"x".repeat(81), json!({})), "long name");
    refused(draft("a\nb", json!({})), "control character");
    refused(draft("a", many_tokens(201)), "201 tokens");
    for (token, value) in [
        ("--dc-bg", "red; x"),
        ("--dc-bg", "12px"),
        ("--dc-bg", "url(x)"),
        ("dc-bg", "#fff"),
        ("--dc-radius-sm", "#fff"),
    ] {
        refused(draft("a", json!({ token: value })), value);
        refused(
            studio(json!({"type":"patch","tokens":{ token: value },"dirty":true})),
            value,
        );
    }
    let pick = |ms: u32| studio(json!({"type":"pick","mode":"token","delayMs":ms}));
    pick(10_000).unwrap();
    refused(pick(10_001), "delay");
    refused(studio(json!({"type":"flash","token":"nope"})), "flash");
    refused(studio(json!({"type":"editing","token":"--Bad"})), "editing");
    for name in ["", "  ", &"x".repeat(81)] {
        refused(
            studio(json!({"type":"save","requestId":1,"name":name,"asCopy":true})),
            "save name",
        );
    }
}

#[test]
fn bounds_what_the_main_window_says() {
    let init = |key: &str, value: Value| {
        let mut msg = fixture()["host"][0].clone();
        match key.strip_prefix("theme.") {
            Some(inner) => msg["theme"][inner] = value,
            None => msg[key] = value,
        }
        host(msg)
    };
    init("theme.tokens", many_tokens(200)).unwrap();
    init("theme.id", json!("user-x")).unwrap();
    init("pickShortcut", Value::Null).unwrap();
    init("takenNames", json!(vec!["n"; 200])).unwrap();
    init("draft", json!({"name":"","tokens":{}})).unwrap();
    for (key, value) in [
        ("theme.id", json!("nope")),
        ("theme.name", json!("x".repeat(81))),
        ("theme.tokens", many_tokens(201)),
        ("draft", json!({"name":"x".repeat(81),"tokens":{}})),
        ("draft", json!({"name":"n","tokens":many_tokens(201)})),
        ("takenNames", json!(vec!["n"; 201])),
        ("takenNames", json!(["x".repeat(81)])),
        ("language", json!("it")),
        ("platform", json!("beos")),
        ("pickShortcut", json!("x".repeat(41))),
        ("pickShortcut", json!("a\u{7}")),
    ] {
        refused(init(key, value), key);
    }

    let picked = |count: usize, value: &str, token: Value, selected: u8| {
        let item = json!({"role":"text","token":token,"value":value,"mixed":false});
        host(json!({
            "type":"picked","purpose":"token","items":vec![item; count],"selected":selected
        }))
    };
    picked(16, "#fff", json!("--dc-bg"), 15).unwrap();
    refused(picked(17, "#fff", Value::Null, 0), "17 items");
    refused(picked(1, "url(x)", Value::Null, 0), "value");
    refused(picked(1, "#fff", json!("bg"), 0), "token");
    refused(picked(2, "#fff", Value::Null, 2), "selected");
    for value in [
        json!({"type":"saveFailed","requestId":1,"message":"x".repeat(301)}),
        json!({"type":"saved","requestId":1,"id":"../x","name":"n"}),
        json!({"type":"language","language":"xx"}),
        json!({"type":"pickState","mode":"token","countdownMs":10_001}),
    ] {
        let what = value["type"].to_string();
        refused(host(value), &what);
    }
}
