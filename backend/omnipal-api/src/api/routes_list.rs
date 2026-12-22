//! `GET {prefix}` — the machine-readable route inventory. Derived at runtime
//! from the checked-in `openapi.json`, so the list and the document can never
//! disagree: one source of truth for humans, scripts, and agents.
use axum::{
    Json,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};

use super::state::AppState;

static DOC: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../openapi.json")).expect("openapi.json is valid JSON")
});

/// Serve a standards-compliant document at both discovery URLs. The vendor
/// media type keeps the JSON envelope middleware from adding an invalid "ok".
pub(super) async fn openapi_doc(State(state): State<AppState>) -> Response {
    let mut doc = DOC.clone();
    doc["servers"][0]["url"] = json!(state.config.api_prefix);
    let mut response = Json(doc).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/vnd.oai.openapi+json"),
    );
    response
}

/// Flatten the OpenAPI `paths` object with
/// the live API prefix applied.
pub(super) fn entries(prefix: &str) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(paths) = DOC.get("paths").and_then(Value::as_object) {
        for (path, item) in paths {
            let Some(operations) = item.as_object() else {
                continue;
            };
            let segments = path.trim_matches('/').split('/').collect::<Vec<_>>();
            let scoped = super::dispatch::instance_scoped(&segments);
            for (method, operation) in operations {
                let method = method.to_ascii_uppercase();
                if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "DELETE") {
                    continue;
                }
                out.push(json!({
                    "method": method,
                    "operation_id": operation["operationId"],
                    "permission": operation.get("x-permission").and_then(Value::as_str).unwrap_or("any signed-in user"),
                    "instance_scoped": scoped,
                    "websocket": operation["x-websocket"] == true,
                    "body": operation.get("x-body").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default(),
                    "query": operation.get("x-query").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default(),
                    "path": if path == "/" {
                        prefix.to_owned()
                    } else {
                        format!("{prefix}{path}")
                    },
                    "summary": operation
                        .get("summary")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                }));
            }
        }
    }
    out.sort_by(|a, b| {
        let key = |v: &Value| {
            (
                v["path"].as_str().unwrap_or_default().to_owned(),
                v["method"].as_str().unwrap_or_default().to_owned(),
            )
        };
        key(a).cmp(&key(b))
    });
    out
}

/// Aligned plain-text rendering for `?format=text` — one route per line.
pub(super) fn entries_text(list: &[Value]) -> String {
    let method_width = list
        .iter()
        .map(|r| r["method"].as_str().unwrap_or_default().len())
        .max()
        .unwrap_or(0);
    let path_width = list
        .iter()
        .map(|r| r["path"].as_str().unwrap_or_default().len())
        .max()
        .unwrap_or(0);
    let mut body = String::new();
    for route in list {
        body.push_str(&format!(
            "{:method_width$} {:path_width$}  {}\n",
            route["method"].as_str().unwrap_or_default(),
            route["path"].as_str().unwrap_or_default(),
            route["summary"].as_str().unwrap_or_default()
        ));
    }
    body
}

pub(super) async fn route_list(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Response {
    let mut list = entries(&state.config.api_prefix);
    if let Some(q) = query.get("q") {
        let q = q.trim().to_ascii_lowercase();
        list.retain(|route| {
            ["method", "path", "summary", "permission", "operation_id"]
                .iter()
                .any(|field| {
                    route[*field]
                        .as_str()
                        .is_some_and(|v| v.to_ascii_lowercase().contains(&q))
                })
        });
    }
    // Structured content negotiation via query (?format=text), matching
    // /console/tail and /instances; the default stays JSON for machines.
    if query.get("format").map(String::as_str) == Some("text") {
        return (
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            entries_text(&list),
        )
            .into_response();
    }
    Json(list).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_identifies_scope_permissions_and_unique_operations() {
        let routes = entries("/custom");
        let mut ids = std::collections::HashSet::new();
        for r in &routes {
            assert!(ids.insert(r["operation_id"].as_str().unwrap()), "{r}");
            let suffix = r["path"].as_str().unwrap().strip_prefix("/custom").unwrap();
            let operation = &DOC["paths"][if suffix.is_empty() { "/" } else { suffix }]
                [r["method"].as_str().unwrap().to_lowercase()];
            assert!(operation["responses"].is_object());
            assert_eq!(
                r["instance_scoped"],
                operation["parameters"]
                    .as_array()
                    .is_some_and(|params| params
                        .iter()
                        .any(|v| v["$ref"] == "#/components/parameters/Instance"))
            );
        }
        let preview = routes
            .iter()
            .find(|r| r["path"] == "/custom/paldefender/command/preview")
            .unwrap();
        assert_eq!(preview["permission"], "MODS_VIEW");
        assert_eq!(preview["method"], "POST");
        assert_eq!(preview["instance_scoped"], true);
        assert!(
            routes
                .iter()
                .any(|r| r["path"] == "/custom/instances" && r["instance_scoped"] == false)
        );
    }
}
