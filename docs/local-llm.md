# Running the LLM demos on a local model

The GROUND demo (`rus-neuroplan`, `ground_demo`) and the NL→Shield demo
(`rus-rl`, `nl_to_shield_demo`) talk to an LLM through
[`OllamaProvider`](../crates/rus-reasoning/src/provider/ollama.rs), which
speaks the OpenAI-compatible `POST /v1/chat/completions` API with tool calls.
The README's default is Ollama Cloud, which needs an account key and whose
hosted tags the provider can change. This page gives two local paths that
need no key and pin the weights. CPU is enough.

## Pinned model

| | |
|---|---|
| Model | Qwen2.5-3B-Instruct, `Q4_K_M` GGUF |
| Source | [`Qwen/Qwen2.5-3B-Instruct-GGUF`](https://huggingface.co/Qwen/Qwen2.5-3B-Instruct-GGUF), file `qwen2.5-3b-instruct-q4_k_m.gguf` |
| Hugging Face revision | `7dabda4d13d513e3e842b20f0d435c732f172cbe` |
| SHA-256 | `626b4a6678b86442240e33df819e00132d3ba7dddfe1cdc4fbb18e0a9615c62d` |
| Size | 2,104,932,768 bytes |
| Licence | Qwen Research Licence (see the model card); the weights are not redistributed here |

```bash
mkdir -p models && cd models
curl -L -o qwen2.5-3b-instruct-q4_k_m.gguf \
  https://huggingface.co/Qwen/Qwen2.5-3B-Instruct-GGUF/resolve/7dabda4d13d513e3e842b20f0d435c732f172cbe/qwen2.5-3b-instruct-q4_k_m.gguf
echo "626b4a6678b86442240e33df819e00132d3ba7dddfe1cdc4fbb18e0a9615c62d  qwen2.5-3b-instruct-q4_k_m.gguf" | sha256sum -c
cd ..
```

## Path A: llama.cpp `llama-server` (recommended)

Tested with the llama.cpp release build `b13171` (prebuilt Ubuntu x64 CPU
binaries from the llama.cpp releases page). `--jinja` enables the model's
chat template, which tool calls need.

```bash
llama-server -m models/qwen2.5-3b-instruct-q4_k_m.gguf \
  --host 127.0.0.1 --port 8093 -t 8 -c 8192 -np 1 --jinja --seed 0 --temp 0 &

pip install clingo==5.8.3          # the solver; tools/clingo wraps it as a CLI
export CLINGO_PATH="$PWD/tools/clingo"
export OLLAMA_BASE_URL=http://127.0.0.1:8093   # no /v1: the provider adds it
export OLLAMA_API_KEY=                          # empty: no auth header is sent
export OLLAMA_MODEL=qwen2.5-3b-instruct-q4_k_m  # llama-server serves one model and ignores the name
cargo run --release -p rus-neuroplan --example ground_demo
```

Stop the server afterwards (`kill %1`, or the PID `llama-server` printed).

## Path B: a local Ollama daemon

```bash
ollama pull qwen2.5:3b-instruct-q4_K_M
export OLLAMA_BASE_URL=http://127.0.0.1:11434 OLLAMA_API_KEY= OLLAMA_MODEL=qwen2.5:3b-instruct-q4_K_M
cargo run --release -p rus-neuroplan --example ground_demo
```

Ollama's registry tag is not the same artefact as the GGUF above; record its
digest with `python3 tools/pin_ollama_models.py qwen2.5:3b-instruct-q4_K_M`.
Path B has not been run for the receipt below.

## Receipt

[`receipts/llm/ground_demo-local-qwen2.5-3b-2026-12-21.log`](../receipts/llm/ground_demo-local-qwen2.5-3b-2026-12-21.log):
Path A, the pinned model above, llama.cpp build 13171, 8 CPU threads on a
shared 12th Gen Intel Core i9-12950HX, 2026-12-21.

- The pipeline ran end to end with no network access and no key: 5 LLM
  calls (tool calls parsed every time), 6 solver calls, 147 s wall clock.
- **It did not find a plan.** The 3B model wrote contradictory goals every
  time (`on(a,b)` together with `ontable(a)`), Clingo answered UNSAT, and
  after 4 conflict-guided repairs GROUND stopped with `UnsolvedUnsat`. It
  returned no plan rather than an invalid one.

## What this does and does not show

- It shows the GROUND pipeline (formalisation by tool call, grounding check,
  Clingo, plan validation) runs end to end against a local, pinned model with
  no network access and no key.
- It is one run of one task, not a baseline. The GROUND baseline matrix in
  [`rus-bench`](../crates/rus-bench/README.md) was run on hosted models and
  its run files are not public; a local-model matrix has not been run.
- Generation is not bit-reproducible across llama.cpp builds, thread counts or
  CPUs even with `--temp 0`, so a re-run may take a different path.
