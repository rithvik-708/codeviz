const express = require("express");
const { Kafka } = require("kafkajs");
const Event = require("../models/event");

const router = express.Router();
const kafka = new Kafka({ brokers: [process.env.KAFKA_BROKER] });
const producer = kafka.producer();

router.get("/", async (req, res) => {
  res.json(await Event.find().limit(50));
});

router.post("/", async (req, res) => {
  const event = await Event.create(req.body);
  await producer.send({ topic: "events.created", messages: [{ value: JSON.stringify(event) }] });
  res.status(201).json(event);
});

module.exports = router;
