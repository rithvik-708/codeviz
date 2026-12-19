import express from "express";
import Stripe from "stripe";
import Redis from "ioredis";
import amqp from "amqplib";
import { PrismaClient } from "@prisma/client";

const app = express();
const prisma = new PrismaClient();
const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);
const redis = new Redis(process.env.REDIS_URL!);

app.get("/api/orders", async (req, res) => {
  res.json(await prisma.order.findMany({ take: 20 }));
});

app.post("/api/orders", async (req, res) => {
  const order = await prisma.order.create({ data: req.body });
  await stripe.paymentIntents.create({ amount: order.total, currency: "usd" });
  const quote = await fetch("https://api.partner-logistics.example.com/v2/quotes", { method: "POST" });
  const ch = await (await amqp.connect(process.env.AMQP_URL!)).createChannel();
  ch.sendToQueue("emails", Buffer.from(JSON.stringify({ orderId: order.id })));
  await redis.del("orders:recent");
  res.status(201).json({ order, quote: await quote.json() });
});

app.listen(8080);
