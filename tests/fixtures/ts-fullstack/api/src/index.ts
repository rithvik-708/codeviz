import express from "express";
import cart from "./routes/cart";
import { login } from "./auth";

const app = express();
app.use(express.json());

app.use("/api/orders", require("./routes/orders"));
app.use("/api/cart", cart);
app.post("/api/auth/login", login);

app.listen(8080);
