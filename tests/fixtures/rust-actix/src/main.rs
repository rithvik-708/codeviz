use actix_web::{App, HttpServer, get, post, web};
use sqlx::PgPool;

#[get("/invoices/{id}")]
async fn show_invoice(pool: web::Data<PgPool>, id: web::Path<i64>) -> String {
    let _row = sqlx::query!("SELECT id, amount FROM invoices WHERE id = $1", *id)
        .fetch_one(pool.get_ref())
        .await;
    String::new()
}

#[post("/invoices")]
async fn create_invoice(pool: web::Data<PgPool>) -> String {
    let _ = sqlx::query("INSERT INTO invoices (amount) VALUES ($1)")
        .execute(pool.get_ref())
        .await;
    let _ = reqwest::Client::new()
        .post("https://api.taxes.example.com/v1/calculate")
        .send()
        .await;
    String::new()
}

async fn health() -> &'static str {
    "ok"
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    HttpServer::new(|| {
        App::new()
            .service(show_invoice)
            .service(create_invoice)
            .route("/health", web::get().to(health))
    })
    .bind(("0.0.0.0", 8080))?
    .run()
    .await
}
