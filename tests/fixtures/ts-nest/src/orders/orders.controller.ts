import { Body, Controller, Get, Param, Post, UseGuards } from "@nestjs/common";
import { AuthGuard } from "@nestjs/passport";
import { OrdersService } from "./orders.service";

@Controller("orders")
export class OrdersController {
  constructor(private readonly orders: OrdersService) {}

  @Get()
  list() {
    return this.orders.findAll();
  }

  @Get(":id")
  show(@Param("id") id: string) {
    return this.orders.findOne(id);
  }

  @Post()
  @UseGuards(AuthGuard("jwt"))
  create(@Body() body: unknown) {
    return this.orders.create(body);
  }
}
