const { Kafka } = require("kafkajs");

const consumer = new Kafka({ brokers: [process.env.KAFKA_BROKER] }).consumer({ groupId: "audit" });

async function run() {
  await consumer.subscribe({ topic: "events.created" });
  await consumer.run({ eachMessage: async ({ message }) => console.log(message.value) });
}

run();
