import os

import psycopg
import redis
from fastapi import FastAPI

app = FastAPI()
db = psycopg.connect(os.environ["DATABASE_URL"])
cache = redis.Redis.from_url(os.environ["REDIS_URL"])


@app.get("/products/{product_id}")
def get_product(product_id: int):
    cached = cache.get(f"product:{product_id}")
    if cached:
        return cached
    return db.execute("SELECT id, name FROM products WHERE id = %s", (product_id,)).fetchone()
