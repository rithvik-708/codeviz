package main

import (
	"log"

	"github.com/IBM/sarama"
)

func newProducer() sarama.SyncProducer {
	p, err := sarama.NewSyncProducer([]string{"kafka:9092"}, nil)
	if err != nil {
		log.Fatal(err)
	}
	return p
}

func consumeOrders(c sarama.Consumer) {
	pc, _ := c.ConsumePartition("orders.created", 0, sarama.OffsetNewest)
	for msg := range pc.Messages() {
		log.Printf("order %s", msg.Key)
	}
}
