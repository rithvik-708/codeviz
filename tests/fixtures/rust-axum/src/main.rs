use axum::{
    Router,
    routing::{get, post},
};
use sqlx::PgPool;

#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/items", get(list_items).post(create_item))
        .route("/items/{id}", get(show_item))
        .route("/health", get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn list_items(pool: PgPool) {
    let _rows = sqlx::query!("SELECT id, name FROM items ORDER BY id").fetch_all(&pool).await;
}

async fn create_item(pool: PgPool, nats: async_nats::Client) {
    let _r = sqlx::query("INSERT INTO items (name) VALUES ($1)").execute(&pool).await;
    let _ = nats.publish("inventory.updated", "created".into()).await;
}

async fn show_item() {
    let client = redis::Client::open("redis://cache/").unwrap();
    let _ = client;
}
