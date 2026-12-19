package main

import (
	"net/http"

	"github.com/IBM/sarama"
	"github.com/gin-gonic/gin"
	"github.com/stripe/stripe-go/v81"
	"github.com/stripe/stripe-go/v81/paymentintent"
	"github.com/stripe/stripe-go/v81/refund"
	"gorm.io/gorm"
)

type Handler struct {
	db       *gorm.DB
	producer sarama.SyncProducer
}

type Payment struct {
	ID       uint
	OrderID  string
	Amount   int64
	IntentID string
}

func (h *Handler) getPayment(c *gin.Context) {
	var p Payment
	if err := h.db.First(&p, c.Param("id")).Error; err != nil {
		c.JSON(http.StatusNotFound, gin.H{"error": "not found"})
		return
	}
	c.JSON(http.StatusOK, p)
}

func (h *Handler) createPayment(c *gin.Context) {
	var p Payment
	if err := c.BindJSON(&p); err != nil {
		return
	}
	intent, err := paymentintent.New(&stripe.PaymentIntentParams{Amount: stripe.Int64(p.Amount)})
	if err != nil {
		c.JSON(http.StatusBadGateway, gin.H{"error": err.Error()})
		return
	}
	p.IntentID = intent.ID
	h.db.Create(&p)
	h.producer.SendMessage(&sarama.ProducerMessage{Topic: "payments.created", Key: sarama.StringEncoder(p.OrderID)})
	c.JSON(http.StatusCreated, p)
}

func (h *Handler) refund(c *gin.Context) {
	var p Payment
	h.db.First(&p, c.Param("id"))
	refund.New(&stripe.RefundParams{PaymentIntent: stripe.String(p.IntentID)})
	h.db.Model(&Payment{}).Where("id = ?", p.ID).Update("refunded", true)
	h.producer.SendMessage(&sarama.ProducerMessage{Topic: "payments.refunded", Key: sarama.StringEncoder(p.OrderID)})
	c.Status(http.StatusAccepted)
}
