//! The requests a website or SaaS makes while it loads, as a standard HAR 1.2 that keeps the API's
//! structure and none of its values: what RevIn's `reverse-api` (or any HAR tool) turns into
//! endpoints, schemas and an OpenAPI description.
//!
//! Data minimisation: header values (all but the format ones) become `<redacted>`, cookies are
//! never kept, query values become `<redacted>`, and JSON bodies become their skeleton (each value
//! replaced by a placeholder of its kind: `<string>`, `<email>`, `<uuid>`, `<date-time>`, 0,
//! false). Other bodies are dropped. Pictures, styles, scripts, fonts and documents are not API
//! and are left out.

use craft_anything_engines::cdp::CdpEvent;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::LazyLock;

/// Most API responses whose bodies are read while a page loads.
pub const MAX_BODIES: usize = 60;
/// Largest body read (bytes); bigger ones keep their headers only.
pub const MAX_BODY_BYTES: usize = 2 << 20;

/// Header values that describe the format, never the person: kept as they are.
const KEEP_VALUES: [&str; 5] = ["content-type", "accept", "content-encoding", "x-requested-with", "apollographql-client-name"];
const API_MIME: [&str; 9] = ["json", "xml", "graphql", "protobuf", "grpc", "event-stream", "x-www-form-urlencoded", "msgpack", "multipart/form-data"];

static FORMATS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("uuid", r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"),
        ("date-time", r"^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?$"),
        ("date", r"^\d{4}-\d{2}-\d{2}$"),
        ("email", r"^[^@\s]+@[^@\s]+\.[A-Za-z]{2,}$"),
        ("uri", r"^https?://"),
    ]
    .into_iter()
    .filter_map(|(k, p)| Regex::new(p).ok().map(|r| (k, r)))
    .collect()
});

/// An object key that holds a value (an address with ids in it, an id, an email) keeps only its
/// shape: keys of maps keyed by records or addresses are data too.
fn redact_key(k: &str) -> String {
    if k.contains('/') {
        let (path, _) = k.split_once('?').unwrap_or((k, ""));
        let path = path.split_once("://").map_or(path.to_string(), |(scheme, rest)| {
            let (host, p) = rest.split_once('/').unwrap_or((rest, ""));
            format!("{scheme}://{host}/{p}")
        });
        return template_path(&path);
    }
    if is_value_segment(k, "") { "{id}".into() } else { k.to_string() }
}

/// The same JSON with every value replaced by a placeholder of its kind.
pub fn skeleton(v: &Value) -> Value {
    fn go(v: &Value, depth: u32) -> Value {
        if depth > 12 {
            return Value::Null;
        }
        match v {
            Value::Bool(_) => json!(false),
            Value::Number(n) => {
                if n.is_f64() {
                    json!(0.5)
                } else {
                    json!(0)
                }
            }
            Value::String(s) => {
                let kind = if s.len() <= 256 { FORMATS.iter().find(|(_, r)| r.is_match(s)).map(|(k, _)| *k) } else { None };
                json!(format!("<{}>", kind.unwrap_or("string")))
            }
            Value::Array(a) => Value::Array(a.first().map(|x| go(x, depth + 1)).into_iter().collect()),
            Value::Object(o) => Value::Object(o.iter().take(200).map(|(k, x)| (redact_key(k), go(x, depth + 1))).collect::<Map<_, _>>()),
            Value::Null => Value::Null,
        }
    }
    go(v, 0)
}

/// The address without its query values, user or fragment.
pub fn redact_url(url: &str) -> String {
    let no_fragment = url.split('#').next().unwrap_or_default();
    let (base, query) = no_fragment.split_once('?').map_or((no_fragment, None), |(b, q)| (b, Some(q)));
    let base = match base.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            // ids, account ids, tokens and emails in the path are values too
            let path = template_path(path);
            if rest.contains('/') { format!("{scheme}://{host}/{path}") } else { format!("{scheme}://{host}") }
        }
        None => base.to_string(),
    };
    match query.filter(|q| !q.is_empty()) {
        Some(q) => {
            // a GraphQL GET keeps its operation's name (it names the app's code, not the person)
            let names: Vec<String> = q
                .split('&')
                .filter(|p| !p.is_empty())
                .map(|p| {
                    let (k, v) = p.split_once('=').unwrap_or((p, ""));
                    if GQL_KEYS.contains(&k) && IDENT.as_ref().is_some_and(|r| r.is_match(v)) { format!("{k}={v}") } else { format!("{k}=%3Credacted%3E") }
                })
                .collect();
            format!("{base}?{}", names.join("&"))
        }
        None => base,
    }
}

/// HAR headers from a CDP header map: names kept, values redacted but the format ones; a cookie
/// header keeps only its name (so a cookie session is still seen); `Authorization` keeps its scheme.
pub fn redact_headers(headers: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = headers
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(n, _)| !n.eq_ignore_ascii_case("set-cookie"))
        .map(|(n, v)| {
            let v = v.as_str().unwrap_or_default();
            let lower = n.to_ascii_lowercase();
            let value = if KEEP_VALUES.contains(&lower.as_str()) {
                v.to_string()
            } else if lower == "authorization" {
                v.trim().split_once(' ').map_or_else(|| "<redacted>".to_string(), |(scheme, _)| format!("{scheme} <redacted>"))
            } else {
                "<redacted>".to_string()
            };
            json!({"name": n, "value": value})
        })
        .collect();
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    out
}

static GQL_OP: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^\s*(query|mutation|subscription)\b\s*([A-Za-z_][A-Za-z0-9_]*)?").ok());
/// Query keys that carry a GraphQL operation's name (`operationName`; Atlassian and others use `operation`).
const GQL_KEYS: [&str; 3] = ["operationName", "operation", "opName"];
static IDENT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_.:-]{0,99}$").ok());

/// A GraphQL operation's name (from `operationName`, or the query's own `query Name`), which
/// names the app's code, not the person: kept so operations sent to one address stay apart.
fn graphql_skeleton(original: &Value, skel: &mut Value) {
    let (Some(o), Some(s)) = (original.as_object(), skel.as_object_mut()) else { return };
    let Some(q) = o.get("query").and_then(Value::as_str).or(o.get("operationName").and_then(Value::as_str).map(|_| "")) else { return };
    let parsed = GQL_OP.as_ref().and_then(|r| r.captures(q));
    let kind = parsed.as_ref().and_then(|c| c.get(1)).map_or("query", |m| m.as_str());
    let name = o
        .get("operationName")
        .and_then(Value::as_str)
        .filter(|n| IDENT.as_ref().is_some_and(|r| r.is_match(n)))
        .or_else(|| parsed.as_ref().and_then(|c| c.get(2)).map(|m| m.as_str()));
    if let Some(n) = name {
        s.insert("operationName".into(), json!(n));
    }
    if o.contains_key("query") {
        s.insert("query".into(), json!(name.map_or_else(|| kind.to_string(), |n| format!("{kind} {n}"))));
    }
}

/// The skeleton of a JSON body, GraphQL operation names kept (one operation, or a batch).
fn body_skeleton(v: &Value) -> Value {
    let mut skel = skeleton(v);
    match (v, &mut skel) {
        (Value::Array(items), Value::Array(out)) if items.iter().any(|i| i.get("query").is_some() || i.get("operationName").is_some()) => {
            *out = items
                .iter()
                .take(50)
                .map(|i| {
                    let mut s = skeleton(i);
                    graphql_skeleton(i, &mut s);
                    s
                })
                .collect();
        }
        _ => graphql_skeleton(v, &mut skel),
    }
    skel
}

/// A body's redacted text: the skeleton of JSON (GraphQL operation names kept), form field
/// names, nothing for anything else.
pub fn redact_body(text: &str, mime: &str) -> Option<String> {
    let t = text.trim();
    if (mime.contains("json") || t.starts_with('{') || t.starts_with('['))
        && let Ok(v) = serde_json::from_str::<Value>(t)
    {
        return serde_json::to_string(&body_skeleton(&v)).ok();
    }
    if mime.contains("x-www-form-urlencoded") {
        let names: Vec<String> =
            t.split('&').filter(|p| !p.is_empty()).map(|p| format!("{}=%3Credacted%3E", p.split('=').next().unwrap_or_default())).collect();
        return Some(names.join("&"));
    }
    None
}

/// The resource is API traffic (not a picture, style, script, font or the page itself).
pub fn is_api(resource_type: &str, mime: &str, method: &str, url: &str) -> bool {
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("ws")) {
        return false;
    }
    match resource_type {
        "XHR" | "Fetch" | "EventSource" | "WebSocket" | "Ping" => return true,
        "Document" | "Stylesheet" | "Image" | "Media" | "Font" | "Script" | "TextTrack" | "Manifest" => return false,
        _ => {}
    }
    let mime = mime.to_ascii_lowercase();
    API_MIME.iter().any(|m| mime.contains(m)) || method != "GET"
}

#[derive(Default)]
struct Exchange {
    url: String,
    method: String,
    resource: String,
    req_headers: Value,
    post: Option<String>,
    has_post: bool,
    status: u64,
    status_text: String,
    res_headers: Value,
    mime: String,
    started: f64,
    done: bool,
    frames: Vec<Value>,
}

fn exchanges(events: &[CdpEvent]) -> (Vec<String>, HashMap<String, Exchange>) {
    let mut order = Vec::new();
    let mut by_id: HashMap<String, Exchange> = HashMap::new();
    let s = |v: &Value, p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default().to_string();
    for e in events {
        let p = &e.params;
        let id = s(p, "/requestId");
        match e.method.as_str() {
            "Network.requestWillBeSent" => {
                if !by_id.contains_key(&id) {
                    order.push(id.clone());
                }
                let x = by_id.entry(id).or_default();
                x.url = s(p, "/request/url");
                x.method = s(p, "/request/method");
                x.resource = s(p, "/type");
                x.req_headers = p.pointer("/request/headers").cloned().unwrap_or(Value::Null);
                x.post = p.pointer("/request/postData").and_then(Value::as_str).map(String::from);
                x.has_post = p.pointer("/request/hasPostData").and_then(Value::as_bool).unwrap_or(false);
                x.started = p.get("wallTime").and_then(Value::as_f64).unwrap_or(0.0);
            }
            "Network.requestWillBeSentExtraInfo" => {
                // the headers the browser really sent (cookies among them): names only are kept
                if let (Some(x), Some(h)) = (by_id.get_mut(&id), p.get("headers").and_then(Value::as_object)) {
                    let mut merged = x.req_headers.as_object().cloned().unwrap_or_default();
                    for (k, v) in h {
                        if !merged.keys().any(|m| m.eq_ignore_ascii_case(k)) {
                            merged.insert(k.clone(), v.clone());
                        }
                    }
                    x.req_headers = Value::Object(merged);
                }
            }
            "Network.responseReceived" => {
                if let Some(x) = by_id.get_mut(&id) {
                    x.status = p.pointer("/response/status").and_then(Value::as_u64).unwrap_or(0);
                    x.status_text = s(p, "/response/statusText");
                    x.res_headers = p.pointer("/response/headers").cloned().unwrap_or(Value::Null);
                    x.mime = s(p, "/response/mimeType");
                    if x.resource.is_empty() {
                        x.resource = s(p, "/type");
                    }
                }
            }
            "Network.loadingFinished" => {
                if let Some(x) = by_id.get_mut(&id) {
                    x.done = true;
                }
            }
            "Network.webSocketCreated" => {
                order.push(id.clone());
                by_id.insert(id, Exchange { url: s(p, "/url"), method: "GET".into(), resource: "WebSocket".into(), ..Exchange::default() });
            }
            "Network.webSocketFrameSent" | "Network.webSocketFrameReceived" => {
                if let Some(x) = by_id.get_mut(&id)
                    && x.frames.len() < 200
                {
                    let data = s(p, "/response/payloadData");
                    x.frames.push(json!({
                        "type": if e.method.ends_with("Sent") { "send" } else { "receive" },
                        "time": p.get("timestamp"),
                        "opcode": p.pointer("/response/opcode"),
                        "data": redact_body(&data, "application/json").unwrap_or_else(|| "<redacted>".into()),
                    }));
                }
            }
            _ => {}
        }
    }
    (order, by_id)
}

/// Most scripts kept from one page, and their most bytes in all.
pub const MAX_SCRIPTS: usize = 200;
pub const MAX_SCRIPT_BYTES: usize = 120 << 20;

/// The page's own JavaScript files (request id, address): their code says what the site can call,
/// beyond what it did call while captured.
pub fn scripts(events: &[CdpEvent]) -> Vec<(String, String)> {
    let (order, by_id) = exchanges(events);
    order
        .into_iter()
        .filter_map(|id| {
            let x = by_id.get(&id)?;
            (x.resource == "Script" && x.done && x.url.starts_with("http")).then(|| (id.clone(), x.url.clone()))
        })
        .take(MAX_SCRIPTS)
        .collect()
}

/// Request ids of the API responses whose bodies are worth reading (finished, at most [`MAX_BODIES`]),
/// and those whose request body the browser didn't include in its event.
pub fn wanted(events: &[CdpEvent]) -> (Vec<String>, Vec<String>) {
    let (order, by_id) = exchanges(events);
    let api: Vec<&String> = order.iter().filter(|id| by_id.get(*id).is_some_and(|x| is_api(&x.resource, &x.mime, &x.method, &x.url))).collect();
    let bodies =
        api.iter().filter(|id| by_id.get(**id).is_some_and(|x| x.done && x.resource != "WebSocket")).take(MAX_BODIES).map(|id| (*id).clone()).collect();
    let posts = api.iter().filter(|id| by_id.get(**id).is_some_and(|x| x.has_post && x.post.is_none())).take(MAX_BODIES).map(|id| (*id).clone()).collect();
    (bodies, posts)
}

/// The redacted HAR entries of the API requests among `events`. `bodies` and `posts` hold the
/// response and request bodies read from the browser by request id (raw: redacted here).
pub fn entries(events: &[CdpEvent], bodies: &HashMap<String, String>, posts: &HashMap<String, String>) -> Vec<Value> {
    let (order, by_id) = exchanges(events);
    let mut out = Vec::new();
    for id in order {
        let Some(x) = by_id.get(&id) else { continue };
        if !is_api(&x.resource, &x.mime, &x.method, &x.url) {
            continue;
        }
        let url = redact_url(&x.url);
        let query: Vec<Value> = url
            .split_once('?')
            .map(|(_, q)| q.split('&').map(|p| json!({"name": p.split('=').next().unwrap_or_default(), "value": "<redacted>"})).collect())
            .unwrap_or_default();
        let req_mime = x
            .req_headers
            .as_object()
            .and_then(|h| h.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")))
            .and_then(|(_, v)| v.as_str())
            .unwrap_or_default()
            .to_string();
        let mut request = json!({"method": x.method, "url": url, "httpVersion": "HTTP/1.1", "cookies": [],
            "headers": redact_headers(&x.req_headers), "queryString": query, "headersSize": -1, "bodySize": -1});
        if let Some(text) = x.post.as_deref().or_else(|| posts.get(&id).map(String::as_str)) {
            request["postData"] = json!({"mimeType": req_mime, "text": redact_body(text, &req_mime).unwrap_or_default()});
        }
        let mut content = json!({"size": -1, "mimeType": x.mime});
        if let Some(text) = bodies.get(&id).and_then(|b| redact_body(b, &x.mime)) {
            content["text"] = json!(text);
        }
        let started = chrono_like(x.started);
        let mut entry = json!({
            "startedDateTime": started, "time": 0, "_resourceType": x.resource.to_ascii_lowercase(),
            "request": request,
            "response": {"status": x.status, "statusText": x.status_text, "httpVersion": "HTTP/1.1", "cookies": [],
                         "headers": redact_headers(&x.res_headers), "content": content, "redirectURL": "", "headersSize": -1, "bodySize": -1},
            "cache": {}, "timings": {"send": 0, "wait": 0, "receive": 0},
        });
        if !x.frames.is_empty() {
            entry["_webSocketMessages"] = Value::Array(x.frames.clone());
        }
        out.push(entry);
    }
    out
}

/// An ISO-8601 time from the browser's wall time (seconds since 1970), or empty.
fn chrono_like(wall: f64) -> String {
    if wall <= 0.0 {
        return String::new();
    }
    let secs = wall as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

static THIRD_PARTY: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(^|\.)(google-analytics|googletagmanager|doubleclick|googlesyndication|segment|mixpanel|amplitude|sentry|hotjar|datadoghq|newrelic|nr-data|facebook|clarity|intercom|fullstory|heapanalytics|branch|appsflyer|adjust|app-measurement|crashlytics|bugsnag|launchdarkly|optimizely|cloudflareinsights|plausible|posthog|rudderstack|logrocket)\.[a-z.]+$",
    )
    .ok()
});

static HAS_UUID: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}").ok());

/// A path segment that holds a value (a record or account id, a hash, a token, an email, a date)
/// rather than naming a resource. `prev` is the segment before it: a short number after a word
/// that isn't a collection (`/rest/api/3/`, `/v2/`) is a version, not an id.
pub fn is_value_segment(seg: &str, prev: &str) -> bool {
    if seg.is_empty() || seg.starts_with('{') {
        return false;
    }
    let digits = seg.chars().all(|c| c.is_ascii_digit());
    if digits {
        return seg.len() > 2 || prev.ends_with('s') || prev.starts_with('{');
    }
    HAS_UUID.as_ref().is_some_and(|r| r.is_match(seg))
        || FORMATS.iter().any(|(k, r)| matches!(*k, "date" | "email") && r.is_match(seg))
        || (seg.len() >= 16 && seg.chars().all(|c| c.is_ascii_hexdigit()) && seg.chars().any(|c| c.is_ascii_digit()))
        || (seg.len() >= 20
            && seg.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
            && seg.chars().any(|c| c.is_ascii_digit())
            && seg.chars().any(|c| c.is_ascii_alphabetic()))
        || (seg.contains(':') && seg.chars().filter(char::is_ascii_digit).count() >= 6)
}

/// A path with the segments that hold values (numbers, uuids, hashes, long tokens, dates) as
/// `{id}`, so two calls for different records are the same call.
pub fn template_path(path: &str) -> String {
    let segs: Vec<&str> = path.split('/').collect();
    segs.iter().enumerate().map(|(i, seg)| if is_value_segment(seg, if i > 0 { segs[i - 1] } else { "" }) { "{id}" } else { seg }).collect::<Vec<_>>().join("/")
}

/// The API calls in a HAR as `METHOD /path/{id}`: the host left out (a build is served elsewhere)
/// and third-party services (analytics, crash reporting) left out.
pub fn api_calls(har: &Value) -> std::collections::BTreeSet<String> {
    har.pointer("/log/entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let method = e.pointer("/request/method").and_then(Value::as_str)?;
            let url = e.pointer("/request/url").and_then(Value::as_str)?;
            let rest = url.split_once("://").map_or(url, |(_, r)| r);
            let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
            let host = host.split(':').next().unwrap_or_default();
            if THIRD_PARTY.as_ref().is_some_and(|r| r.is_match(host)) {
                return None;
            }
            let clean = path.split(['?', '#']).next().unwrap_or_default();
            let call = format!("{} /{}", method.to_ascii_uppercase(), template_path(clean));
            Some(graphql_operations(e, path).into_iter().map(|op| format!("{call}#{op}")).collect::<Vec<_>>()).filter(|v| !v.is_empty()).or(Some(vec![call]))
        })
        .flatten()
        .collect()
}

/// The GraphQL operation names of one entry (its redacted body or `operationName` in its address).
fn graphql_operations(entry: &Value, path: &str) -> Vec<String> {
    let name = |v: &Value| v.get("operationName").and_then(Value::as_str).filter(|n| !n.starts_with('<')).map(String::from);
    let body = entry.pointer("/request/postData/text").and_then(Value::as_str).and_then(|t| serde_json::from_str::<Value>(t).ok());
    let mut ops: Vec<String> = match &body {
        Some(Value::Array(items)) => items.iter().filter_map(name).collect(),
        Some(v) => name(v).into_iter().collect(),
        None => Vec::new(),
    };
    if ops.is_empty()
        && let Some((_, q)) = path.split_once('?')
    {
        ops.extend(
            q.split('&').filter_map(|p| p.split_once('=')).filter(|(k, v)| GQL_KEYS.contains(k) && !v.starts_with('%')).map(|(_, v)| v.to_string()).take(1),
        );
    }
    ops
}

/// A HAR 1.2 document of `entries`.
pub fn document(entries: Vec<Value>) -> Value {
    json!({"log": {"version": "1.2", "creator": {"name": "Craft Anything (redacted capture)", "version": env!("CARGO_PKG_VERSION")}, "entries": entries}})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(method: &str, params: Value) -> CdpEvent {
        CdpEvent { method: method.into(), params, session_id: None }
    }

    #[test]
    fn calls_compare_by_method_and_path_template() {
        let har = document(vec![
            json!({"request": {"method": "GET", "url": "https://api.x.io/v1/items/42?x=%3Credacted%3E"}}),
            json!({"request": {"method": "get", "url": "https://api.x.io/v1/items/7"}}),
            json!({"request": {"method": "POST", "url": "http://127.0.0.1:8080/v1/orders/3f2a9c1e-0b1d-4c2e-9f3a-1234567890ab/pay"}}),
            json!({"request": {"method": "POST", "url": "https://www.google-analytics.com/g/collect"}}),
        ]);
        let calls: Vec<String> = api_calls(&har).into_iter().collect();
        assert_eq!(calls, vec!["GET /v1/items/{id}".to_string(), "POST /v1/orders/{id}/pay".to_string()]);
        assert_eq!(template_path("users/me/settings"), "users/me/settings");
        assert_eq!(template_path("rest/api/3/myself"), "rest/api/3/myself");
        assert_eq!(template_path("orders/42"), "orders/{id}");
        assert_eq!(template_path("rest/api/3/issue/10001"), "rest/api/3/issue/{id}");
        assert_eq!(
            template_path("tap-delivery/api/v3/personalization/user/557058:56e1547b-7d7f-463d-8d0d-4bc750887929"),
            "tap-delivery/api/v3/personalization/user/{id}"
        );
        assert_eq!(
            redact_url("https://x.atlassian.net/user/557058:56e1547b-7d7f-463d-8d0d-4bc750887929?operation=GetUser&id=7"),
            "https://x.atlassian.net/user/{id}?operation=GetUser&id=%3Credacted%3E"
        );
    }

    #[test]
    fn graphql_operations_keep_their_names_and_nothing_else() {
        let one = redact_body(
            r#"{"operationName":"ListIssues","query":"query ListIssues($k: String) { issues(key: $k) { id summary } }","variables":{"k":"SECRET-1"}}"#,
            "application/json",
        )
        .unwrap();
        let v: Value = serde_json::from_str(&one).unwrap();
        assert_eq!(v, json!({"operationName": "ListIssues", "query": "query ListIssues", "variables": {"k": "<string>"}}));
        let batch = redact_body(r#"[{"query":"mutation Save { save(x: \"SECRET\") }"},{"operationName":"Me","query":"{ me { email } }"}]"#, "application/json")
            .unwrap();
        assert!(!batch.contains("SECRET") && !batch.contains("email"), "{batch}");
        let b: Value = serde_json::from_str(&batch).unwrap();
        assert_eq!(b[0]["query"], "mutation Save");
        assert_eq!(b[1]["operationName"], "Me");
        assert_eq!(
            redact_url("https://x.io/graphql?operationName=Me&variables=%7B%22id%22%3A1%7D"),
            "https://x.io/graphql?operationName=Me&variables=%3Credacted%3E"
        );
        let har = document(vec![
            json!({"request": {"method": "POST", "url": "https://x.io/graphql", "postData": {"text": one}}}),
            json!({"request": {"method": "POST", "url": "https://x.io/graphql", "postData": {"text": batch}}}),
            json!({"request": {"method": "GET", "url": "https://x.io/graphql?operationName=Me&variables=%3Credacted%3E"}}),
        ]);
        let calls: Vec<String> = api_calls(&har).into_iter().collect();
        assert_eq!(calls, vec!["GET /graphql#Me", "POST /graphql#ListIssues", "POST /graphql#Me", "POST /graphql#Save"]);
    }

    #[test]
    fn the_pages_scripts_are_found() {
        let events = vec![
            ev(
                "Network.requestWillBeSent",
                json!({"requestId": "1", "type": "Script", "request": {"url": "https://cdn.x.io/app.js", "method": "GET", "headers": {}}}),
            ),
            ev(
                "Network.responseReceived",
                json!({"requestId": "1", "type": "Script", "response": {"status": 200, "mimeType": "text/javascript", "headers": {}}}),
            ),
            ev("Network.loadingFinished", json!({"requestId": "1"})),
            ev(
                "Network.requestWillBeSent",
                json!({"requestId": "2", "type": "Script", "request": {"url": "https://cdn.x.io/late.js", "method": "GET", "headers": {}}}),
            ),
            ev(
                "Network.requestWillBeSent",
                json!({"requestId": "3", "type": "Image", "request": {"url": "https://cdn.x.io/a.png", "method": "GET", "headers": {}}}),
            ),
            ev("Network.loadingFinished", json!({"requestId": "3"})),
        ];
        assert_eq!(scripts(&events), vec![("1".to_string(), "https://cdn.x.io/app.js".to_string())]);
    }

    #[test]
    fn keys_that_hold_values_lose_them() {
        let v = json!({"/api/user/557058:56e1547b-7d7f-463d-8d0d-4bc750887929/prefs?x=1": {"ms": 3}, "alice@x.io": true, "12345": 1, "name": "a"});
        let s = skeleton(&v);
        let keys: Vec<&String> = s.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["/api/user/{id}/prefs", "name", "{id}"]);
    }

    #[test]
    fn skeleton_keeps_kinds_not_values() {
        let v =
            json!({"id": 7, "score": 1.5, "ok": true, "email": "a@b.co", "at": "2026-01-02T03:04:05Z", "tags": ["x", "y"], "n": null, "u": "https://x.io/a"});
        assert_eq!(
            skeleton(&v),
            json!({"id": 0, "score": 0.5, "ok": false, "email": "<email>", "at": "<date-time>", "tags": ["<string>"], "n": null, "u": "<uri>"})
        );
    }

    #[test]
    fn addresses_and_headers_lose_their_values() {
        assert_eq!(redact_url("https://u:p@api.x.io/v1/items?token=abc&q=1#frag"), "https://api.x.io/v1/items?token=%3Credacted%3E&q=%3Credacted%3E");
        assert_eq!(redact_url("https://x.io"), "https://x.io");
        let h = redact_headers(
            &json!({"Authorization": "Bearer secret", "Cookie": "sid=1", "Content-Type": "application/json", "Set-Cookie": "a=b", "X-Api-Key": "k"}),
        );
        assert_eq!(
            h,
            vec![
                json!({"name": "Authorization", "value": "Bearer <redacted>"}),
                json!({"name": "Content-Type", "value": "application/json"}),
                json!({"name": "Cookie", "value": "<redacted>"}),
                json!({"name": "X-Api-Key", "value": "<redacted>"}),
            ]
        );
        assert_eq!(
            redact_body("email=a%40b.co&password=hunter2", "application/x-www-form-urlencoded").as_deref(),
            Some("email=%3Credacted%3E&password=%3Credacted%3E")
        );
        assert_eq!(redact_body("<html>secret</html>", "text/html"), None);
    }

    #[test]
    fn only_api_requests_become_entries_and_nothing_secret_is_kept() {
        let events = vec![
            ev(
                "Network.requestWillBeSent",
                json!({"requestId": "1", "type": "Document", "wallTime": 1.7e9, "request": {"url": "https://app.x.io/", "method": "GET", "headers": {}}}),
            ),
            ev("Network.responseReceived", json!({"requestId": "1", "type": "Document", "response": {"status": 200, "mimeType": "text/html", "headers": {}}})),
            ev(
                "Network.requestWillBeSent",
                json!({"requestId": "2", "type": "Image", "request": {"url": "https://app.x.io/a.png", "method": "GET", "headers": {}}}),
            ),
            ev(
                "Network.requestWillBeSent",
                json!({"requestId": "3", "type": "Fetch", "wallTime": 1.7e9, "request": {"url": "https://app.x.io/api/me?session=s3cr3t", "method": "GET", "headers": {"Authorization": "Bearer tok_SECRET"}}}),
            ),
            ev("Network.requestWillBeSentExtraInfo", json!({"requestId": "3", "headers": {"Cookie": "sid=s3cr3t"}})),
            ev(
                "Network.responseReceived",
                json!({"requestId": "3", "type": "Fetch", "response": {"status": 200, "statusText": "OK", "mimeType": "application/json", "headers": {"Content-Type": "application/json", "Set-Cookie": "sid=s3cr3t"}}}),
            ),
            ev("Network.loadingFinished", json!({"requestId": "3"})),
            ev(
                "Network.requestWillBeSent",
                json!({"requestId": "4", "type": "XHR", "request": {"url": "https://app.x.io/api/login", "method": "POST", "hasPostData": true, "headers": {"Content-Type": "application/json"}}}),
            ),
            ev(
                "Network.responseReceived",
                json!({"requestId": "4", "type": "XHR", "response": {"status": 201, "mimeType": "application/json", "headers": {}}}),
            ),
            ev("Network.loadingFinished", json!({"requestId": "4"})),
        ];
        let (bodies, posts) = wanted(&events);
        assert_eq!(bodies, vec!["3".to_string(), "4".to_string()]);
        assert_eq!(posts, vec!["4".to_string()]);
        let b = HashMap::from([("3".to_string(), r#"{"name":"Alice Smith","email":"alice@x.io","id":42}"#.to_string())]);
        let p = HashMap::from([("4".to_string(), r#"{"email":"alice@x.io","password":"hunter2"}"#.to_string())]);
        let es = entries(&events, &b, &p);
        assert_eq!(es.len(), 2);
        assert_eq!(es[0]["request"]["url"], "https://app.x.io/api/me?session=%3Credacted%3E");
        assert_eq!(es[0]["startedDateTime"], "2023-11-14T22:13:20Z");
        let body: Value = serde_json::from_str(es[0]["response"]["content"]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body, json!({"name": "<string>", "email": "<email>", "id": 0}));
        assert!(es[0]["request"]["headers"].as_array().unwrap().iter().any(|h| h["name"] == "Cookie"));
        let req: Value = serde_json::from_str(es[1]["request"]["postData"]["text"].as_str().unwrap()).unwrap();
        assert_eq!(req, json!({"email": "<email>", "password": "<string>"}));
        let all = serde_json::to_string(&document(es)).unwrap();
        for secret in ["s3cr3t", "tok_SECRET", "Alice", "alice@x.io", "hunter2", "42"] {
            assert!(!all.contains(secret), "{secret} leaked");
        }
    }
}
