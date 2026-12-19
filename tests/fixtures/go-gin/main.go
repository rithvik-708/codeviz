package main

import (
	"log"

	"github.com/gin-gonic/gin"
	"gorm.io/driver/postgres"
	"gorm.io/gorm"
)

func main() {
	db, err := gorm.Open(postgres.Open("host=db user=payments dbname=payments"), &gorm.Config{})
	if err != nil {
		log.Fatal(err)
	}
	h := &Handler{db: db, producer: newProducer()}

	r := gin.Default()
	api := r.Group("/api")
	v1 := api.Group("/v1")
	v1.GET("/payments/:id", h.getPayment)
	v1.POST("/payments", h.createPayment)
	v1.POST("/payments/:id/refund", h.refund)
	r.GET("/healthz", func(c *gin.Context) { c.String(200, "ok") })
	log.Fatal(r.Run(":8080"))
}
