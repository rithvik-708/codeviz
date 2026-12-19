from flask import Flask

from .auth import login_manager
from .books import bp as books_bp


def create_app():
    app = Flask(__name__)
    login_manager.init_app(app)
    app.register_blueprint(books_bp, url_prefix="/api")
    return app
