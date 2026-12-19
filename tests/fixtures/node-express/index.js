const express = require("express");
const mongoose = require("mongoose");
const events = require("./routes/events");

const app = express();
app.use(express.json());
app.use("/events", events);
app.get("/health", (req, res) => res.send("ok"));

mongoose.connect(process.env.MONGO_URL);
app.listen(3000);
