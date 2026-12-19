import type { Request, Response } from "express";
import jwt from "jsonwebtoken";
import { prisma } from "./db";

export async function login(req: Request, res: Response) {
  const user = await prisma.user.findUnique({ where: { email: req.body.email } });
  if (!user) {
    return res.status(401).end();
  }
  res.json({ token: jwt.sign({ sub: user.id }, process.env.JWT_SECRET!) });
}
