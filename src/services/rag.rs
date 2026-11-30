use std::time::Duration;

use serde_json::{json, Value};

use crate::config::AppConfig;

/// Fire-and-forget hooks to the external RAG indexing service. All calls spawn a
/// background task; failures are logged, never propagated. Startup reconciliation
/// repairs count drift; missed updates with unchanged counts require a rebuild.
pub struct RagService {
    rag_url: String,
    secret: Option<String>,
    client: reqwest::Client,
}

impl RagService {
    pub fn new(config: &AppConfig) -> Self {
        Self {
            rag_url: config.rag_service_url.clone(),
            secret: config.rag_api_secret.clone(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap_or_default(),
        }
    }

    fn fire(&self, endpoint: &'static str, body: Value) {
        let client = self.client.clone();
        let url = format!("{}{}", self.rag_url, endpoint);
        let secret = self.secret.clone();
        tokio::spawn(async move {
            let mut req = client.post(&url).json(&body);
            if let Some(secret) = secret {
                req = req.header("X-RAG-Secret", secret);
            }
            match req.send().await {
                Ok(res) => tracing::debug!("[RAG Hook] {endpoint} -> {}", res.status()),
                Err(e) => tracing::warn!("[RAG Hook] {endpoint} error: {e}"),
            }
        });
    }

    pub fn on_project_created(&self, project: &Value) {
        self.fire("/index/add", project_doc(project));
        self.refresh_derived();
    }

    pub fn on_project_updated(&self, project: &Value) {
        self.fire("/index/update", project_doc(project));
        self.refresh_derived();
    }

    pub fn on_project_deleted(&self, project_id: i32) {
        self.fire("/index/delete", json!({ "chunk_id": format!("project_{project_id}") }));
        self.refresh_derived();
    }

    pub fn on_certificate_created(&self, cert: &Value) {
        self.fire("/index/add", certificate_doc(cert));
        self.refresh_derived();
    }

    pub fn on_certificate_updated(&self, cert: &Value) {
        self.fire("/index/update", certificate_doc(cert));
        self.refresh_derived();
    }

    pub fn on_certificate_deleted(&self, cert_id: i32) {
        self.fire("/index/delete", json!({ "chunk_id": format!("cert_{cert_id}") }));
        self.refresh_derived();
    }

    pub fn on_timeline_created(&self, entry: &Value) {
        self.fire("/index/add", timeline_doc(entry));
    }

    pub fn on_timeline_updated(&self, entry: &Value) {
        self.fire("/index/update", timeline_doc(entry));
    }

    pub fn on_timeline_deleted(&self, entry_id: i32) {
        self.fire(
            "/index/delete",
            json!({ "chunk_id": format!("timeline_{entry_id}") }),
        );
    }

    /// Ask the RAG service to recompute its whole-DB summary chunks (totals and
    /// the project list). It reads Postgres directly and owns the chunk text -
    /// this used to be assembled here from our own /api/stats, which quietly
    /// dropped the anti-hallucination guard the Python side writes.
    pub fn refresh_derived(&self) {
        self.fire("/index/refresh-derived", json!({}));
    }
}

/// Query the RAG service for context on the user's last message.
/// Returns `None` on any failure (graceful fallback). 3s timeout so a down RAG
/// never blocks the chat reply. `top_k` is deliberately omitted: the service
/// sizes it from the query.
pub async fn retrieve(client: &reqwest::Client, rag_url: &str, query: &str) -> Option<String> {
    let resp = client
        .post(format!("{rag_url}/retrieve"))
        .json(&json!({ "query": query }))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data: Value = resp.json().await.ok()?;
    if data.get("found").and_then(|f| f.as_bool()) == Some(true) {
        data.get("context").and_then(|c| c.as_str()).map(|s| s.to_string())
    } else {
        None
    }
}

/// `GET /health` on the RAG service. Errors are returned rather than swallowed:
/// the admin panel shows them, unlike the fire-and-forget indexing hooks.
pub async fn health(client: &reqwest::Client, rag_url: &str) -> Result<Value, String> {
    let resp = client
        .get(format!("{rag_url}/health"))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| format!("RAG service unreachable: {e}"))?;
    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("RAG health returned invalid JSON: {e}"))?;
    if !status.is_success() {
        return Err(format!("RAG health returned HTTP {status}"));
    }
    Ok(body)
}

/// `POST /rebuild`: drops the collection and re-embeds every chunk. Awaited, not
/// spawned - the admin needs the real result. The 180s timeout covers embedding
/// the whole corpus through Workers AI; a client-side timeout here would leave the
/// caller thinking it failed while the rebuild is still running.
pub async fn rebuild(
    client: &reqwest::Client,
    rag_url: &str,
    rebuild_secret: &str,
    api_secret: Option<&str>,
) -> Result<Value, String> {
    let mut request = client
        .post(format!("{rag_url}/rebuild"))
        .json(&json!({ "secret": rebuild_secret }))
        .timeout(Duration::from_secs(180));
    if let Some(secret) = api_secret {
        request = request.header("X-RAG-Secret", secret);
    }
    let resp = request
        .send()
        .await
        .map_err(|e| format!("RAG service unreachable: {e}"))?;

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    // FastAPI puts the reason in `detail`; surface it instead of a bare status.
    let detail = body
        .get("detail")
        .and_then(|d| d.as_str())
        .unwrap_or("no detail returned");
    Err(format!("RAG rebuild failed (HTTP {status}): {detail}"))
}

fn project_doc(project: &Value) -> Value {
    let tags = project["tags"]
        .as_array()
        .map(|a| a.iter().filter_map(|t| t.as_str()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    json!({
        "chunk_id": format!("project_{}", project["id"]),
        "text": format_project(project),
        "metadata": {
            "type": "project",
            "name": project["title"].as_str().unwrap_or(""),
            "title": project["title"].as_str().unwrap_or(""),
            "tags": tags,
            "db_id": project["id"].to_string(),
        },
    })
}

fn certificate_doc(cert: &Value) -> Value {
    json!({
        "chunk_id": format!("cert_{}", cert["id"]),
        "text": format_certificate(cert),
        "metadata": {
            "type": "certificate",
            "name": cert["title"].as_str().unwrap_or(""),
            "title": cert["title"].as_str().unwrap_or(""),
            "provider": cert["provider"].as_str().unwrap_or(""),
            "db_id": cert["id"].to_string(),
        },
    })
}

fn timeline_doc(entry: &Value) -> Value {
    json!({
        "chunk_id": format!("timeline_{}", entry["id"]),
        "text": format_timeline(entry),
        "metadata": {
            "type": entry["category"].as_str().unwrap_or(""),
            "name": entry["institution"].as_str().unwrap_or(""),
            "title": entry["title"].as_str().unwrap_or(""),
            "institution": entry["institution"].as_str().unwrap_or(""),
            "status": entry["status"].as_str().unwrap_or(""),
            "db_id": entry["id"].to_string(),
        },
    })
}

fn format_timeline(entry: &Value) -> String {
    let label = if entry["category"] == "work" {
        "Work experience"
    } else {
        "Education"
    };
    let mut text = format!(
        "{label}: {} at {}. Period: {}. Status: {}.",
        entry["title"].as_str().unwrap_or(""),
        entry["institution"].as_str().unwrap_or(""),
        entry["period"].as_str().unwrap_or(""),
        entry["status"].as_str().unwrap_or(""),
    );
    let tags = entry["tags"]
        .as_array()
        .map(|tags| {
            tags.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    for (field, value) in [
        ("Location", entry["location"].as_str().unwrap_or("")),
        (
            "Employment type",
            entry["employment_type"].as_str().unwrap_or(""),
        ),
        ("Description", entry["description"].as_str().unwrap_or("")),
        ("Skills", tags.as_str()),
    ] {
        if !value.is_empty() {
            text.push_str(&format!(" {field}: {}.", value.trim_end_matches('.')));
        }
    }
    text
}

/// Must stay byte-identical in shape to `_project_chunk` in the RAG service's
/// data_loader.py: that path rebuilds the same chunk on startup, so a mismatch
/// means a project's text silently changes depending on which side wrote it last.
fn format_project(p: &Value) -> String {
    let tags = p["tags"]
        .as_array()
        .map(|a| a.iter().filter_map(|t| t.as_str()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    let links = p["links"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|l| {
                    let ty = l["type"].as_str().unwrap_or("");
                    let url = l["url"].as_str().unwrap_or("");
                    if ty.is_empty() || url.is_empty() {
                        None
                    } else {
                        Some(format!("{ty}: {url}"))
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    format!(
        "Project by Adit-san: {}. Description: {}.{}{}",
        p["title"].as_str().unwrap_or(""),
        p["description"].as_str().unwrap_or(""),
        if tags.is_empty() { String::new() } else { format!(" Tech stack: {tags}.") },
        if links.is_empty() { String::new() } else { format!(" Links: {links}") }
    )
}

fn format_certificate(c: &Value) -> String {
    let date = c["issue_date"]
        .as_str()
        .map(|d| d.chars().take(7).collect::<String>())
        .unwrap_or_else(|| "unknown date".into());
    let cred = c["credential_url"].as_str().unwrap_or("");
    format!(
        "Certificate earned by Adit-san: {}. Issued by: {}. Date: {}.{}",
        c["title"].as_str().unwrap_or(""),
        c["provider"].as_str().unwrap_or(""),
        date,
        if cred.is_empty() { String::new() } else { format!(" Credential: {cred}") }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Json;
    use axum::http::{HeaderMap, Uri};
    use tokio::sync::mpsc;

    fn work_entry() -> Value {
        json!({
            "id": 3, "category": "work", "title": "SEO / Digital Marketing",
            "institution": "PT Punca Media Digitala", "period": "30 Nov 2026 — 16 Apr 2027 (planned)",
            "location": "", "description": "School internship (PKL) program.",
            "employment_type": "Internship / PKL", "tags": [], "status": "ongoing"
        })
    }

    async fn mock_rag() -> (
        String,
        mpsc::UnboundedReceiver<(String, HeaderMap, Value)>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (sender, receiver) = mpsc::unbounded_channel();
        let app = axum::Router::new().fallback(axum::routing::post(
            move |uri: Uri, headers: HeaderMap, Json(body): Json<Value>| {
                let sender = sender.clone();
                async move {
                    sender
                        .send((uri.path().to_string(), headers, body))
                        .unwrap();
                    Json(json!({ "status": "rebuilt", "chunks": 3 }))
                }
            },
        ));
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, receiver, task)
    }

    #[test]
    fn work_document_matches_rebuild_contract() {
        let doc = timeline_doc(&work_entry());
        assert_eq!(doc["chunk_id"], "timeline_3");
        assert_eq!(
            doc["metadata"],
            json!({
                "type": "work", "name": "PT Punca Media Digitala", "title": "SEO / Digital Marketing",
                "institution": "PT Punca Media Digitala", "status": "ongoing", "db_id": "3"
            })
        );
        assert_eq!(
            doc["text"],
            concat!(
                "Work experience: SEO / Digital Marketing at PT Punca Media Digitala. ",
                "Period: 30 Nov 2026 — 16 Apr 2027 (planned). Status: ongoing. ",
                "Employment type: Internship / PKL. Description: School internship (PKL) program."
            )
        );
    }

    #[test]
    fn education_document_keeps_current_fields_and_stable_id() {
        let doc = timeline_doc(&json!({
            "id": 1, "category": "education", "title": "Vocational School",
            "institution": "SMK NEGERI 4 PAYAKUMBUH", "period": "2024 — PRESENT",
            "location": "Payakumbuh, Sumatera Barat", "description": "Software engineering and web technologies.",
            "employment_type": "", "tags": ["Web Dev"], "status": "ongoing"
        }));
        assert_eq!(doc["chunk_id"], "timeline_1");
        assert_eq!(doc["metadata"]["type"], "education");
        assert_eq!(
            doc["text"],
            concat!(
                "Education: Vocational School at SMK NEGERI 4 PAYAKUMBUH. ",
                "Period: 2024 — PRESENT. Status: ongoing. Location: Payakumbuh, Sumatera Barat. ",
                "Description: Software engineering and web technologies. Skills: Web Dev."
            )
        );
    }

    #[tokio::test]
    async fn timeline_hooks_send_authenticated_incremental_changes() {
        let (url, mut requests, server) = mock_rag().await;
        let service = RagService {
            rag_url: url,
            secret: Some("test-api".into()),
            client: reqwest::Client::new(),
        };
        let entry = work_entry();
        for endpoint in ["/index/add", "/index/update", "/index/delete"] {
            match endpoint {
                "/index/add" => service.on_timeline_created(&entry),
                "/index/update" => service.on_timeline_updated(&entry),
                _ => service.on_timeline_deleted(3),
            }
            let (path, headers, body) =
                tokio::time::timeout(Duration::from_secs(5), requests.recv())
                    .await
                    .unwrap()
                    .unwrap();
            assert_eq!(path, endpoint);
            assert_eq!(headers["x-rag-secret"], "test-api");
            assert_eq!(body["chunk_id"], "timeline_3");
            if endpoint != "/index/delete" {
                assert_eq!(body, timeline_doc(&entry));
            }
        }
        server.abort();
    }

    #[tokio::test]
    async fn rebuild_sends_optional_api_secret_and_separate_body_secret() {
        let (url, mut requests, server) = mock_rag().await;
        let client = reqwest::Client::new();
        for secret in [Some("test-api"), None] {
            let result = rebuild(&client, &url, "test-rebuild", secret)
                .await
                .unwrap();
            assert_eq!(result["chunks"], 3);
            let (path, headers, body) =
                tokio::time::timeout(Duration::from_secs(5), requests.recv())
                    .await
                    .unwrap()
                    .unwrap();
            assert_eq!(path, "/rebuild");
            assert_eq!(
                headers
                    .get("x-rag-secret")
                    .map(|value| value.to_str().unwrap()),
                secret
            );
            assert_eq!(body, json!({ "secret": "test-rebuild" }));
        }
        server.abort();
    }
}
