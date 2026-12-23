use super::{CdpSessionState, normalize_cdp_timestamp_ms};
use crate::models::{NetworkRequestEntry, NetworkTiming};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::BTreeMap;

impl CdpSessionState {
    pub(super) fn handle_network_request_will_be_sent(&mut self, params: &Value) -> DcResult<()> {
        let request_id = params
            .get("requestId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Network.requestWillBeSent missing requestId",
                )
            })?
            .to_owned();
        let req = params.get("request").unwrap_or(&Value::Null);
        let method = req
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_ascii_uppercase();
        let url = req
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let request_headers = extract_headers_map(req.get("headers"));
        let request_body = req
            .get("postData")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let resource_type = params
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("Other")
            .to_owned();
        let start_timestamp_ms = normalize_cdp_timestamp_ms(
            params
                .get("timestamp")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        );

        let entry = NetworkRequestEntry {
            request_id: request_id.clone(),
            method,
            url,
            status: 0,
            status_text: String::new(),
            mime_type: String::new(),
            resource_type,
            size_bytes: 0,
            duration_ms: 0.0,
            request_headers,
            response_headers: BTreeMap::new(),
            request_body,
            response_body: None,
            timing: NetworkTiming::default(),
            start_timestamp_ms,
            completed: false,
        };

        if let Some(&idx) = self.network_index.get(&request_id) {
            if let Some(existing) = self.network_requests.get_mut(idx) {
                *existing = entry;
            }
        } else {
            let idx = self.network_requests.len();
            self.network_requests.push(entry);
            self.network_index.insert(request_id, idx);
        }
        Ok(())
    }

    pub(super) fn handle_network_response_received(&mut self, params: &Value) -> DcResult<()> {
        let request_id = params
            .get("requestId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Network.responseReceived missing requestId",
                )
            })?;
        let resp = params.get("response").unwrap_or(&Value::Null);
        let status = resp.get("status").and_then(Value::as_u64).unwrap_or(0) as u16;
        let status_text = resp
            .get("statusText")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mime_type = resp
            .get("mimeType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let response_headers = extract_headers_map(resp.get("headers"));
        let encoded_len = resp
            .get("encodedDataLength")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let resp_ts_ms = normalize_cdp_timestamp_ms(
            params
                .get("timestamp")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        );
        let parsed_timing = parse_cdp_timing(resp.get("timing"));

        let idx = if let Some(&idx) = self.network_index.get(request_id) {
            idx
        } else {
            let url = resp
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let resource_type = params
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("Other")
                .to_owned();
            let new_idx = self.network_requests.len();
            self.network_requests.push(NetworkRequestEntry {
                request_id: request_id.to_owned(),
                method: "GET".to_owned(),
                url,
                status: 0,
                status_text: String::new(),
                mime_type: String::new(),
                resource_type,
                size_bytes: 0,
                duration_ms: 0.0,
                request_headers: BTreeMap::new(),
                response_headers: BTreeMap::new(),
                request_body: None,
                response_body: None,
                timing: NetworkTiming::default(),
                start_timestamp_ms: resp_ts_ms,
                completed: false,
            });
            self.network_index.insert(request_id.to_owned(), new_idx);
            new_idx
        };

        if let Some(entry) = self.network_requests.get_mut(idx) {
            entry.status = status;
            entry.status_text = status_text;
            entry.mime_type = mime_type;
            entry.response_headers = response_headers;
            if encoded_len > 0 {
                entry.size_bytes = encoded_len;
            }
            if let Some(timing) = parsed_timing {
                entry.timing = timing;
                if entry.timing.total_ms > 0.0 {
                    entry.duration_ms = entry.timing.total_ms;
                }
            }
            if resp_ts_ms > entry.start_timestamp_ms {
                let elapsed = resp_ts_ms - entry.start_timestamp_ms;
                if elapsed > entry.duration_ms {
                    entry.duration_ms = elapsed;
                    entry.timing.total_ms = elapsed;
                }
            }
        }
        Ok(())
    }

    pub(super) fn handle_network_loading_finished(&mut self, params: &Value) -> DcResult<()> {
        let Some(request_id) = params.get("requestId").and_then(Value::as_str) else {
            return Ok(());
        };
        let Some(&idx) = self.network_index.get(request_id) else {
            return Ok(());
        };
        if let Some(entry) = self.network_requests.get_mut(idx) {
            if let Some(len) = params.get("encodedDataLength").and_then(Value::as_u64) {
                entry.size_bytes = len;
            }
            if let Some(ts) = params.get("timestamp").and_then(Value::as_f64) {
                let end_ms = normalize_cdp_timestamp_ms(ts);
                if end_ms >= entry.start_timestamp_ms {
                    let total_ms = end_ms - entry.start_timestamp_ms;
                    if total_ms > entry.duration_ms {
                        let extra_download = (total_ms - entry.duration_ms).max(0.0);
                        entry.timing.download_ms += extra_download;
                        entry.duration_ms = total_ms;
                        entry.timing.total_ms = total_ms;
                    }
                }
            }
            entry.completed = true;
        }
        Ok(())
    }

    pub(super) fn handle_network_loading_failed(&mut self, params: &Value) -> DcResult<()> {
        let Some(request_id) = params.get("requestId").and_then(Value::as_str) else {
            return Ok(());
        };
        let Some(&idx) = self.network_index.get(request_id) else {
            return Ok(());
        };
        if let Some(entry) = self.network_requests.get_mut(idx) {
            let error_text = params
                .get("errorText")
                .and_then(Value::as_str)
                .unwrap_or("net::ERR_FAILED");
            entry.status_text = error_text.to_owned();
            entry.completed = true;
        }
        Ok(())
    }

    pub(super) fn handle_network_response_body(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let request_id = command_params
            .and_then(|p| p.get("requestId"))
            .and_then(Value::as_str)
            .or_else(|| result.get("requestId").and_then(Value::as_str));
        let Some(request_id) = request_id else {
            return Ok(());
        };
        let Some(&idx) = self.network_index.get(request_id) else {
            return Ok(());
        };
        if let Some(body) = result.get("body").and_then(Value::as_str)
            && let Some(entry) = self.network_requests.get_mut(idx)
        {
            entry.response_body = Some(body.to_owned());
            if entry.size_bytes == 0 {
                entry.size_bytes = body.len() as u64;
            }
        }
        Ok(())
    }
}

fn extract_headers_map(val: Option<&Value>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(obj) = val.and_then(Value::as_object) else {
        return map;
    };
    for (k, v) in obj {
        let rendered = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        map.insert(k.clone(), rendered);
    }
    map
}

fn parse_cdp_timing(val: Option<&Value>) -> Option<NetworkTiming> {
    let obj = val?.as_object()?;
    let get = |key: &str| obj.get(key).and_then(Value::as_f64).unwrap_or(-1.0);
    let span = |start: f64, end: f64| {
        if start >= 0.0 && end >= start {
            end - start
        } else {
            0.0
        }
    };

    let dns_ms = span(get("dnsStart"), get("dnsEnd"));
    let connect_ms = span(get("connectStart"), get("connectEnd"));
    let tls_ms = span(get("sslStart"), get("sslEnd"));
    let send_end = get("sendEnd").max(0.0);
    let recv_headers = get("receiveHeadersEnd").max(0.0);
    let wait_ms = if recv_headers >= send_end {
        recv_headers - send_end
    } else {
        0.0
    };
    let total_ms = recv_headers.max(dns_ms + connect_ms + wait_ms);

    Some(NetworkTiming {
        dns_ms,
        connect_ms,
        tls_ms,
        wait_ms,
        download_ms: 0.0,
        total_ms,
    })
}
