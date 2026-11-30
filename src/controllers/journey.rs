use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;

use crate::error::AppError;
use crate::middleware::auth::AdminAuth;
use crate::state::AppState;
use crate::util::PgTimestamp;

#[derive(FromRow, Serialize)]
struct TimelineRow {
    id: i32,
    category: String,
    title: String,
    institution: String,
    period: String,
    location: String,
    description: String,
    employment_type: String,
    tags: Vec<String>,
    status: String,
    color: String,
    icon: String,
    sort_order: i32,
    created_at: PgTimestamp,
    updated_at: PgTimestamp,
}

#[derive(Deserialize)]
pub(crate) struct TimelineFilter {
    category: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct TimelineRequest {
    category: String,
    title: String,
    institution: String,
    period: String,
    #[serde(default)]
    location: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    employment_type: String,
    #[serde(default)]
    tags: Vec<String>,
    status: String,
    color: String,
    icon: String,
    #[serde(default)]
    sort_order: i32,
}

fn validate_category(category: &str) -> Result<(), AppError> {
    if !matches!(category, "education" | "work") {
        return Err(AppError::BadRequest(
            "Category must be education or work".into(),
        ));
    }
    Ok(())
}

fn validate_text(
    value: &mut String,
    label: &str,
    max: usize,
    required: bool,
) -> Result<(), AppError> {
    *value = value.trim().to_string();
    if required && value.is_empty() {
        return Err(AppError::BadRequest(format!("{label} is required")));
    }
    if value.chars().count() > max {
        return Err(AppError::BadRequest(format!(
            "{label} must be {max} characters or fewer"
        )));
    }
    Ok(())
}

impl TimelineRequest {
    fn validate(mut self) -> Result<Self, AppError> {
        validate_category(&self.category)?;
        validate_text(&mut self.title, "Title", 200, true)?;
        validate_text(&mut self.institution, "School or company", 200, true)?;
        validate_text(&mut self.period, "Period", 120, true)?;
        validate_text(&mut self.location, "Location", 200, false)?;
        validate_text(&mut self.description, "Description", 5000, false)?;
        validate_text(&mut self.employment_type, "Employment type", 80, false)?;

        if !matches!(self.status.as_str(), "ongoing" | "completed") {
            return Err(AppError::BadRequest(
                "Status must be ongoing or completed".into(),
            ));
        }
        if !matches!(self.icon.as_str(), "flag" | "crown" | "star" | "scroll") {
            return Err(AppError::BadRequest("Invalid timeline icon".into()));
        }
        if self.color.len() != 7
            || !self.color.starts_with('#')
            || !self.color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        {
            return Err(AppError::BadRequest(
                "Color must use the #RRGGBB format".into(),
            ));
        }
        if self.sort_order < 0 {
            return Err(AppError::BadRequest(
                "Display order must be zero or greater".into(),
            ));
        }
        if self.tags.len() > 20 {
            return Err(AppError::BadRequest("Use at most 20 skills".into()));
        }
        let mut tags = Vec::new();
        for mut tag in self.tags {
            validate_text(&mut tag, "Skill", 64, false)?;
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        self.tags = tags;
        if self.category == "education" {
            self.employment_type.clear();
        }
        Ok(self)
    }
}

pub async fn get_all(
    State(state): State<Arc<AppState>>,
    Query(filter): Query<TimelineFilter>,
) -> Result<Json<Value>, AppError> {
    if let Some(category) = &filter.category {
        validate_category(category)?;
    }
    let rows = sqlx::query_as::<_, TimelineRow>(
        "SELECT * FROM timeline_entries WHERE ($1::TEXT IS NULL OR category = $1) ORDER BY sort_order ASC, id DESC",
    )
    .bind(filter.category.as_deref())
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        json!({ "success": true, "count": rows.len(), "data": rows }),
    ))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Json(body): Json<TimelineRequest>,
) -> Result<Response, AppError> {
    let body = body.validate()?;
    let row = sqlx::query_as::<_, TimelineRow>(
        "INSERT INTO timeline_entries (category, title, institution, period, location, description, employment_type, tags, status, color, icon, sort_order) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) RETURNING *",
    )
    .bind(&body.category)
    .bind(&body.title)
    .bind(&body.institution)
    .bind(&body.period)
    .bind(&body.location)
    .bind(&body.description)
    .bind(&body.employment_type)
    .bind(&body.tags)
    .bind(&body.status)
    .bind(&body.color)
    .bind(&body.icon)
    .bind(body.sort_order)
    .fetch_one(&state.db)
    .await?;
    let value = serde_json::to_value(&row)?;
    state.rag.on_timeline_created(&value);
    Ok((
        StatusCode::CREATED,
        Json(json!({ "success": true, "message": "Timeline entry created", "data": value })),
    )
        .into_response())
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Path(id): Path<i32>,
    Json(body): Json<TimelineRequest>,
) -> Result<Response, AppError> {
    let body = body.validate()?;
    let row = sqlx::query_as::<_, TimelineRow>(
        "UPDATE timeline_entries SET title=$1, institution=$2, period=$3, location=$4, description=$5, employment_type=$6, tags=$7, status=$8, color=$9, icon=$10, sort_order=$11, updated_at=NOW() WHERE id=$12 AND category=$13 RETURNING *",
    )
    .bind(&body.title)
    .bind(&body.institution)
    .bind(&body.period)
    .bind(&body.location)
    .bind(&body.description)
    .bind(&body.employment_type)
    .bind(&body.tags)
    .bind(&body.status)
    .bind(&body.color)
    .bind(&body.icon)
    .bind(body.sort_order)
    .bind(id)
    .bind(&body.category)
    .fetch_optional(&state.db)
    .await?;
    match row {
        Some(row) => {
            let value = serde_json::to_value(&row)?;
            state.rag.on_timeline_updated(&value);
            Ok(
                Json(
                    json!({ "success": true, "message": "Timeline entry updated", "data": value }),
                )
                .into_response(),
            )
        }
        None => Ok(not_found()),
    }
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Path(id): Path<i32>,
) -> Result<Response, AppError> {
    let result = sqlx::query("DELETE FROM timeline_entries WHERE id=$1")
        .bind(id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Ok(not_found());
    }
    state.rag.on_timeline_deleted(id);
    Ok(Json(json!({ "success": true, "message": "Timeline entry deleted" })).into_response())
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "success": false, "message": "Timeline entry not found" })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> TimelineRequest {
        serde_json::from_value(json!({
            "category": "work", "title": " SEO / Digital Marketing ",
            "institution": "PT Punca Media Digitala", "period": "30 Nov 2026 — 16 Apr 2027 (planned)",
            "employment_type": "Internship / PKL", "tags": [" SEO ", "", "SEO", "Marketing"],
            "status": "ongoing", "color": "#4f8cff", "icon": "flag", "sort_order": 0
        })).unwrap()
    }

    #[test]
    fn normalizes_text_and_skills() {
        let body = request().validate().unwrap();
        assert_eq!(body.title, "SEO / Digital Marketing");
        assert_eq!(body.tags, vec!["SEO", "Marketing"]);
        assert_eq!(body.status, "ongoing");
        assert_eq!(body.employment_type, "Internship / PKL");
    }

    #[test]
    fn rejects_invalid_fields() {
        for (field, value) in [
            ("category", json!("other")),
            ("title", json!("  ")),
            ("institution", json!("")),
            ("period", json!("")),
            ("status", json!("active")),
            ("icon", json!("unknown")),
            ("color", json!("#fff")),
            ("color", json!("#gggggg")),
            ("color", json!("abcdefg")),
            ("sort_order", json!(-1)),
            ("tags", json!(vec!["skill"; 21])),
            ("description", json!("x".repeat(5001))),
        ] {
            let mut value_body = json!({
                "category": "work", "title": "Role", "institution": "Company", "period": "2026",
                "status": "ongoing", "color": "#4f8cff", "icon": "flag"
            });
            value_body[field] = value;
            let body: TimelineRequest = serde_json::from_value(value_body).unwrap();
            assert!(body.validate().is_err(), "accepted invalid {field}");
        }
    }

    #[test]
    fn education_does_not_keep_employment_type() {
        let mut body = request();
        body.category = "education".into();
        assert!(body.validate().unwrap().employment_type.is_empty());
    }

    #[test]
    fn category_filter_rejects_unknown_categories() {
        assert!(validate_category("education").is_ok());
        assert!(validate_category("work").is_ok());
        assert!(validate_category("all").is_err());
    }
}
