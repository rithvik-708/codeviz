import { Router } from "express";
import Stripe from "stripe";
import { Kafka } from "kafkajs";
import { prisma } from "../db";

const router = Router();
const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);
const producer = new Kafka({ brokers: [process.env.KAFKA_BROKER!] }).producer();

router.post("/", async (req, res) => {
  const order = await prisma.order.create({ data: { items: req.body.items } });
  await stripe.paymentIntents.create({ amount: order.total, currency: "usd" });
  await producer.send({ topic: "order-created", messages: [{ value: order.id }] });
  res.status(201).json(order);
});

router.get("/:id", async (req, res) => {
  res.json(await prisma.order.findUnique({ where: { id: req.params.id } }));
});

router.delete("/:id", async (req, res) => {
  await prisma.order.update({ where: { id: req.params.id }, data: { status: "cancelled" } });
  res.status(204).end();
});

module.exports = router;
