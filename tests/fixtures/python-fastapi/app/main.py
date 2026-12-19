from fastapi import FastAPI

from app.routers import notes

app = FastAPI(title="Notes")
app.include_router(notes.router, prefix="/api")


@app.get("/health")
def health():
    return {"ok": True}
