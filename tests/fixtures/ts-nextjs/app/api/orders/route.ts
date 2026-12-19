import { NextResponse } from "next/server";
import { prisma } from "../../../lib/db";

export async function GET() {
  return NextResponse.json(await prisma.order.findMany());
}

export async function POST(req: Request) {
  const order = await prisma.order.create({ data: await req.json() });
  return NextResponse.json(order, { status: 201 });
}
