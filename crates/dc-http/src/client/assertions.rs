//! Post-response assertion expression evaluator.

use super::transport::find_header_value;
use crate::env::{json_value_to_string, resolve_json_path};
use crate::models::{HttpAssertionResult, HttpResponseData};
use regex::Regex;
use serde_json::Value;

/// Evaluates a list of post-response assertion expressions against `response`.
#[must_use]
pub fn evaluate_assertions(
    response: &HttpResponseData,
    expressions: &[String],
) -> Vec<HttpAssertionResult> {
    let parsed_json: Option<Value> = serde_json::from_str(&response.body).ok();
    expressions
        .iter()
        .map(|expr| evaluate_single_assertion(response, parsed_json.as_ref(), expr))
        .collect()
}

#[derive(Debug, Clone)]
enum EvalVal {
    Missing,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Json(Value),
}

impl EvalVal {
    fn from_json(v: Value) -> Self {
        match v {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(b),
            Value::Number(n) => match n.as_f64() {
                Some(f) => Self::Number(f),
                None => Self::String(n.to_string()),
            },
            Value::String(s) => Self::String(s),
            other => Self::Json(other),
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Missing => "<missing>".to_owned(),
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            Self::String(s) => s.clone(),
            Self::Json(v) => json_value_to_string(v),
        }
    }
}

fn evaluate_single_assertion(
    response: &HttpResponseData,
    parsed_json: Option<&Value>,
    expr: &str,
) -> HttpAssertionResult {
    let trimmed = expr.trim();

    if let Some(lhs_raw) = trimmed.strip_suffix(" exists") {
        let actual = resolve_assertion_lhs(response, parsed_json, lhs_raw.trim());
        let passed = !matches!(actual, EvalVal::Missing | EvalVal::Null);
        let actual_str = actual.display();
        return HttpAssertionResult {
            expression: trimmed.to_owned(),
            passed,
            actual: actual_str.clone(),
            expected: "exists".to_owned(),
            message: if passed {
                format!("Passed: '{lhs_raw}' exists ({actual_str})")
            } else {
                format!("Failed: '{lhs_raw}' is missing or null")
            },
        };
    }

    let operators = [
        " not contains ",
        " !contains ",
        " contains ",
        " matches ",
        " == ",
        " != ",
        " >= ",
        " <= ",
        " > ",
        " < ",
        "==",
        "!=",
        ">=",
        "<=",
        ">",
        "<",
    ];

    for op in operators {
        if let Some((lhs_raw, rhs_raw)) = trimmed.split_once(op) {
            let op_trimmed = op.trim();
            let actual = resolve_assertion_lhs(response, parsed_json, lhs_raw.trim());
            let expected_clean = unquote_assertion_rhs(rhs_raw.trim());
            let (passed, detail) = compare_assertion(&actual, op_trimmed, &expected_clean);
            return HttpAssertionResult {
                expression: trimmed.to_owned(),
                passed,
                actual: actual.display(),
                expected: format!("{op_trimmed} {expected_clean}"),
                message: detail,
            };
        }
    }

    HttpAssertionResult {
        expression: trimmed.to_owned(),
        passed: false,
        actual: "<invalid>".to_owned(),
        expected: "<operator>".to_owned(),
        message: format!("Unsupported assertion syntax: '{trimmed}'"),
    }
}

fn resolve_assertion_lhs(
    response: &HttpResponseData,
    parsed_json: Option<&Value>,
    lhs: &str,
) -> EvalVal {
    match lhs {
        "status" | "response.status" => EvalVal::Number(f64::from(response.status)),
        "size" | "bodySize" | "body.size" => EvalVal::Number(response.body_size_bytes as f64),
        "timing.total" | "timing.totalMs" => EvalVal::Number(response.timing.total_ms as f64),
        "timing.ttfb" | "timing.ttfbMs" => EvalVal::Number(response.timing.ttfb_ms as f64),
        "timing.dns" | "timing.dnsMs" => EvalVal::Number(response.timing.dns_ms as f64),
        "timing.connect" | "timing.connectMs" => EvalVal::Number(response.timing.connect_ms as f64),
        "body" => match parsed_json {
            Some(json) => EvalVal::from_json(json.clone()),
            None => EvalVal::String(response.body.clone()),
        },
        other => {
            if let Some(header_name) = other
                .strip_prefix("header.")
                .or_else(|| other.strip_prefix("headers."))
            {
                match find_header_value(&response.headers, header_name.trim()) {
                    Some(v) => EvalVal::String(v.to_owned()),
                    None => EvalVal::Missing,
                }
            } else if let Some(json_path) = other
                .strip_prefix("body.")
                .or_else(|| other.strip_prefix("$."))
            {
                match parsed_json.and_then(|json| resolve_json_path(json, json_path)) {
                    Some(val) => EvalVal::from_json(val),
                    None => EvalVal::Missing,
                }
            } else {
                EvalVal::Missing
            }
        }
    }
}

fn unquote_assertion_rhs(raw: &str) -> String {
    if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        raw[1..raw.len() - 1].to_owned()
    } else {
        raw.to_owned()
    }
}

fn compare_assertion(actual: &EvalVal, op: &str, rhs: &str) -> (bool, String) {
    let actual_disp = actual.display();
    if matches!(actual, EvalVal::Missing) {
        return (
            false,
            format!("Failed: value was missing (expected {op} {rhs})"),
        );
    }

    match op {
        "==" => {
            let eq = values_equal(actual, rhs);
            let msg = if eq {
                format!("Passed: {actual_disp} == {rhs}")
            } else {
                format!("Failed: expected {rhs}, got {actual_disp}")
            };
            (eq, msg)
        }
        "!=" => {
            let neq = !values_equal(actual, rhs);
            let msg = if neq {
                format!("Passed: {actual_disp} != {rhs}")
            } else {
                format!("Failed: expected value != {rhs}, got {actual_disp}")
            };
            (neq, msg)
        }
        ">" | ">=" | "<" | "<=" => {
            let (Some(a), Ok(b)) = (actual.as_f64(), rhs.parse::<f64>()) else {
                return (
                    false,
                    format!("Failed: cannot numerically compare '{actual_disp}' {op} '{rhs}'"),
                );
            };
            let ok = match op {
                ">" => a > b,
                ">=" => a >= b,
                "<" => a < b,
                "<=" => a <= b,
                _ => false,
            };
            let msg = if ok {
                format!("Passed: {actual_disp} {op} {rhs}")
            } else {
                format!("Failed: {actual_disp} is not {op} {rhs}")
            };
            (ok, msg)
        }
        "contains" | "not contains" | "!contains" => {
            let contains = match actual {
                EvalVal::Json(Value::Array(items)) => {
                    items.iter().any(|item| json_value_to_string(item) == rhs)
                }
                _ => actual_disp.contains(rhs),
            };
            let passed = if op == "contains" {
                contains
            } else {
                !contains
            };
            let msg = if passed {
                format!("Passed: '{actual_disp}' {op} '{rhs}'")
            } else {
                format!("Failed: '{actual_disp}' did not satisfy '{op} {rhs}'")
            };
            (passed, msg)
        }
        "matches" => match Regex::new(rhs) {
            Ok(re) => {
                let passed = re.is_match(&actual_disp);
                let msg = if passed {
                    format!("Passed: '{actual_disp}' matches /{rhs}/")
                } else {
                    format!("Failed: '{actual_disp}' does not match /{rhs}/")
                };
                (passed, msg)
            }
            Err(err) => (false, format!("Invalid regex '{rhs}': {err}")),
        },
        _ => (false, format!("Unsupported operator '{op}'")),
    }
}

fn values_equal(actual: &EvalVal, rhs: &str) -> bool {
    match actual {
        EvalVal::Null => rhs.eq_ignore_ascii_case("null"),
        EvalVal::Bool(b) => rhs.parse::<bool>().is_ok_and(|rb| rb == *b),
        EvalVal::Number(n) => rhs
            .parse::<f64>()
            .is_ok_and(|rn| (*n - rn).abs() < f64::EPSILON),
        EvalVal::String(s) => s == rhs,
        EvalVal::Json(v) => json_value_to_string(v) == rhs,
        EvalVal::Missing => false,
    }
}
