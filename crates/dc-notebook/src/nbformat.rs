//! Lossless nbformat v4 `.ipynb` parser, revision calculator, and atomic serializer.

use crate::models::{
    NotebookCell, NotebookCellType, NotebookDocument, NotebookOutput, NotebookOutputKind,
    NotebookSaveResult,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

/// Maximum notebook file size accepted by `load_notebook_file` (32 MiB).
pub const MAX_NOTEBOOK_BYTES: u64 = 32 * 1024 * 1024;

/// Computes a deterministic SHA-256 hex digest over raw notebook bytes for optimistic concurrency.
#[must_use]
pub fn compute_notebook_revision(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Reads and parses an `.ipynb` file from disk with a strict size cap.
pub fn load_notebook_file(path: &Path) -> DcResult<NotebookDocument> {
    let meta = fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if !meta.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "Notebook path is not a regular file",
            path,
        ));
    }
    if meta.len() > MAX_NOTEBOOK_BYTES {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            format!(
                "Notebook file exceeds maximum supported size of {} MiB ({} bytes)",
                MAX_NOTEBOOK_BYTES / (1024 * 1024),
                meta.len()
            ),
            path,
        ));
    }
    let bytes = fs::read(path).map_err(|err| DcError::from_io(err, path))?;
    let text = String::from_utf8(bytes).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Notebook file is not valid UTF-8: {err}"),
            path,
        )
    })?;
    parse_notebook_str(&path.to_string_lossy(), &text)
}

/// Parses an nbformat v4 `.ipynb` JSON string losslessly.
pub fn parse_notebook_str(path: &str, raw: &str) -> DcResult<NotebookDocument> {
    let revision = compute_notebook_revision(raw.as_bytes());
    let root_val: Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Jupyter notebook JSON: {err}"),
        )
    })?;
    let Some(mut root_obj) = root_val.as_object().cloned() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Notebook root JSON value must be an object",
        ));
    };

    let nbformat = root_obj
        .remove("nbformat")
        .and_then(|v| v.as_u64())
        .map_or(4, |v| v as u32);
    if nbformat != 4 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported nbformat version {nbformat}; only nbformat v4 is supported"),
        ));
    }
    let nbformat_minor = root_obj
        .remove("nbformat_minor")
        .and_then(|v| v.as_u64())
        .map_or(5, |v| v as u32);

    let metadata_map = root_obj
        .remove("metadata")
        .and_then(|v| v.as_object().cloned())
        .map(map_to_btreemap)
        .unwrap_or_default();

    let kernelspec_name = metadata_map
        .get("kernelspec")
        .and_then(Value::as_object)
        .and_then(|ks| ks.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let language = metadata_map
        .get("language_info")
        .and_then(Value::as_object)
        .and_then(|li| li.get("name"))
        .and_then(Value::as_str)
        .or_else(|| {
            metadata_map
                .get("kernelspec")
                .and_then(Value::as_object)
                .and_then(|ks| ks.get("language"))
                .and_then(Value::as_str)
        })
        .map(str::to_owned);

    let raw_cells = root_obj
        .remove("cells")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();

    let mut used_ids = HashSet::new();
    let mut cells = Vec::with_capacity(raw_cells.len());
    for (idx, cell_val) in raw_cells.into_iter().enumerate() {
        let cell = parse_cell(idx, cell_val, &mut used_ids)?;
        cells.push(cell);
    }

    let extra = map_to_btreemap(root_obj);

    Ok(NotebookDocument {
        path: path.to_owned(),
        nbformat,
        nbformat_minor,
        revision,
        cells,
        metadata: metadata_map,
        extra,
        kernelspec_name,
        language,
    })
}

/// Serializes a [`NotebookDocument`] back to canonical, pretty-printed nbformat v4 JSON,
/// preserving unknown metadata, attachments, and top-level/cell-level extra fields.
pub fn serialize_notebook_pretty(doc: &NotebookDocument) -> DcResult<String> {
    let mut root = Map::new();

    let cells_json: Vec<Value> = doc.cells.iter().map(serialize_cell).collect();
    root.insert("cells".to_owned(), Value::Array(cells_json));
    root.insert("metadata".to_owned(), btreemap_to_value(&doc.metadata));
    root.insert("nbformat".to_owned(), Value::from(doc.nbformat.max(4)));
    root.insert(
        "nbformat_minor".to_owned(),
        Value::from(doc.nbformat_minor.max(5)),
    );

    for (k, v) in &doc.extra {
        if !root.contains_key(k) {
            root.insert(k.clone(), v.clone());
        }
    }

    let mut json = serde_json::to_string_pretty(&Value::Object(root)).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize notebook JSON: {err}"),
        )
    })?;
    json.push('\n');
    Ok(json)
}

/// Atomically writes `doc` to `path`, enforcing optional optimistic revision checks.
pub fn save_notebook_file(
    path: &Path,
    doc: &NotebookDocument,
    expected_revision: Option<&str>,
) -> DcResult<NotebookSaveResult> {
    if let Some(expected) = expected_revision.map(str::trim).filter(|s| !s.is_empty())
        && path.is_file()
    {
        let current_bytes = fs::read(path).map_err(|err| DcError::from_io(err, path))?;
        let current_rev = compute_notebook_revision(&current_bytes);
        if current_rev != expected {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "Notebook file changed on disk since it was loaded; reload or overwrite explicitly",
                path,
            ));
        }
    }

    let serialized = serialize_notebook_pretty(doc)?;
    let bytes = serialized.as_bytes();
    if bytes.len() as u64 > MAX_NOTEBOOK_BYTES {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "Serialized notebook exceeds maximum supported size of 32 MiB",
            path,
        ));
    }

    atomic_write_bytes(path, bytes)?;
    let revision = compute_notebook_revision(bytes);
    Ok(NotebookSaveResult {
        path: path.to_string_lossy().into_owned(),
        revision,
        bytes_written: bytes.len() as u64,
    })
}

fn parse_cell(idx: usize, value: Value, used_ids: &mut HashSet<String>) -> DcResult<NotebookCell> {
    let Some(mut obj) = value.as_object().cloned() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Notebook cell at index {idx} must be a JSON object"),
        ));
    };

    let cell_type = match obj
        .remove("cell_type")
        .and_then(|v| v.as_str().map(str::to_owned))
        .as_deref()
    {
        Some("code") => NotebookCellType::Code,
        Some("markdown") => NotebookCellType::Markdown,
        Some("raw") => NotebookCellType::Raw,
        Some(other) => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported notebook cell_type '{other}' at index {idx}"),
            ));
        }
        None => NotebookCellType::Code,
    };

    let raw_id = obj
        .remove("id")
        .and_then(|v| v.as_str().map(str::trim).map(str::to_owned))
        .filter(|s| !s.is_empty());

    let id = match raw_id {
        Some(candidate) if used_ids.insert(candidate.clone()) => candidate,
        _ => {
            let mut n = idx + 1;
            loop {
                let candidate = format!("cell-{n}");
                if used_ids.insert(candidate.clone()) {
                    break candidate;
                }
                n += 1;
            }
        }
    };

    let source = obj
        .remove("source")
        .map(parse_multiline_string)
        .unwrap_or_default();

    let execution_count = obj
        .remove("execution_count")
        .and_then(|v| v.as_u64())
        .map(|n| n as u32);

    let outputs = obj
        .remove("outputs")
        .and_then(|v| v.as_array().cloned())
        .map(|arr| arr.into_iter().filter_map(parse_output).collect())
        .unwrap_or_default();

    let metadata = obj
        .remove("metadata")
        .and_then(|v| v.as_object().cloned())
        .map(map_to_btreemap)
        .unwrap_or_default();

    let attachments = obj
        .remove("attachments")
        .and_then(|v| v.as_object().cloned())
        .map(map_to_btreemap);

    let extra = map_to_btreemap(obj);

    Ok(NotebookCell {
        id,
        cell_type,
        source,
        execution_count,
        outputs,
        metadata,
        attachments,
        extra,
    })
}

fn parse_output(value: Value) -> Option<NotebookOutput> {
    let obj = value.as_object()?;
    let output_type = obj.get("output_type")?.as_str()?;
    match output_type {
        "stream" => Some(NotebookOutput {
            kind: NotebookOutputKind::Stream,
            name: obj
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| Some("stdout".to_owned())),
            text: Some(
                obj.get("text")
                    .cloned()
                    .map(parse_multiline_string)
                    .unwrap_or_default(),
            ),
            data: BTreeMap::new(),
            metadata: BTreeMap::new(),
            execution_count: None,
            ename: None,
            evalue: None,
            traceback: Vec::new(),
        }),
        "execute_result" | "display_data" => {
            let kind = if output_type == "execute_result" {
                NotebookOutputKind::ExecuteResult
            } else {
                NotebookOutputKind::DisplayData
            };
            let data = obj
                .get("data")
                .and_then(Value::as_object)
                .map(normalize_mime_bundle)
                .unwrap_or_default();
            let metadata = obj
                .get("metadata")
                .and_then(Value::as_object)
                .cloned()
                .map(map_to_btreemap)
                .unwrap_or_default();
            let execution_count = obj
                .get("execution_count")
                .and_then(Value::as_u64)
                .map(|n| n as u32);
            Some(NotebookOutput {
                kind,
                name: None,
                text: None,
                data,
                metadata,
                execution_count,
                ename: None,
                evalue: None,
                traceback: Vec::new(),
            })
        }
        "error" => {
            let ename = obj
                .get("ename")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| Some("Error".to_owned()));
            let evalue = obj
                .get("evalue")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| Some(String::new()));
            let traceback = obj
                .get("traceback")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            Some(NotebookOutput {
                kind: NotebookOutputKind::Error,
                name: None,
                text: None,
                data: BTreeMap::new(),
                metadata: BTreeMap::new(),
                execution_count: None,
                ename,
                evalue,
                traceback,
            })
        }
        _ => None,
    }
}

fn serialize_cell(cell: &NotebookCell) -> Value {
    let mut obj = Map::new();
    let kind_str = match cell.cell_type {
        NotebookCellType::Code => "code",
        NotebookCellType::Markdown => "markdown",
        NotebookCellType::Raw => "raw",
    };
    obj.insert("cell_type".to_owned(), Value::String(kind_str.to_owned()));
    obj.insert("id".to_owned(), Value::String(cell.id.clone()));
    obj.insert("metadata".to_owned(), btreemap_to_value(&cell.metadata));

    if cell.cell_type == NotebookCellType::Code {
        let count_val = cell.execution_count.map_or(Value::Null, Value::from);
        obj.insert("execution_count".to_owned(), count_val);
        let outputs_json: Vec<Value> = cell.outputs.iter().map(serialize_output).collect();
        obj.insert("outputs".to_owned(), Value::Array(outputs_json));
    }

    if let Some(ref attachments) = cell.attachments {
        obj.insert("attachments".to_owned(), btreemap_to_value(attachments));
    }

    obj.insert("source".to_owned(), split_multiline_json(&cell.source));

    for (k, v) in &cell.extra {
        if !obj.contains_key(k) {
            obj.insert(k.clone(), v.clone());
        }
    }

    Value::Object(obj)
}

fn serialize_output(output: &NotebookOutput) -> Value {
    let mut obj = Map::new();
    match output.kind {
        NotebookOutputKind::Stream => {
            obj.insert("output_type".to_owned(), Value::String("stream".to_owned()));
            obj.insert(
                "name".to_owned(),
                Value::String(output.name.clone().unwrap_or_else(|| "stdout".to_owned())),
            );
            obj.insert(
                "text".to_owned(),
                split_multiline_json(output.text.as_deref().unwrap_or("")),
            );
        }
        NotebookOutputKind::ExecuteResult | NotebookOutputKind::DisplayData => {
            let ty = if output.kind == NotebookOutputKind::ExecuteResult {
                "execute_result"
            } else {
                "display_data"
            };
            obj.insert("output_type".to_owned(), Value::String(ty.to_owned()));
            if output.kind == NotebookOutputKind::ExecuteResult {
                obj.insert(
                    "execution_count".to_owned(),
                    output.execution_count.map_or(Value::Null, Value::from),
                );
            }
            let mut data_map = Map::new();
            for (mime, val) in &output.data {
                if mime.starts_with("text/") || mime == "image/svg+xml" {
                    if let Some(s) = val.as_str() {
                        data_map.insert(mime.clone(), split_multiline_json(s));
                    } else {
                        data_map.insert(mime.clone(), val.clone());
                    }
                } else {
                    data_map.insert(mime.clone(), val.clone());
                }
            }
            obj.insert("data".to_owned(), Value::Object(data_map));
            obj.insert("metadata".to_owned(), btreemap_to_value(&output.metadata));
        }
        NotebookOutputKind::Error => {
            obj.insert("output_type".to_owned(), Value::String("error".to_owned()));
            obj.insert(
                "ename".to_owned(),
                Value::String(output.ename.clone().unwrap_or_else(|| "Error".to_owned())),
            );
            obj.insert(
                "evalue".to_owned(),
                Value::String(output.evalue.clone().unwrap_or_default()),
            );
            obj.insert(
                "traceback".to_owned(),
                Value::Array(
                    output
                        .traceback
                        .iter()
                        .map(|line| Value::String(line.clone()))
                        .collect(),
                ),
            );
        }
    }
    Value::Object(obj)
}

pub(crate) fn parse_multiline_string(value: Value) -> String {
    match value {
        Value::String(s) => s,
        Value::Array(lines) => {
            let mut joined = String::new();
            for item in lines {
                if let Some(s) = item.as_str() {
                    joined.push_str(s);
                }
            }
            joined
        }
        _ => String::new(),
    }
}

pub(crate) fn normalize_mime_bundle(obj: &Map<String, Value>) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for (mime, val) in obj {
        if mime.starts_with("text/") || mime == "image/svg+xml" {
            let normalized = match val {
                Value::Array(_) => Value::String(parse_multiline_string(val.clone())),
                other => other.clone(),
            };
            out.insert(mime.clone(), normalized);
        } else {
            out.insert(mime.clone(), val.clone());
        }
    }
    out
}

fn split_multiline_json(text: &str) -> Value {
    if text.is_empty() {
        return Value::Array(Vec::new());
    }
    let lines: Vec<Value> = text
        .split_inclusive('\n')
        .map(|s| Value::String(s.to_owned()))
        .collect();
    Value::Array(lines)
}

fn map_to_btreemap(map: Map<String, Value>) -> BTreeMap<String, Value> {
    map.into_iter().collect()
}

fn btreemap_to_value(map: &BTreeMap<String, Value>) -> Value {
    let mut obj = Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k.clone(), v.clone());
    }
    Value::Object(obj)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn lossless_roundtrip_preserves_unknown_metadata_and_multiline_source() {
        let raw = serde_json::to_string_pretty(&json!({
            "cells": [
                {
                    "cell_type": "markdown",
                    "id": "md-intro",
                    "metadata": { "custom_tag": "keep-me" },
                    "source": ["# Title\n", "Body line"]
                },
                {
                    "cell_type": "code",
                    "id": "code-1",
                    "execution_count": 3,
                    "metadata": { "collapsed": false },
                    "extra_cell_field": { "nested": 42 },
                    "outputs": [
                        {
                            "output_type": "stream",
                            "name": "stdout",
                            "text": ["hello\n", "world\n"]
                        },
                        {
                            "output_type": "execute_result",
                            "execution_count": 3,
                            "data": {
                                "text/plain": ["42"],
                                "application/json": { "answer": 42 }
                            },
                            "metadata": { "custom": true }
                        }
                    ],
                    "source": ["x = 40 + 2\n", "print('hello')\n", "x"]
                }
            ],
            "metadata": {
                "kernelspec": {
                    "display_name": "Python 3",
                    "language": "python",
                    "name": "python3"
                },
                "language_info": { "name": "python", "version": "3.12" },
                "custom_notebook_meta": [1, 2, 3]
            },
            "custom_root_extension": "preserved",
            "nbformat": 4,
            "nbformat_minor": 5
        }))
        .expect("json");

        let parsed = parse_notebook_str("demo.ipynb", &raw).expect("parse");
        assert_eq!(parsed.cells.len(), 2);
        assert_eq!(parsed.kernelspec_name.as_deref(), Some("python3"));
        assert_eq!(parsed.language.as_deref(), Some("python"));
        assert_eq!(parsed.cells[0].id, "md-intro");
        assert_eq!(parsed.cells[0].source, "# Title\nBody line");
        assert_eq!(parsed.cells[1].execution_count, Some(3));
        assert_eq!(parsed.cells[1].outputs.len(), 2);
        assert_eq!(
            parsed.cells[1].extra.get("extra_cell_field"),
            Some(&json!({ "nested": 42 }))
        );
        assert_eq!(
            parsed.extra.get("custom_root_extension"),
            Some(&json!("preserved"))
        );

        let serialized = serialize_notebook_pretty(&parsed).expect("serialize");
        let reparsed = parse_notebook_str("demo.ipynb", &serialized).expect("reparse");
        assert_eq!(reparsed.cells, parsed.cells);
        assert_eq!(reparsed.metadata, parsed.metadata);
        assert_eq!(reparsed.extra, parsed.extra);
    }

    #[test]
    fn save_notebook_file_detects_revision_conflict_and_writes_atomically() {
        let dir = TempDir::new().expect("tmp");
        let path = dir.path().join("analysis.ipynb");
        let initial = r#"{"cells":[],"metadata":{},"nbformat":4,"nbformat_minor":5}"#;
        fs::write(&path, initial).expect("write");

        let mut doc = load_notebook_file(&path).expect("load");
        let orig_rev = doc.revision.clone();
        doc.cells.push(NotebookCell {
            id: "c1".to_owned(),
            cell_type: NotebookCellType::Code,
            source: "1 + 1".to_owned(),
            execution_count: None,
            outputs: Vec::new(),
            metadata: BTreeMap::new(),
            attachments: None,
            extra: BTreeMap::new(),
        });

        let saved = save_notebook_file(&path, &doc, Some(&orig_rev)).expect("save");
        assert_ne!(saved.revision, orig_rev);
        assert!(saved.bytes_written > 0);

        // Stale expected_revision must fail with InvalidInput conflict error.
        let err = save_notebook_file(&path, &doc, Some(&orig_rev))
            .expect_err("stale revision must conflict");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert!(err.message.contains("changed on disk"));
    }

    #[test]
    fn rejects_unsupported_nbformat_and_malformed_json() {
        let err_bad = parse_notebook_str("bad.ipynb", "{not json").expect_err("bad json");
        assert_eq!(err_bad.code, DcErrorCode::InvalidInput);

        let err_v3 = parse_notebook_str(
            "v3.ipynb",
            r#"{"cells":[],"metadata":{},"nbformat":3,"nbformat_minor":0}"#,
        )
        .expect_err("nbformat v3");
        assert_eq!(err_v3.code, DcErrorCode::InvalidInput);
    }
}
