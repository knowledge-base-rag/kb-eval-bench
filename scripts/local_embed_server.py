#!/usr/bin/env python3
"""Minimal $0 local OpenAI-compatible /v1/embeddings server using sentence-transformers.

Default model: `intfloat/multilingual-e5-small` (384 dimensions, EN + ZH-CN multilingual).
Usage:
    uv run --with sentence-transformers --with fastapi --with uvicorn \
        scripts/local_embed_server.py --port 18090
"""

from __future__ import annotations

import argparse
from typing import Union

import uvicorn
from fastapi import FastAPI
from pydantic import BaseModel
from sentence_transformers import SentenceTransformer


class EmbedRequest(BaseModel):
    model: str = "intfloat/multilingual-e5-small"
    input: Union[str, list[str]]


def create_app(model_name: str) -> FastAPI:
    app = FastAPI(title="kb-eval-bench local embedding server")
    model = SentenceTransformer(model_name)

    @app.get("/health")
    def health() -> dict[str, str]:
        return {"status": "ok", "model": model_name}

    @app.post("/v1/embeddings")
    def embeddings(req: EmbedRequest) -> dict:
        texts = [req.input] if isinstance(req.input, str) else list(req.input)
        vecs = model.encode(texts, normalize_embeddings=True)
        return {
            "object": "list",
            "model": req.model or model_name,
            "data": [
                {
                    "object": "embedding",
                    "index": idx,
                    "embedding": vec.tolist(),
                }
                for idx, vec in enumerate(vecs)
            ],
            "usage": {"prompt_tokens": 0, "total_tokens": 0},
        }

    return app


def main() -> None:
    parser = argparse.ArgumentParser(description="Local OpenAI-compatible embedding server")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=18090)
    parser.add_argument("--model", default="intfloat/multilingual-e5-small")
    args = parser.parse_args()
    app = create_app(args.model)
    uvicorn.run(app, host=args.host, port=args.port, log_level="warning")


if __name__ == "__main__":
    main()
