package main

import (
	"database/sql"
	"net/http"

	"github.com/labstack/echo/v4"
	_ "github.com/lib/pq"
	"github.com/redis/go-redis/v9"
)

func main() {
	db, _ := sql.Open("postgres", "postgres://orders@db/orders")
	cache := redis.NewClient(&redis.Options{Addr: "redis:6379"})
	s := &Server{db: db, cache: cache, stock: dialInventory()}

	e := echo.New()
	g := e.Group("/api/orders")
	g.GET("/:id", s.getOrder)
	g.POST("", s.placeOrder)
	e.GET("/healthz", func(c echo.Context) error { return c.String(http.StatusOK, "ok") })
	e.Logger.Fatal(e.Start(":8080"))
}
