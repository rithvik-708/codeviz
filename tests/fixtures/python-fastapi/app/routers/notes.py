import os

import redis.asyncio as redis
from anthropic import AsyncAnthropic
from fastapi import APIRouter, Depends
from fastapi.security import OAuth2PasswordBearer
from sqlalchemy import select

from app.db import Note, get_session

router = APIRouter(prefix="/notes")
oauth2_scheme = OAuth2PasswordBearer(tokenUrl="token")
cache = redis.from_url(os.environ["REDIS_URL"])
claude = AsyncAnthropic()


@router.get("")
async def list_notes(session=Depends(get_session)):
    result = await session.execute(select(Note))
    return result.scalars().all()


@router.get("/{note_id}")
async def get_note(note_id: int, session=Depends(get_session)):
    cached = await cache.get(f"note:{note_id}")
    if cached:
        return cached
    return await session.get(Note, note_id)


@router.post("/{note_id}/summary")
async def summarize(note_id: int, token: str = Depends(oauth2_scheme)):
    msg = await claude.messages.create(model="claude-haiku-5-5", max_tokens=200, messages=[])
    return {"summary": msg.content}
