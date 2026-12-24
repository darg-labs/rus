# rus OpenEnv server. Build from the repository root:
#   docker build -f integrations/openenv/Dockerfile -t rus-openenv .
#   docker run --rm -p 8000:8000 rus-openenv
FROM rust:1-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends python3 python3-venv \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN python3 -m venv /opt/venv && /opt/venv/bin/pip install --no-cache-dir maturin \
    && /opt/venv/bin/pip wheel --no-cache-dir --no-deps -w /wheels ./crates/rus-gym

FROM python:3.12-slim
COPY --from=build /wheels /wheels
COPY integrations/openenv /opt/rus-openenv
RUN pip install --no-cache-dir /wheels/*.whl /opt/rus-openenv \
    && useradd --create-home --uid 1000 rus
USER rus
ENV HOST=0.0.0.0 PORT=8000
EXPOSE 8000
CMD ["rus-openenv-server"]
