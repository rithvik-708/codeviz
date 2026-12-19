package main

import (
	"context"
	"database/sql"
	"net/http"

	"github.com/labstack/echo/v4"
	"github.com/redis/go-redis/v9"
	"google.golang.org/grpc"
	"google.golang.org/grpc/credentials/insecure"
)

type Server struct {
	db    *sql.DB
	cache *redis.Client
	stock *grpc.ClientConn
}

func dialInventory() *grpc.ClientConn {
	conn, _ := grpc.NewClient("inventory:50051", grpc.WithTransportCredentials(insecure.NewCredentials()))
	return conn
}

func (s *Server) getOrder(c echo.Context) error {
	var total int64
	row := s.db.QueryRowContext(c.Request().Context(), `SELECT total FROM orders WHERE id = $1`, c.Param("id"))
	if err := row.Scan(&total); err != nil {
		return c.NoContent(http.StatusNotFound)
	}
	return c.JSON(http.StatusOK, map[string]int64{"total": total})
}

func (s *Server) placeOrder(c echo.Context) error {
	ctx := context.Background()
	if _, err := s.db.ExecContext(ctx, `INSERT INTO orders (total) VALUES ($1)`, 0); err != nil {
		return err
	}
	return c.NoContent(http.StatusCreated)
}
