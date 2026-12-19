package main

import (
	"log"
	"net"

	pb "github.com/acme/inventory/gen/inventory/v1"
	"google.golang.org/grpc"
)

func main() {
	lis, err := net.Listen("tcp", ":50051")
	if err != nil {
		log.Fatal(err)
	}
	s := grpc.NewServer()
	pb.RegisterInventoryServer(s, newServer())
	log.Fatal(s.Serve(lis))
}
