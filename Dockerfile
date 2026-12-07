# syntax=docker/dockerfile:1
# lib·rand web app — random media roulette in the browser.
FROM python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    LIBRAND_CONFIG=/config \
    LIBRAND_MEDIA_ROOT=/media \
    LIBRAND_PORT=8765 \
    PUID=568 \
    PGID=568

# Static ffmpeg build (ffprobe is not needed: durations are read from ffmpeg itself).
COPY --from=mwader/static-ffmpeg:7.1 /ffmpeg /usr/local/bin/

# Install exactly the versions pinned in uv.lock (web extra, without the Qt desktop deps).
RUN --mount=from=ghcr.io/astral-sh/uv:0.13.7,source=/uv,target=/bin/uv \
    --mount=type=bind,source=pyproject.toml,target=/tmp/build/pyproject.toml \
    --mount=type=bind,source=uv.lock,target=/tmp/build/uv.lock \
    cd /tmp/build \
    && uv export --frozen --no-dev --extra web --no-hashes --no-emit-project \
        --no-emit-package pyside6 --no-emit-package pyside6-essentials \
        --no-emit-package pyside6-addons --no-emit-package shiboken6 \
        -o /tmp/requirements.txt \
    && uv pip install --system --no-cache -r /tmp/requirements.txt \
    && rm /tmp/requirements.txt

WORKDIR /app
COPY librand /app/librand
COPY --chmod=755 docker/entrypoint.sh /entrypoint.sh

EXPOSE 8765
VOLUME ["/config"]
HEALTHCHECK --interval=60s --timeout=5s --start-period=20s \
    CMD python -c "import os, urllib.request; urllib.request.urlopen('http://127.0.0.1:' + os.environ.get('LIBRAND_PORT', '8765') + '/api/auth', timeout=4)"

ENTRYPOINT ["/entrypoint.sh"]
