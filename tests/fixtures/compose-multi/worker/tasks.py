import os

import psycopg2
from celery import Celery
from openai import OpenAI

app = Celery("worker", broker=os.environ["CELERY_BROKER_URL"])
client = OpenAI()


@app.task
def send_receipt(order_id):
    conn = psycopg2.connect(os.environ["DATABASE_URL"])
    cur = conn.cursor()
    cur.execute("SELECT email, total FROM orders WHERE id = %s", (order_id,))
    text = client.responses.create(model="gpt-5", input="Write a receipt")
    cur.execute("UPDATE orders SET receipt_sent = true WHERE id = %s", (order_id,))
