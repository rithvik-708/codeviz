import { Router } from "express";
import { prisma } from "../db";

const router = Router();

router.get("/", async (req, res) => {
  res.json({ items: await prisma.cartItem.findMany({ where: { userId: req.query.user } }) });
});

router.delete("/:id", async (req, res) => {
  await prisma.cartItem.delete({ where: { id: req.params.id } });
  res.status(204).end();
});

export default router;
