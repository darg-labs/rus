#!/usr/bin/env python3
"""Record the registry digests of the Ollama model tags this repo uses.

A tag such as ``gpt-oss:120b`` can be re-pointed at new weights at any time.
This script asks the public Ollama registry what each tag points to today and
writes, per tag, the manifest SHA256 (its first 12 hex digits are the ID that
``ollama list`` shows) and the SHA256 and size of the model-weights layer.

    python3 tools/pin_ollama_models.py gpt-oss:20b gpt-oss:120b > receipts/models/ollama-<date>.json

Scope: this pins the weights you get with ``ollama pull``. Hosted Ollama Cloud
inference cannot be pinned this way: the provider may serve a different build
or quantisation under the same tag. A run is reproducible only if it used a
local model whose ``ollama list`` ID matches ``manifest_id`` below.
"""

import datetime
import hashlib
import json
import sys
import urllib.request

REGISTRY = "https://registry.ollama.ai/v2/library"
ACCEPT = "application/vnd.docker.distribution.manifest.v2+json"


def pin(tag: str) -> dict:
    name, _, version = tag.partition(":")
    req = urllib.request.Request(f"{REGISTRY}/{name}/manifests/{version or 'latest'}",
                                 headers={"Accept": ACCEPT, "User-Agent": "pin-ollama-models"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        raw = resp.read()
    manifest = json.loads(raw)
    model = [layer for layer in manifest["layers"] if layer["mediaType"].endswith(".model")]
    digest = hashlib.sha256(raw).hexdigest()
    return {
        "tag": tag,
        "manifest_sha256": digest,
        "manifest_id": digest[:12],
        "model_layer_sha256": model[0]["digest"].removeprefix("sha256:") if model else None,
        "model_layer_bytes": model[0]["size"] if model else None,
    }


def main() -> None:
    tags = sys.argv[1:]
    if not tags:
        sys.exit(__doc__)
    out = {
        "retrieved_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "registry": REGISTRY,
        "note": "Pins `ollama pull` weights only; hosted Ollama Cloud inference is not pinnable.",
        "models": [pin(t) for t in tags],
    }
    json.dump(out, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
