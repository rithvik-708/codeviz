import redis
import requests
from flask import Blueprint, jsonify
from flask_login import login_required

bp = Blueprint("books", __name__, url_prefix="/books")
cache = redis.Redis(host="cache", port=6379)


@bp.route("/")
def list_books():
    return jsonify(cache.lrange("books", 0, -1))


@bp.route("/<int:book_id>", methods=["GET", "DELETE"])
@login_required
def book(book_id):
    info = requests.get(f"https://openlibrary.org/works/{book_id}.json", timeout=5)
    return jsonify(info.json())
