use std::sync::Arc;

use axum::Router;
use axum::routing::{get, put};

use crate::controllers;
use crate::state::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/",
            get(controllers::journey::get_all).post(controllers::journey::create),
        )
        .route(
            "/{id}",
            put(controllers::journey::update).delete(controllers::journey::delete),
        )
}
