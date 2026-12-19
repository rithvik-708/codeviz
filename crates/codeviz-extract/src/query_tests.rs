//! Query tests: one realistic file per framework (positive cases) and the
//! near misses each query must ignore.

use crate::testutil::brief;

#[test]
fn python_fastapi() {
    let src = r#"from fastapi import APIRouter, FastAPI, Depends
from fastapi.security import OAuth2PasswordBearer
import requests, httpx, stripe, jwt, redis
from openai import OpenAI
from sqlalchemy import select
from .celery_app import app as celery

router = APIRouter(prefix="/orders")
app = FastAPI()
oauth2 = OAuth2PasswordBearer(tokenUrl="token")
client = OpenAI()
r = redis.Redis(host="cache")

@router.get("/{order_id}")
def get_order(order_id: int):
    rows = db.execute("SELECT id, total FROM orders WHERE id = %s", (order_id,))
    q = select(Order).where(Order.id == order_id)
    return session.query(Order).first()

@app.api_route("/health", methods=["GET", "HEAD"])
def health():
    requests.get("https://partner.example.com/v1/status")
    httpx.post(f"{PARTNER}/orders", json={})
    requests.get(url)
    send_email.delay(order_id)
    stripe.PaymentIntent.create(amount=1)
    jwt.decode(token, KEY)
    cache.get("user:1")

app.include_router(router, prefix="/api")

@celery.task
def send_email(order_id):
    pass
"#;
    let got = brief("app/main.py", src);
    insta_like(
        &got,
        &[
            "10 auth OAuth2 -",
            "11 call sdk OpenAI -",
            "12 data Redis use -",
            "14 route GET /api/orders/{order_id} get_order FastAPI",
            "16 data SQL read orders",
            "17 data SQLAlchemy read Order",
            "18 data SQLAlchemy read Order",
            "20 route GET /health health FastAPI",
            "20 route HEAD /health health FastAPI",
            "22 call http https://partner.example.com/v1/status GET",
            "23 call http {}/orders POST",
            "25 msg Celery produce send_email",
            "26 call sdk Stripe -",
            "27 auth JWT -",
            "30 mount /api -> router",
            "32 msg Celery consume send_email",
        ],
    );
}

#[test]
fn python_flask() {
    let src = r#"from flask import Flask, Blueprint
from flask_login import login_required
bp = Blueprint("orders", __name__, url_prefix="/orders")
app = Flask(__name__)

@bp.route("/<int:order_id>", methods=["GET", "DELETE"])
@login_required
def order(order_id):
    pass

@bp.route("/")
def index():
    pass

@app.post("/login")
def login():
    pass

app.register_blueprint(bp, url_prefix="/api")
api.add_resource(OrderResource, "/res/<int:id>")
"#;
    let got = brief("app/views.py", src);
    insta_like(
        &got,
        &[
            "6 route DELETE /api/orders/<int:order_id> order Flask",
            "6 route GET /api/orders/<int:order_id> order Flask",
            "7 auth Session login login_required",
            "11 route GET /api/orders index Flask",
            "15 route POST /login login Flask",
            "19 mount /api -> bp",
            "20 route ANY /res/<int:id> OrderResource Flask",
        ],
    );
}

#[test]
fn python_django_urls() {
    let src = r#"from django.urls import path, include
from rest_framework.routers import DefaultRouter
from . import views
router = DefaultRouter()
router.register(r"invoices", views.InvoiceViewSet)
urlpatterns = [
    path("orders/<int:pk>/", views.order_detail, name="order-detail"),
    path("api/", include("billing.urls")),
    path("", include(router.urls)),
]
admin.site.register(Order)
"#;
    let got = brief("shop/urls.py", src);
    insta_like(
        &got,
        &[
            "5 route ANY invoices views.InvoiceViewSet Django",
            "7 route ANY orders/<int:pk>/ views.order_detail Django",
            "8 mount api/ -> billing.urls",
            "9 mount  -> router.urls",
        ],
    );
}

#[test]
fn python_django_views() {
    let src = r#"from django.contrib.auth.decorators import login_required
from rest_framework.permissions import IsAuthenticated
from .models import Order
class V:
    permission_classes = [IsAuthenticated]
@login_required
def order_detail(request, pk):
    o = Order.objects.get(pk=pk)
    Order.objects.filter(x=1).update(y=2)
    db.orders.insert_one({"a": 1})
    publish("x")
    producer.send("audit", b"x")
    channel.basic_publish(exchange="", routing_key="emails", body=b"x")
"#;
    let got = brief("shop/views.py", src);
    insta_like(
        &got,
        &[
            "5 auth DRF permissions IsAuthenticated",
            "6 auth Session login login_required",
            "8 data Django ORM read Order",
            "9 data Django ORM read Order",
            "10 data MongoDB write orders",
        ],
    );
}

#[test]
fn js_express() {
    let src = r#"import express from "express";
import axios from "axios";
import { Kafka } from "kafkajs";
import Stripe from "stripe";
import jwt from "jsonwebtoken";
import { PrismaClient } from "@prisma/client";
const app = express();
const router = express.Router();
const prisma = new PrismaClient();
const stripe = new Stripe(process.env.STRIPE_KEY);

router.get("/orders/:id", auth, async (req, res) => {
  const o = await prisma.order.findUnique({ where: { id: req.params.id } });
  const u = await User.findById(o.userId);
  const x = Object.create(null);
  const rows = await pool.query("SELECT * FROM line_items WHERE order_id = $1", [o.id]);
  res.json(o);
});
router.post("/orders", createOrder);
app.use("/api", router);
app.get("/health", (req, res) => res.send("ok"));
cache.get("key");
const v = map.get("k", 1);

async function f() {
  await fetch(`${API_URL}/payments`, { method: "POST" });
  await fetch("/api/orders");
  await axios.get("https://api.github.com/repos");
  await producer.send({ topic: "order.created", messages: [] });
  await consumer.subscribe({ topic: "payment.done" });
  jwt.verify(token, secret);
}
"#;
    let got = brief("src/server.ts", src);
    insta_like(
        &got,
        &[
            "10 call sdk Stripe -",
            "12 route GET /api/orders/:id - Express",
            "13 data Prisma read order",
            "16 data SQL read line_items",
            "19 route POST /api/orders createOrder Express",
            "20 mount /api -> router",
            "21 route GET /health - Express",
            "26 call http {}/payments POST",
            "27 call http /api/orders GET",
            "28 call http https://api.github.com/repos GET",
            "29 msg Kafka produce order.created",
            "30 msg Kafka consume payment.done",
            "31 auth JWT verify",
        ],
    );
}

#[test]
fn js_nest() {
    let src = r#"import { Controller, Get, Post, UseGuards } from '@nestjs/common';
import { AuthGuard } from '@nestjs/passport';
import { InjectRepository } from '@nestjs/typeorm';

@Controller('orders')
export class OrdersController {
  constructor(@InjectRepository(Order) private repo: Repository<Order>, private httpService: HttpService) {}

  @Get()
  list() { return this.repo.find(); }

  @Get(':id')
  @UseGuards(AuthGuard('jwt'))
  show() { return this.httpService.get('http://inventory:8080/stock'); }

  @Post()
  create() {}
}
"#;
    let got = brief("src/orders.controller.ts", src);
    insta_like(
        &got,
        &[
            "7 data ORM use Order",
            "9 route GET /orders list NestJS",
            "12 route GET /orders/:id show NestJS",
            "13 auth NestJS guard jwt",
            "14 call http http://inventory:8080/stock GET",
            "16 route POST /orders create NestJS",
        ],
    );
}

#[test]
fn js_next_app_route() {
    let src = r#"import { NextResponse } from "next/server";
export async function GET(req: Request) { return NextResponse.json({}); }
export const DELETE = async () => {};
export default function notARoute() {}
"#;
    let got = brief("web/app/api/orders/[id]/route.ts", src);
    insta_like(
        &got,
        &[
            "2 route GET /api/orders/[id] GET Next.js",
            "3 route DELETE /api/orders/[id] - Next.js",
        ],
    );
}

#[test]
fn js_next_pages_api() {
    let src = r#"export default function handler(req, res) { res.status(200).json({}); }
"#;
    let got = brief("web/pages/api/hello.js", src);
    insta_like(&got, &["1 route ANY /api/hello handler Next.js"]);
}

#[test]
fn js_next_page_and_react_router() {
    let src = r#"'use client';
import { createBrowserRouter, Route } from "react-router-dom";
export default function Orders() {
  const r = createBrowserRouter([{ path: "/orders/:id", element: <Order /> }]);
  return <Routes><Route path="/settings" element={<Settings />} /></Routes>;
}
"#;
    let got = brief("web/app/orders/page.tsx", src);
    insta_like(
        &got,
        &[
            "3 route PAGE /orders Orders Next.js",
            "4 route PAGE /orders/:id - React Router",
            "5 route PAGE /settings - React Router",
        ],
    );
}

#[test]
fn rust_axum() {
    let src = r#"use axum::{routing::{get, post}, Router};
use sqlx::PgPool;
use rdkafka::producer::FutureRecord;

fn app() -> Router {
    Router::new()
        .route("/orders", get(list_orders).post(create_order))
        .route("/orders/{id}", get(show_order))
        .nest("/admin", admin())
}

async fn list_orders(pool: PgPool) {
    let rows = sqlx::query!("SELECT id FROM orders").fetch_all(&pool).await;
    let r = sqlx::query_as::<_, Order>("INSERT INTO orders (x) VALUES ($1)").fetch_one(&pool).await;
    let rec = FutureRecord::to("orders.created");
    let resp = reqwest::get("https://api.stripe.com/v1/charges").await;
    let m = map.get("key");
    let client = redis::Client::open("redis://cache").unwrap();
}
"#;
    let got = brief("src/main.rs", src);
    insta_like(
        &got,
        &[
            "7 route POST /orders create_order Axum",
            "7 route GET /orders list_orders Axum",
            "8 route GET /orders/{id} show_order Axum",
            "9 mount /admin -> admin()",
            "13 data SQL read orders",
            "14 data SQL write orders",
            "15 msg Kafka produce orders.created",
            "16 call http https://api.stripe.com/v1/charges GET",
            "18 data Redis use -",
        ],
    );
}

#[test]
fn rust_actix() {
    let src = r#"use actix_web::{get, web, App};
#[get("/orders/{id}")]
async fn show(id: web::Path<u32>) -> String { String::new() }

fn config(cfg: &mut web::ServiceConfig) {
    cfg.service(web::scope("/api").route("/orders", web::post().to(create)))
       .service(web::resource("/items/{id}").route(web::get().to(item)));
}
"#;
    let got = brief("src/routes.rs", src);
    insta_like(
        &got,
        &[
            "2 route GET /orders/{id} show Actix Web",
            "6 route POST /orders create Actix Web",
            "6 mount /api -> ?",
            "7 route GET /items/{id} item Actix Web",
        ],
    );
}
#[track_caller]
fn insta_like(got: &[String], want: &[&str]) {
    if got != want {
        let lit: Vec<String> = got.iter().map(|g| format!("        {g:?},")).collect();
        panic!("facts differ; got:\n    &[\n{}\n    ]", lit.join("\n"));
    }
}

#[test]
fn messaging_in_every_family() {
    let py = r#"
import pika, kafka
from kafka import KafkaConsumer
producer.send("audit", b"x")
consumer = KafkaConsumer("payments")
consumer.subscribe(["a", "b"])
channel.basic_publish(exchange="", routing_key="emails", body=b"x")
channel.basic_consume(queue="emails", on_message_callback=cb)
await nc.publish("orders.created", b"x")
app.send_task("tasks.cleanup")
"#;
    insta_like(
        &brief("worker/main.py", py),
        &[
            "4 msg Kafka produce audit",
            "5 msg Kafka consume payments",
            "6 msg Kafka consume a",
            "6 msg Kafka consume b",
            "7 msg RabbitMQ produce emails",
            "8 msg RabbitMQ consume emails",
            "9 msg NATS produce orders.created",
            "10 msg Celery produce tasks.cleanup",
        ],
    );
    let js = r#"
import amqp from "amqplib";
import { Queue, Worker } from "bullmq";
ch.sendToQueue("emails", Buffer.from("x"));
channel.consume("emails", onMessage);
const q = new Queue("thumbnails");
new Worker("thumbnails", async (job) => {});
await consumer.subscribe({ topics: ["a", "b"] });
nc.subscribe("orders.*");
"#;
    let mut got = brief("worker/index.js", js);
    got.sort();
    // Same line: order by text.
    insta_like(
        &got,
        &[
            "4 msg RabbitMQ produce emails",
            "5 msg RabbitMQ consume emails",
            "6 msg BullMQ produce thumbnails",
            "7 msg BullMQ consume thumbnails",
            "8 msg Kafka consume a",
            "8 msg Kafka consume b",
            "9 msg NATS consume orders.*",
        ],
    );
    let rs = r#"
use async_nats::Client;
use lapin::Channel;
async fn run(client: Client, ch: Channel) {
    client.publish("orders.created", payload.into()).await;
    let sub = client.subscribe("payments.done").await;
    ch.basic_publish("", "emails", opts, &body, props).await;
    ch.basic_consume("emails", "worker", opts, table).await;
}
"#;
    insta_like(
        &brief("src/main.rs", rs),
        &[
            "5 msg NATS produce orders.created",
            "6 msg NATS consume payments.done",
            "7 msg RabbitMQ produce emails",
            "8 msg RabbitMQ consume emails",
        ],
    );
}

#[test]
fn sdks_and_auth() {
    let js = r#"
import OpenAI from "openai";
import passport from "passport";
import NextAuth from "next-auth";
import GoogleProvider from "next-auth/providers/google";
const openai = new OpenAI();
const s3 = new S3Client({});
sgMail.send(msg);
passport.use(new GoogleStrategy({}, verify));
app.get("/auth/google", passport.authenticate("google"));
export default NextAuth({ providers: [GoogleProvider({})] });
"#;
    let mut got = brief("src/auth.ts", js);
    got.sort_by_key(|l| {
        (
            l.split(' ').next().and_then(|n| n.parse::<u32>().ok()),
            l.clone(),
        )
    });
    insta_like(
        &got,
        &[
            "6 call sdk OpenAI -",
            "7 call sdk AWS -",
            "8 call sdk SendGrid -",
            "9 auth Passport GoogleStrategy",
            "10 auth Passport google",
            "11 auth NextAuth -",
            "11 auth NextAuth GoogleProvider",
        ],
    );
    let rs = r#"
use jsonwebtoken::{decode, DecodingKey};
fn check(t: &str) { let c = decode::<Claims>(t, &key, &v); }
async fn s3() { let cfg = aws_config::load_from_env().await; }
"#;
    insta_like(
        &brief("src/auth.rs", rs),
        &["3 auth JWT decode", "4 call sdk AWS -"],
    );
}

/// Code that looks close to a fact but is not one.
#[test]
fn near_misses_find_nothing() {
    let cases = [
        // No framework import: route-shaped calls are not routes.
        ("a.js", "router.get('/x', handler);\napp.use('/api', r);"),
        ("a.py", "@app.get('/x')\ndef f(): pass"),
        ("a.rs", "fn f() { r.route(\"/x\", get(h)); }"),
        // Map and cache lookups are not HTTP calls; non-URL strings never count.
        (
            "b.js",
            "cache.get('user:1'); params.get('id'); client.get('session-key');",
        ),
        (
            "b.py",
            "import httpx\nclient.get('user:1')\nos.environ.get('X')",
        ),
        ("b.rs", "use reqwest;\nfn f() { let v = map.get(\"key\"); }"),
        // Builtins with ORM-like method names.
        (
            "c.js",
            "const o = Object.create(null); const p = Promise.all([]);",
        ),
        // SQL-ish calls whose argument is not SQL.
        (
            "c.py",
            "import sqlite3\ncur.execute(build_query())\ncur.execute('PRAGMA foreign_keys=ON')",
        ),
        // Messaging calls in files without a broker client.
        ("d.py", "producer.send('audit', b'x')"),
        ("d.js", "channel.publish('x');"),
        // Celery-like names without Celery.
        ("e.py", "send_email.delay(1)"),
        // A Next.js default export outside app/ and pages/.
        (
            "src/components/Button.tsx",
            "export default function Button() { return null; }",
        ),
        // React Router objects without the import.
        ("f.ts", "const r = [{ path: '/x', element: null }];"),
    ];
    for (path, src) in cases {
        assert_eq!(brief(path, src), Vec::<String>::new(), "{path}: {src}");
    }
}

#[test]
fn js_fastify() {
    let src = r#"
import type { FastifyInstance } from "fastify";
export async function routes(app: FastifyInstance) {
  app.get("/v1/models", async () => []);
  app.route({ method: "POST", url: "/v1/chat", handler: chat });
  app.register(admin, { prefix: "/admin" });
  reply.send("x");
}
"#;
    insta_like(
        &brief("src/routes.ts", src),
        &[
            "4 route GET /v1/models - Fastify",
            "5 route POST /v1/chat - Fastify",
            "6 mount /admin -> admin",
        ],
    );
}

#[test]
fn js_drizzle_and_orm_gating() {
    let src = r#"
import { eq } from "drizzle-orm";
import { db } from "@/db";
import { orgs, projects } from "@/db/schema";
const rows = await db.select({ id: projects.id }).from(projects).where(eq(projects.orgId, id));
await tx.insert(orgs).values({ name });
await db.update(orgs).set({ name }).where(eq(orgs.id, id));
const tab = Tabs.find((t) => t.id === id);
"#;
    insta_like(
        &brief("src/server/projects.ts", src),
        &[
            "5 data Drizzle read projects",
            "6 data Drizzle write orgs",
            "7 data Drizzle write orgs",
        ],
    );
    // A model call counts when the file imports a model.
    let src = "const Event = require(\"../models/event\");\nawait Event.findById(id);";
    insta_like(&brief("routes/events.js", src), &["2 data ORM read Event"]);
}

#[test]
fn framework_gates_are_imports_not_substrings() {
    // "expression" contains "express"; route-shaped calls still are not routes.
    let src = "const expression = parse(x);\napp.get(\"/x\", handler);";
    assert_eq!(brief("src/a.ts", src), Vec::<String>::new());
    // Paths must look like paths.
    let src = "import express from \"express\";\napp.get(\"title\", handler);";
    assert_eq!(brief("src/b.ts", src), Vec::<String>::new());
}
