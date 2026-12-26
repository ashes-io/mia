# Everything mia needs to be built and tested without a network.
# Downloads happen here only. No key and no agent configuration is baked in.
FROM public.ecr.aws/docker/library/node:24-trixie-slim AS node

FROM public.ecr.aws/docker/library/rust:1.100.1-slim-trixie

# Build: a C toolchain, Fontconfig, and the X11 and Wayland client libraries GPUI links.
# Run: Mesa's software Vulkan, a virtual display with a window manager, tools that type,
# click and capture, CJK and emoji fonts, and fcitx5 to type Chinese.
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential clang cmake pkg-config git ca-certificates curl patch rsync \
      libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
      libxcb1-dev libx11-xcb-dev libxcb-randr0-dev libxcb-xfixes0-dev \
      libvulkan1 mesa-vulkan-drivers \
      xvfb xauth openbox xdotool xclip x11-utils x11-xkb-utils x11-xserver-utils imagemagick \
      fonts-noto-core fonts-noto-mono fonts-noto-cjk fonts-noto-color-emoji fonts-dejavu-core \
      dbus dbus-x11 fcitx5 fcitx5-chinese-addons \
      procps ripgrep jq vim htop less \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy

# The real agent CLIs, at the versions their adapters are tested against.
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && npm install --global --no-fund --no-audit \
      @anthropic-ai/claude-code@2.1.357 \
      @openai/codex@0.180.0 \
    && npm install --global --no-fund --no-audit --ignore-scripts \
      @earendil-works/pi-coding-agent@1.11.0
RUN curl -fsSL -o /tmp/agy.tgz https://github.com/google-antigravity/antigravity-cli/releases/download/1.6.3/agy_cli_linux_x64.tar.gz \
    && echo "1896de6a1430d1d3d2441dacba76750fa1c525186acb7bdba4fd1a17d727417d  /tmp/agy.tgz" | sha256sum --check - \
    && mkdir /tmp/agy && tar -xzf /tmp/agy.tgz -C /tmp/agy \
    && install -m 755 "$(find /tmp/agy -type f -size +10M | head -1)" /usr/local/bin/agy \
    && rm -r /tmp/agy /tmp/agy.tgz
RUN curl -fsSL -o /tmp/opencode.tgz https://github.com/anomalyco/opencode/releases/download/v2.6.7/opencode-linux-x64.tar.gz \
    && echo "528ca8f31e1260ac12e3a1898227637fec5254fd0286f0b56dbe740b8ba87217  /tmp/opencode.tgz" | sha256sum --check - \
    && tar -xzf /tmp/opencode.tgz -C /usr/local/bin opencode \
    && chmod 755 /usr/local/bin/opencode \
    && rm /tmp/opencode.tgz
RUN claude --version && codex --version && pi --version && agy --version && opencode --version

# A real system keyring to store keys in. Only its daemon is wanted, so the packages are unpacked
# without the desktop that installing them would bring along.
RUN apt-get update && mkdir /tmp/keyring && cd /tmp/keyring \
    && apt-get download gnome-keyring libgck-1-0 libgcr-base-3-1 libgcrypt20 libgpg-error0 \
    && for package in *.deb; do dpkg-deb --extract "$package" /; done \
    && rm -r /tmp/keyring /var/lib/apt/lists/* && gnome-keyring-daemon --version

# The real GitHub CLI. It talks to a server of the tests' own.
RUN curl -fsSL -o /tmp/gh.tgz https://github.com/cli/cli/releases/download/v2.108.0/gh_2.108.0_linux_amd64.tar.gz \
    && echo "09e70fd99387e52be0194131aafbac111d3404970ccc0a936f77654bba5f691e  /tmp/gh.tgz" | sha256sum --check - \
    && tar -xzf /tmp/gh.tgz -C /usr/local/bin --strip-components=2 gh_2.108.0_linux_amd64/bin/gh \
    && rm /tmp/gh.tgz \
    && gh --version

# Some systems, such as those with ananicy, let whatever is started by the name `node` use the disk
# only when nobody else wants it. While something is being built, an agent then needs a minute to
# start instead of half a second. So Codex and Pi start here without that name.
RUN cd /usr/local/bin \
    && ln -sf ../lib/node_modules/@openai/codex/node_modules/@openai/codex-*/vendor/*/bin/codex codex \
    && ln node javascript \
    && sed -i '1s|.*|#!/usr/local/bin/javascript|' "$(readlink -f pi)" \
    && codex --version && pi --version

# A Wayland desktop that needs no graphics card.
RUN apt-get update && apt-get install -y --no-install-recommends sway \
    && rm -rf /var/lib/apt/lists/* && sway --version

# Draws mia's icon in every size, and checks what a desktop and a software centre read about mia.
RUN apt-get update && apt-get install -y --no-install-recommends \
      librsvg2-bin desktop-file-utils appstream \
    && rm -rf /var/lib/apt/lists/*

# Packs mia for Arch Linux. makepkg stops without a word where pacman is missing, and asks it what
# is installed; checking pacman's database makes it first.
RUN apt-get update && apt-get install -y --no-install-recommends \
      makepkg pacman-package-manager libarchive-tools zstd \
    && rm -rf /var/lib/apt/lists/* && pacman --database --check

# The browser that mia drives, as if it were installed, and the libraries it links or looks for.
RUN apt-get update && apt-get install -y --no-install-recommends \
      unzip libnss3 libatk-bridge2.0-0t64 libcups2t64 libgbm1 libasound2t64 libgtk-3-0t64 \
    && rm -rf /var/lib/apt/lists/* \
    && curl -fsSL -o /tmp/chrome.zip https://storage.googleapis.com/chrome-for-testing-public/159.0.8154.112/linux64/chrome-linux64.zip \
    && echo "6b10f4a9d82f26bff4c2ad4884f3ff955245de7cd8c9ec0745eee485fdd2f4eb  /tmp/chrome.zip" | sha256sum --check - \
    && unzip -q /tmp/chrome.zip -d /opt \
    && ln -s /opt/chrome-linux64/chrome /usr/local/bin/google-chrome-stable \
    && rm /tmp/chrome.zip \
    && google-chrome-stable --version

# Cache volumes mounted on these paths inherit the unprivileged owner.
RUN useradd --create-home --uid 1000 mia \
    && mkdir -p /target /usr/local/cargo/registry \
    && chown mia /target /usr/local/cargo/registry
ENV CARGO_TARGET_DIR=/target LANG=C.UTF-8
USER mia
WORKDIR /mia
