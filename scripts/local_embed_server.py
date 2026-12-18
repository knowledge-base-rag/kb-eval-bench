#!/usr/bin/env python3
"""Minimal $0 local OpenAI-compatible /v1/embeddings server using sentence-transformers.

Default model: `intfloat/multilingual-e5-small` (384 dimensions, EN + ZH-CN multilingual).
Usage:
    uv run --with sentence-transformers --with fastapi --with uvicorn \
        scripts/local_embed_server.py --port 18090
"""

from __future__ import annotations

import argparse
import threading
from typing import Union

import uvicorn
from fastapi import FastAPI
from pydantic import BaseModel
from sentence_transformers import SentenceTransformer


class EmbedRequest(BaseModel):
    model: str = "intfloat/multilingual-e5-small"
    input: Union[str, list[str]]


def resolve_device(requested: str) -> str:
    if requested != "auto":
        return requested
    try:
        import torch

        if torch.cuda.is_available():
            return "cuda"
        if getattr(torch.backends, "mps", None) is not None and torch.backends.mps.is_available():
            return "mps"
    except Exception:
        pass
    return "cpu"


def create_app(model_name: str, device: str, batch_size: int) -> FastAPI:
    app = FastAPI(title="kb-eval-bench local embedding server")
    resolved_device = resolve_device(device)
    model = SentenceTransformer(model_name, device=resolved_device)
    encode_lock = threading.Lock()

    @app.get("/health")
    def health() -> dict[str, str]:
        return {"status": "ok", "model": model_name, "device": resolved_device}

    @app.post("/v1/embeddings")
    def embeddings(req: EmbedRequest) -> dict:
        texts = [req.input] if isinstance(req.input, str) else list(req.input)
        with encode_lock:
            vecs = model.encode(
                texts,
                batch_size=batch_size,
                normalize_embeddings=True,
                show_progress_bar=False,
            )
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
    parser.add_argument("--device", default="auto", choices=["auto", "mps", "cuda", "cpu"])
    parser.add_argument("--batch-size", type=int, default=128)
    args = parser.parse_args()
    app = create_app(args.model, args.device, args.batch_size)
    uvicorn.run(app, host=args.host, port=args.port, log_level="warning")


if __name__ == "__main__":
    main()
