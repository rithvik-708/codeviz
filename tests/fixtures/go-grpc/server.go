package main

import (
	"context"

	pb "github.com/acme/inventory/gen/inventory/v1"
	"go.mongodb.org/mongo-driver/bson"
	"go.mongodb.org/mongo-driver/mongo"
)

type server struct {
	pb.UnimplementedInventoryServer
	items *mongo.Collection
}

func newServer() *server {
	client, _ := mongo.Connect(context.Background())
	return &server{items: client.Database("inventory").Collection("items")}
}

func (s *server) Reserve(ctx context.Context, req *pb.ReserveRequest) (*pb.ReserveReply, error) {
	_, err := s.items.UpdateOne(ctx, bson.M{"sku": req.Sku}, bson.M{"$inc": bson.M{"stock": -req.Qty}})
	return &pb.ReserveReply{Ok: err == nil}, err
}
