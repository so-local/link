"""Serves Qwen3-Embedding-0.6B on loopback as `POST /v1/embeddings`, the
OpenAI-style call memory makes, for the benchmarks run by hand.

The model, revision, and inference settings are the recording's
provenance: last non-padding-token pooling, L2 normalization, at most
512 tokens, and no prefixes added. The caller sends any query
instruction itself. The recording uses float32; the benchmarks use
bfloat16, several times faster on a processor with AMX, whose vectors
agree with float32's to a cosine of 0.9999. Usage:

    python3 serve.py 9188 bfloat16

It needs `torch` and `transformers==4.53.3`, and downloads the pinned
model from Hugging Face on first start.
"""

import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import torch
from transformers import AutoModel, AutoTokenizer

MODEL = "Qwen/Qwen3-Embedding-0.6B"
REVISION = "97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3"
MAX_TOKENS = 512
BATCH = 16
THREADS = 4

torch.set_num_threads(THREADS)
tokenizer = AutoTokenizer.from_pretrained(MODEL, revision=REVISION, padding_side="left")
DTYPE = {"float32": torch.float32, "bfloat16": torch.bfloat16}[sys.argv[2]]
model = AutoModel.from_pretrained(MODEL, revision=REVISION, torch_dtype=DTYPE).eval()


def embed(texts):
    # Shortest first, so each batch pads little; answered in the order asked.
    order = sorted(range(len(texts)), key=lambda i: len(texts[i]))
    out = [None] * len(texts)
    for at in range(0, len(order), BATCH):
        which = order[at : at + BATCH]
        batch = tokenizer(
            [texts[i] for i in which],
            padding=True,
            truncation=True,
            max_length=MAX_TOKENS,
            return_tensors="pt",
        )
        with torch.inference_mode():
            hidden = model(**batch).last_hidden_state
        # Left padding puts every text's last token at the end.
        last = torch.nn.functional.normalize(hidden[:, -1].float(), p=2, dim=1)
        for i, vector in zip(which, last.tolist()):
            out[i] = vector
    return out


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        if self.path != "/v1/embeddings":
            self.send_error(404, "only /v1/embeddings")
            return
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        texts = body["input"]
        if isinstance(texts, str):
            texts = [texts]
        began = time.monotonic()
        vectors = embed(texts)
        tokens = sum(len(tokenizer(t, truncation=True, max_length=MAX_TOKENS)["input_ids"]) for t in texts)
        sys.stderr.write(
            f"embedded {len(texts)} texts, {tokens} tokens, in {time.monotonic() - began:.3f} s\n"
        )
        reply = json.dumps(
            {
                "object": "list",
                "model": body.get("model", MODEL),
                "data": [
                    {"object": "embedding", "index": i, "embedding": v}
                    for i, v in enumerate(vectors)
                ],
                "usage": {"prompt_tokens": tokens, "total_tokens": tokens},
            }
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    port = int(sys.argv[1])
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
