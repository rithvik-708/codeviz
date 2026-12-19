import type { FastifyInstance } from "fastify";
import OpenAI from "openai";
import postgres from "postgres";

const sql = postgres(process.env.DATABASE_URL!);
const openai = new OpenAI();

export async function modelRoutes(app: FastifyInstance) {
  app.get("/models", async () => sql`select id, name from models order by id`);
  app.route({
    method: "POST",
    url: "/chat/completions",
    handler: async (req) => openai.chat.completions.create(req.body as never),
  });
}
