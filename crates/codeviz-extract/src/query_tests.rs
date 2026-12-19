//! Query tests: one realistic file per framework (positive cases) and the
//! near misses each query must ignore.

use crate::testutil::{brief, brief_plain};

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
    let got = brief_plain("app/main.py", src);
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
    let got = brief_plain("app/views.py", src);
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
    let got = brief_plain("shop/urls.py", src);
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
    let got = brief_plain("shop/views.py", src);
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
    let got = brief_plain("src/server.ts", src);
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
    let got = brief_plain("src/orders.controller.ts", src);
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
    let got = brief_plain("web/app/api/orders/[id]/route.ts", src);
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
    let got = brief_plain("web/pages/api/hello.js", src);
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
    let got = brief_plain("web/app/orders/page.tsx", src);
    insta_like(
        &got,
        &[
            "3 component Orders renders=[] effects=[] calls=[]",
            "3 route PAGE /orders Orders Next.js",
            "4 route PAGE /orders/:id Order React Router",
            "5 route PAGE /settings Settings React Router",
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
    let got = brief_plain("src/main.rs", src);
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
    let got = brief_plain("src/routes.rs", src);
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
        &brief_plain("worker/main.py", py),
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
    let mut got = brief_plain("worker/index.js", js);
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
        &brief_plain("src/main.rs", rs),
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
    let mut got = brief_plain("src/auth.ts", js);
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
        &brief_plain("src/auth.rs", rs),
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
        assert_eq!(
            brief_plain(path, src),
            Vec::<String>::new(),
            "{path}: {src}"
        );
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
        &brief_plain("src/routes.ts", src),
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
        &brief_plain("src/server/projects.ts", src),
        &[
            "5 data Drizzle read projects",
            "6 data Drizzle write orgs",
            "7 data Drizzle write orgs",
        ],
    );
    // A model call counts when the file imports a model.
    let src = "const Event = require(\"../models/event\");\nawait Event.findById(id);";
    insta_like(
        &brief_plain("routes/events.js", src),
        &["2 data ORM read Event"],
    );
}

#[test]
fn framework_gates_are_imports_not_substrings() {
    // "expression" contains "express"; route-shaped calls still are not routes.
    let src = "const expression = parse(x);\napp.get(\"/x\", handler);";
    assert_eq!(brief_plain("src/a.ts", src), Vec::<String>::new());
    // Paths must look like paths.
    let src = "import express from \"express\";\napp.get(\"title\", handler);";
    assert_eq!(brief("src/b.ts", src), Vec::<String>::new());
}

#[test]
fn ui_actions_components_and_navigation() {
    let src = r#"'use client';
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useEffect, useState } from "react";
import { createOrder, getCart } from "@/lib/api";
import * as analytics from "../lib/analytics";
import { CartSummary } from "./cart-summary";

export default function CheckoutPage() {
  const router = useRouter();
  const [cart, setCart] = useState(null);
  useEffect(() => {
    getCart().then(setCart);
  }, []);
  async function handleSubmit(e) {
    e.preventDefault();
    await createOrder(cart);
    analytics.track("order");
    router.push("/orders");
  }
  const helper = () => fetch("/api/never-called-on-render");
  return (
    <form onSubmit={handleSubmit}>
      <CartSummary cart={cart} />
      <Line />
      <button type="submit">Place order</button>
      <button onClick={() => setCart(null)}>Clear</button>
      <button onClick={() => router.push(`/cart/${cart.id}`)}>Edit cart</button>
      <Link href="/orders">My orders</Link>
      <a href="https://example.com">Help</a>
    </form>
  );
}

function Line() {
  return <hr />;
}
"#;
    let got = brief("web/app/checkout/page.tsx", src);
    insta_like(
        &got,
        &[
            "9 fn CheckoutPage effects=[28,29] calls=[getCart@@/lib/api]",
            "9 fn route[9] effects=[] calls=[CheckoutPage]",
            "9 component CheckoutPage renders=[CartSummary@./cart-summary,Line] effects=[29] calls=[getCart@@/lib/api]",
            "9 route PAGE /checkout CheckoutPage Next.js",
            "15 fn handleSubmit effects=[19] calls=[createOrder@@/lib/api,track@../lib/analytics]",
            "19 nav /orders via router.push",
            "21 call http /api/never-called-on-render GET",
            "21 fn helper effects=[21] calls=[]",
            "23 action submit 'Place order' in CheckoutPage handler handleSubmit effects=[19] calls=[createOrder@@/lib/api,track@../lib/analytics]",
            "28 nav /cart/{} via router.push",
            "28 action click 'Edit cart' in CheckoutPage handler - effects=[28] calls=[]",
            "29 nav /orders via Link",
            "35 component Line renders=[] effects=[] calls=[]",
        ],
    );
}

#[test]
fn client_modules_and_server_actions() {
    let api = r#"import axios from "axios";
const API = process.env.NEXT_PUBLIC_API_URL;

export async function listOrders() {
  const res = await fetch(`${API}/api/orders`);
  return res.json();
}

export const api = {
  cancel: (id) => axios.post(`/api/orders/${id}/cancel`),
};
"#;
    insta_like(
        &brief("web/lib/api.ts", api),
        &[
            "4 fn listOrders effects=[5] calls=[]",
            "5 call http {}/api/orders GET",
            "10 fn cancel effects=[10] calls=[]",
            "10 call http /api/orders/{}/cancel POST",
        ],
    );
    let page = r#"import { placeOrder } from "./actions";
export default function NewOrder() {
  return <form action={placeOrder}><button>Order</button></form>;
}
"#;
    insta_like(
        &brief("web/app/new/page.tsx", page),
        &[
            "2 fn route[2] effects=[] calls=[NewOrder]",
            "2 component NewOrder renders=[] effects=[] calls=[]",
            "2 route PAGE /new NewOrder Next.js",
            "3 action submit 'Order' in NewOrder handler placeOrder effects=[] calls=[placeOrder@./actions]",
        ],
    );
}

#[test]
fn route_handlers_link_to_what_they_do() {
    let src = r#"const express = require("express");
const orders = require("../controllers/orders");
const { notify } = require("../services/notify");
const router = express.Router();

router.get("/", orders.list);
router.post("/", async (req, res) => {
  const row = await prisma.order.create({ data: req.body });
  await notify(row);
  res.json(row);
});
router.delete("/:id", remove);

async function remove(req, res) {
  await prisma.order.delete({ where: { id: req.params.id } });
}

module.exports = router;
"#;
    insta_like(
        &brief("api/src/routes/orders.js", src),
        &[
            "6 route GET / orders.list Express",
            "6 fn route[6] effects=[] calls=[list@../controllers/orders]",
            "7 fn route[7] effects=[8] calls=[notify@../services/notify]",
            "7 route POST / - Express",
            "8 data Prisma write order",
            "12 fn route[12] effects=[15] calls=[]",
            "12 route DELETE /:id remove Express",
            "14 fn remove effects=[15] calls=[]",
            "15 data Prisma write order",
        ],
    );
}

#[test]
fn module_clients_count_where_they_are_used() {
    let src = r#"import express from "express";
import Stripe from "stripe";
import Redis from "ioredis";
const stripe = new Stripe(process.env.STRIPE_KEY);
const redis = new Redis(process.env.REDIS_URL);
const app = express();

app.post("/pay", async (req, res) => {
  await stripe.paymentIntents.create({ amount: 100 });
  res.json({});
});
app.get("/health", (req, res) => res.json({ ok: true }));
function bust() {
  return redis.del("k");
}
const boot = fetch("https://config.example.com/boot");
function ready() {
  return boot.then((r) => r.ok);
}
"#;
    insta_like(
        &brief("api/src/index.ts", src),
        &[
            "4 call sdk Stripe -",
            "5 data Redis use -",
            "8 route POST /pay - Express",
            "8 fn route[8] effects=[4] calls=[]",
            "12 route GET /health - Express",
            "13 fn bust effects=[5] calls=[]",
            // One request, not a client: `boot.then` is not a call to it.
            "16 call http https://config.example.com/boot GET",
        ],
    );
}

#[test]
fn mounts_record_where_the_router_comes_from() {
    use crate::testutil::facts;
    use codeviz_core::facts::FactKind;
    let modules = |path: &str, src: &str| -> Vec<String> {
        facts(path, src)
            .into_iter()
            .filter_map(|f| match f.kind {
                FactKind::Mount { prefix, module, .. } => {
                    Some(format!("{prefix} {}", module.unwrap_or_else(|| "-".into())))
                }
                _ => None,
            })
            .collect()
    };
    let express = r#"const express = require("express");
const events = require("./routes/events");
import { adminRouter as admin } from "./routes/admin";
const app = express();
const local = express.Router();
app.use("/events", events);
app.use("/admin", admin);
app.use("/users", require("./routes/users"));
app.use("/local", local);
"#;
    assert_eq!(
        modules("api/index.js", express),
        vec![
            "/events ./routes/events",
            "/admin ./routes/admin",
            "/users ./routes/users",
            "/local -",
        ]
    );
    let fastify = r#"import Fastify from "fastify";
import { modelRoutes } from "./routes/models";
const app = Fastify();
app.register(modelRoutes, { prefix: "/v1" });
"#;
    assert_eq!(
        modules("src/server.ts", fastify),
        vec!["/v1 ./routes/models"]
    );
    let fastapi = r#"from fastapi import FastAPI
from app.routers import notes
from .billing import router as billing_router
app = FastAPI()
app.include_router(notes.router, prefix="/api")
app.include_router(billing_router, prefix="/billing")
"#;
    assert_eq!(
        modules("app/main.py", fastapi),
        vec!["/api app.routers.notes", "/billing .billing.router"]
    );
    let django = r#"from django.urls import include, path
urlpatterns = [path("api/", include("billing.urls"))]
"#;
    assert_eq!(modules("shop/urls.py", django), vec!["api/ billing.urls"]);
}

#[test]
fn imports_are_parsed_per_language() {
    use crate::grammar::Grammar;
    use crate::structure::Imports;
    let parse = |path: &str, src: &str| {
        let g = Grammar::for_path(path).unwrap();
        let mut p = tree_sitter::Parser::new();
        p.set_language(&g.language()).unwrap();
        let tree = p.parse(src, None).unwrap();
        Imports::collect(tree.root_node(), src.as_bytes())
    };
    let js = parse(
        "a.ts",
        "import d, { a as b, c } from './m';\nimport * as ns from '@/n';\nconst { x, y: z } = require('./r');\n",
    );
    assert_eq!(js.names(), 6);
    assert_eq!(js.get("b").unwrap().name.as_deref(), Some("a"));
    assert_eq!(js.get("d").unwrap().name, None);
    assert_eq!(js.get("ns").unwrap().module, "@/n");
    assert_eq!(js.get("z").unwrap().name.as_deref(), Some("y"));
    let py = parse(
        "a.py",
        "import os.path\nimport app.x as ax\nfrom .models import Order as O\nfrom app import services\n",
    );
    assert_eq!(py.get("os").unwrap().module, "os");
    assert_eq!(py.get("ax").unwrap().module, "app.x");
    assert_eq!(py.get("O").unwrap().module, ".models.Order");
    assert_eq!(py.get("services").unwrap().module, "app.services");
}

#[test]
fn go_gin() {
    let src = r#"package main

import (
	"database/sql"
	"net/http"

	"github.com/IBM/sarama"
	"github.com/gin-gonic/gin"
	"github.com/golang-jwt/jwt/v5"
	"github.com/stripe/stripe-go/v81/paymentintent"
	"gorm.io/gorm"
)

type Handler struct{ db *gorm.DB; producer sarama.SyncProducer }

func main() {
	r := gin.Default()
	api := r.Group("/api")
	v1 := api.Group("/v1")
	h := &Handler{}
	v1.GET("/orders/:id", h.getOrder)
	v1.POST("/orders", h.createOrder)
	v1.DELETE("/orders/:id", func(c *gin.Context) { db.Delete(&Order{}, c.Param("id")) })
	r.GET("/health", func(c *gin.Context) { c.String(http.StatusOK, "ok") })
	r.Run(":8080")
}

func (h *Handler) getOrder(c *gin.Context) {
	var o Order
	h.db.First(&o, c.Param("id"))
	rows, _ := db.Query(`SELECT id FROM payments WHERE order_id = $1`, o.ID)
	_ = rows
}

func (h *Handler) createOrder(c *gin.Context) {
	o := Order{}
	h.db.Create(&o)
	h.producer.SendMessage(&sarama.ProducerMessage{Topic: "orders.created", Value: nil})
	paymentintent.New(&stripe.PaymentIntentParams{})
	notify(o)
}

func notify(o Order) {
	http.Post("http://notifications:8080/send", "application/json", nil)
}

func auth(t string) { jwt.Parse(t, nil) }

func nearMisses(c *gin.Context) {
	c.GET("not a route")
	m := map[string]int{}
	_ = m
	c.Get("user")
}
"#;
    assert_eq!(
        brief("main.go", src),
        vec![
            // main's inline DELETE handler is inside main.
            "16 fn main effects=[23] calls=[]",
            "21 route GET /api/v1/orders/:id h.getOrder Gin",
            "21 fn route[21] effects=[30,31] calls=[]",
            "22 fn route[22] effects=[37,38,39,44] calls=[]",
            "22 route POST /api/v1/orders h.createOrder Gin",
            "23 fn route[23] effects=[23] calls=[]",
            "23 data GORM write Order",
            "23 route DELETE /api/v1/orders/:id - Gin",
            "24 route GET /health - Gin",
            "28 fn getOrder effects=[30,31] calls=[]",
            "30 data GORM read -",
            "31 data SQL read payments",
            "35 fn createOrder effects=[37,38,39] calls=[]",
            "37 data GORM write -",
            "38 msg Kafka produce orders.created",
            "39 call sdk Stripe -",
            "43 fn notify effects=[44] calls=[]",
            "44 call http http://notifications:8080/send POST",
            "47 auth JWT Parse",
        ]
    );
}

#[test]
fn go_routes_link_to_the_package() {
    // Handlers in a sibling file of the package: the route names them, the
    // workflow resolves them in the same directory.
    let src = r#"package main

import (
	"github.com/acme/shop/handlers"
	"github.com/gin-gonic/gin"
)

func main() {
	r := gin.Default()
	h := &Handler{}
	r.GET("/payments/:id", h.getPayment)
	r.POST("/payments", func(c *gin.Context) { createPayment(c, len("x")) })
	r.GET("/orders", handlers.ListOrders)
}
"#;
    assert_eq!(
        brief("main.go", src),
        vec![
            "11 route GET /payments/:id h.getPayment Gin",
            "11 fn route[11] effects=[] calls=[getPayment@.]",
            "12 fn route[12] effects=[] calls=[createPayment@.]",
            "12 route POST /payments - Gin",
            // Another package's handler is not looked up in this one.
            "13 route GET /orders handlers.ListOrders Gin",
        ]
    );
}

#[test]
fn go_echo_chi_nethttp_grpc() {
    let echo = r#"package main
import "github.com/labstack/echo/v4"
func main() {
	e := echo.New()
	g := e.Group("/api")
	g.GET("/orders/:id", getOrder)
	g.POST("/orders", createOrder, middleware.JWT(key))
	g.GET("", listOrders)
	e.GET("not-a-route")
}
"#;
    assert_eq!(
        brief_plain("main.go", echo),
        vec![
            "6 route GET /api/orders/:id getOrder Echo",
            "7 route POST /api/orders createOrder Echo",
            "8 route GET /api listOrders Echo",
        ]
    );

    let chi = r#"package main
import (
	"net/http"
	"github.com/go-chi/chi/v5"
)
func routes() http.Handler {
	r := chi.NewRouter()
	r.Route("/api", func(r chi.Router) {
		r.Get("/orders/{id}", getOrder)
		r.Post("/orders", createOrder)
	})
	r.Get("/health", health)
	r.Mount("/admin", adminRouter())
	return r
}
"#;
    assert_eq!(
        brief_plain("routes.go", chi),
        vec![
            "9 route GET /api/orders/{id} getOrder Chi",
            "10 route POST /api/orders createOrder Chi",
            "12 route GET /health health Chi",
            "13 mount /admin -> adminRouter()",
        ]
    );

    let mux = r#"package main
import "net/http"
func main() {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /orders/{id}", getOrder)
	mux.HandleFunc("/health", health)
	resp, _ := http.Get("http://inventory:8080/items")
	req, _ := http.NewRequest("PUT", "http://inventory:8080/items/1", nil)
	req2, _ := http.NewRequestWithContext(ctx, http.MethodDelete, "http://inventory:8080/items/1", nil)
	http.Get(url)
}
"#;
    assert_eq!(
        brief_plain("main.go", mux),
        vec![
            "5 route GET /orders/{id} getOrder net/http",
            "6 route ANY /health health net/http",
            "7 call http http://inventory:8080/items GET",
            "8 call http http://inventory:8080/items/1 PUT",
            "9 call http http://inventory:8080/items/1 DELETE",
        ]
    );

    let grpc = r#"package main
import (
	"google.golang.org/grpc"
	pb "github.com/acme/orders/gen"
)
func main() {
	s := grpc.NewServer()
	pb.RegisterOrdersServer(s, &server{})
	conn, _ := grpc.NewClient("inventory:50051", grpc.WithInsecure())
	inv := pb.NewInventoryClient(conn)
}
"#;
    assert_eq!(
        brief_plain("main.go", grpc),
        vec![
            "8 route RPC /Orders - gRPC",
            "9 call grpc inventory:50051 -",
        ]
    );
}

#[test]
fn go_messaging_and_stores() {
    let src = r#"package worker
import (
	"github.com/segmentio/kafka-go"
	"github.com/nats-io/nats.go"
	"github.com/redis/go-redis/v9"
	"go.mongodb.org/mongo-driver/mongo"
	amqp "github.com/rabbitmq/amqp091-go"
)
func run() {
	w := &kafka.Writer{Addr: kafka.TCP("kafka:9092"), Topic: "payments.done"}
	r := kafka.NewReader(kafka.ReaderConfig{Brokers: b, Topic: "orders.created"})
	nc.Publish("audit.log", data)
	nc.Subscribe("orders.*", func(m *nats.Msg) {})
	rdb := redis.NewClient(&redis.Options{Addr: "cache:6379"})
	coll := client.Database("shop").Collection("orders")
	ch.PublishWithContext(ctx, "events", "order.shipped", false, false, msg)
	ch.Consume("emails", "", true, false, false, false, nil)
	_, _ = db.ExecContext(ctx, "INSERT INTO audit (msg) VALUES ($1)", m)
	coll.InsertOne(ctx, o)
	coll.FindOne(ctx, bson.M{"id": id})
	s.items.UpdateOne(ctx, f, u)
}
"#;
    assert_eq!(
        brief_plain("worker.go", src),
        vec![
            "10 msg Kafka produce payments.done",
            "11 msg Kafka consume orders.created",
            "12 msg NATS produce audit.log",
            "13 msg NATS consume orders.*",
            "14 data Redis use -",
            "15 data MongoDB use orders",
            "16 msg RabbitMQ produce order.shipped",
            "17 msg RabbitMQ consume emails",
            "18 data SQL write audit",
            "19 data MongoDB write -",
            "20 data MongoDB read -",
            "21 data MongoDB write -",
        ]
    );
}

#[test]
fn java_spring() {
    let java = r#"package com.acme.orders;

import org.springframework.web.bind.annotation.*;
import org.springframework.kafka.core.KafkaTemplate;
import org.springframework.web.client.RestTemplate;
import org.springframework.jdbc.core.JdbcTemplate;

@RestController
@RequestMapping("/api/orders")
public class OrdersController {
    private final OrderRepository orderRepository;
    private final KafkaTemplate<String, String> kafkaTemplate;
    private final RestTemplate restTemplate;

    @GetMapping("/{id}")
    @PreAuthorize("hasRole('USER')")
    public Order get(@PathVariable Long id) {
        return orderRepository.findById(id).orElseThrow();
    }

    @PostMapping
    public Order create(@RequestBody Order o) {
        Order saved = orderRepository.save(o);
        kafkaTemplate.send("orders.created", saved.getId().toString());
        notifyShipping(saved);
        return saved;
    }

    @RequestMapping(value = "/{id}/cancel", method = RequestMethod.PUT)
    public void cancel(@PathVariable Long id) {
        jdbcTemplate.update("UPDATE orders SET status = 'cancelled' WHERE id = ?", id);
    }

    @DeleteMapping(path = "/{id}")
    public void delete(@PathVariable Long id) { orderRepository.deleteById(id); }

    private void notifyShipping(Order o) {
        restTemplate.postForObject("http://shipping:8080/shipments", o, Void.class);
    }

    @KafkaListener(topics = {"payments.done", "payments.failed"})
    public void onPayment(String msg) {}
}

interface OrderRepository extends JpaRepository<Order, Long> {}
"#;
    assert_eq!(
        brief("src/main/java/com/acme/orders/OrdersController.java", java),
        vec![
            "15 route GET /api/orders/{id} get Spring",
            "15 fn get effects=[18] calls=[]",
            "15 fn route[15] effects=[18] calls=[]",
            "16 auth Spring Security hasRole('USER')",
            "18 data Spring Data read -",
            "21 fn create effects=[23,24] calls=[]",
            // The private helper's call counts for the route.
            "21 fn route[21] effects=[23,24,38] calls=[]",
            "21 route POST /api/orders create Spring",
            "23 data Spring Data write -",
            "24 msg Kafka produce orders.created",
            "29 route PUT /api/orders/{id}/cancel cancel Spring",
            "29 fn route[29] effects=[31] calls=[]",
            "29 fn cancel effects=[31] calls=[]",
            "31 data SQL write orders",
            "34 fn route[34] effects=[35] calls=[]",
            "34 fn delete effects=[35] calls=[]",
            "34 route DELETE /api/orders/{id} delete Spring",
            "35 data Spring Data write -",
            "37 fn notifyShipping effects=[38] calls=[]",
            "38 call http http://shipping:8080/shipments POST",
            "41 fn onPayment effects=[41] calls=[]",
            "41 msg Kafka consume payments.done",
            "45 data JPA use Order",
        ]
    );
}

#[test]
fn kotlin_spring() {
    let kt = r#"package com.acme.billing

import org.springframework.web.bind.annotation.*
import org.springframework.kafka.core.KafkaTemplate
import org.springframework.web.reactive.function.client.WebClient

@RestController
@RequestMapping("/api/invoices")
class InvoiceController(
    private val invoiceRepository: InvoiceRepository,
    private val kafkaTemplate: KafkaTemplate<String, String>,
    private val webClient: WebClient,
) {
    @GetMapping("/{id}")
    fun get(@PathVariable id: Long): Invoice = invoiceRepository.findById(id).orElseThrow()

    @PostMapping
    @PreAuthorize("hasRole('ADMIN')")
    fun create(@RequestBody i: Invoice): Invoice {
        val saved = invoiceRepository.save(i)
        kafkaTemplate.send("invoices.created", "${saved.id}")
        charge(saved)
        return saved
    }

    private fun charge(i: Invoice) {
        webClient.post().uri("http://payments:8080/charges").retrieve()
    }

    @KafkaListener(topics = ["orders.created"])
    fun onOrder(msg: String) {}
}

interface InvoiceRepository : JpaRepository<Invoice, Long>
"#;
    assert_eq!(
        brief("src/main/kotlin/com/acme/billing/InvoiceController.kt", kt),
        vec![
            "14 fn route[14] effects=[15] calls=[]",
            "14 fn get effects=[15] calls=[]",
            "14 route GET /api/invoices/{id} get Spring",
            "15 data Spring Data read -",
            "17 fn create effects=[20,21] calls=[]",
            "17 route POST /api/invoices create Spring",
            "17 fn route[17] effects=[20,21,27] calls=[]",
            "18 auth Spring Security hasRole('ADMIN')",
            "20 data Spring Data write -",
            "21 msg Kafka produce invoices.created",
            "26 fn charge effects=[27] calls=[]",
            "27 call http http://payments:8080/charges POST",
            "30 msg Kafka consume orders.created",
            "30 fn onOrder effects=[30] calls=[]",
            "34 data JPA use Invoice",
        ]
    );
}

#[test]
fn spring_near_misses() {
    // No Spring import: annotations with the same names do nothing; a
    // `send` without KafkaTemplate in the file is not Kafka.
    let java = r#"package x;
class A {
    @GetMapping("/x")
    void a() { mailer.send("hello"); }
    void b() { list.save(x); cache.find(y); }
}
"#;
    assert!(
        brief("A.java", java).is_empty(),
        "{:?}",
        brief("A.java", java)
    );
}
