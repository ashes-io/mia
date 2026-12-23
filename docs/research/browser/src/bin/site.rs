//! The test site: fixed pages plus the few routes that need a server.

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Multipart, Path, Query},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

const PAGES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/site");

#[tokio::main]
async fn main() {
    let site = Router::new()
        .route("/p/{page}", get(page))
        .route("/cookie", get(cookie))
        .route("/file", get(file))
        .route("/tone", get(tone))
        .route(
            "/status/{code}",
            get(|Path(code): Path<u16>| async move {
                StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST)
            }),
        )
        .route("/save", post(save))
        .route("/upload", post(upload));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080")
        .await
        .expect("port 8080 is free");
    axum::serve(listener, site).await.expect("the server runs");
}

async fn page(Path(page): Path<String>) -> Response {
    let named = page.chars().all(|c| c.is_ascii_alphanumeric());
    match tokio::fs::read_to_string(format!("{PAGES}/{page}.html")).await {
        Ok(html) if named => Html(html).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Sets `who` from the query when given, and always shows the cookie that arrived.
async fn cookie(Query(query): Query<Value>, headers: HeaderMap) -> impl IntoResponse {
    let arrived = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("none")
        .to_owned();
    let set = query["who"]
        .as_str()
        .map(|who| [(header::SET_COOKIE, format!("who={who}; Path=/; HttpOnly"))]);
    (
        set,
        Html(format!("<title>cookie</title><p id=c>{arrived}</p>")),
    )
}

async fn file() -> impl IntoResponse {
    (
        [(
            header::CONTENT_DISPOSITION,
            "attachment; filename*=UTF-8''%E6%8A%A5%E5%91%8A.csv",
        )],
        "id,name\n1,甲\n",
    )
}

/// Two seconds of a 440 Hz tone as WAV.
async fn tone() -> impl IntoResponse {
    let samples: Vec<u8> = (0..88_200)
        .flat_map(|n| {
            (((f64::from(n) * 440.0 * std::f64::consts::TAU / 44_100.0).sin() * 12_000.0) as i16)
                .to_le_bytes()
        })
        .collect();
    let size = samples.len() as u32;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(44_100u32.to_le_bytes());
    wav.extend(88_200u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    wav.extend(samples);
    ([(header::CONTENT_TYPE, "audio/wav")], wav)
}

/// Answers slowly, so the page has to say when it is done.
async fn save(Json(form): Json<Value>) -> Json<Value> {
    tokio::time::sleep(Duration::from_millis(600)).await;
    Json(json!({ "saved": form }))
}

async fn upload(mut form: Multipart) -> String {
    let mut names = Vec::new();
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.file_name().unwrap_or_default().to_owned();
        names.push(format!(
            "{name} {}",
            field.bytes().await.map_or(0, |bytes| bytes.len())
        ));
    }
    names.join(", ")
}
