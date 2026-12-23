# Real Pi and Antigravity CLI at pinned versions, for tests that run without internet.
# Everything is downloaded here, at build time. No key and no agent config is baked in.
FROM node:24-bookworm-slim@sha256:57701ab7c5e907b8a28c043c4ae5dad66156fc2016bc05602f07d688cf2c0202

ARG PI_VERSION=1.11.0
ARG AGY_VERSION=1.6.3
ARG AGY_SHA256=1896de6a1430d1d3d2441dacba76750fa1c525186acb7bdba4fd1a17d727417d

RUN apt-get update \
 && apt-get install -y --no-install-recommends bash bubblewrap ca-certificates curl git jq netcat-openbsd openssl procps python3 ripgrep util-linux \
 && rm -rf /var/lib/apt/lists/*

RUN npm install -g --ignore-scripts @earendil-works/pi-coding-agent@${PI_VERSION}

RUN curl -fsSL -o /tmp/agy.tgz https://github.com/google-antigravity/antigravity-cli/releases/download/${AGY_VERSION}/agy_cli_linux_x64.tar.gz \
 && echo "${AGY_SHA256}  /tmp/agy.tgz" | sha256sum -c - \
 && mkdir /tmp/agy && tar -xzf /tmp/agy.tgz -C /tmp/agy && ls -lR /tmp/agy \
 && install -m 755 "$(find /tmp/agy -type f -size +10M | head -1)" /usr/local/bin/agy \
 && rm -rf /tmp/agy /tmp/agy.tgz

RUN useradd -m agent && mkdir /workspace && chown agent /workspace
USER agent
WORKDIR /workspace
