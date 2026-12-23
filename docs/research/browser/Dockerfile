# Toolchain, Chrome for Testing, chrome-headless-shell and fonts for the browser spike.
FROM public.ecr.aws/docker/library/rust:1.100.1-slim-trixie

ARG CHROME_VERSION=159.0.8154.112

RUN printf "Acquire::Retries \"5\";\nAcquire::http::Timeout \"20\";\nAcquire::http::Pipeline-Depth \"0\";\n" > /etc/apt/apt.conf.d/80net && apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl unzip bzip2 procps \
      pkg-config cmake ninja-build g++ clang libclang-dev \
      libnss3 libatk-bridge2.0-0t64 libatk1.0-0t64 libcups2t64 libgtk-3-0t64 libgbm1 \
      libasound2t64 libxkbcommon0 libdrm2 libxcomposite1 libxdamage1 libxrandr2 libxss1 \
      libwayland-dev libxkbcommon-dev libegl1 libgl1-mesa-dri mesa-vulkan-drivers \
      fonts-liberation fonts-noto-cjk fonts-noto-color-emoji \
      xvfb xauth dbus pulseaudio \
    && rm -rf /var/lib/apt/lists/*

RUN set -eux; cd /opt; \
    base=https://storage.googleapis.com/chrome-for-testing-public/$CHROME_VERSION/linux64; \
    curl -fsSLO $base/chrome-linux64.zip; \
    curl -fsSLO $base/chrome-headless-shell-linux64.zip; \
    sha256sum *.zip | tee /opt/chrome.sha256; \
    unzip -q chrome-linux64.zip; unzip -q chrome-headless-shell-linux64.zip; rm *.zip; \
    du -sh chrome-linux64 chrome-headless-shell-linux64

RUN useradd -m -u 1000 spike && mkdir -p /work /cargo-target && chown spike:spike /work /cargo-target
ENV CARGO_BUILD_JOBS=4
WORKDIR /work
