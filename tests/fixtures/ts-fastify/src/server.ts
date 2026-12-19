import Fastify from "fastify";
import { modelRoutes } from "./routes/models";

const app = Fastify({ logger: true });
app.register(modelRoutes, { prefix: "/v1" });
app.get("/health", async () => ({ ok: true }));
await app.listen({ port: 4000, host: "0.0.0.0" });
