DATABASES = {
    "default": {
        "ENGINE": "django.db.backends.postgresql",
        "HOST": "db",
        "NAME": "shop",
    }
}
INSTALLED_APPS = ["django.contrib.admin", "rest_framework", "orders"]
