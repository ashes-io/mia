FROM public.ecr.aws/docker/library/rust:1.100.1-slim-trixie

# Build: a C toolchain, Fontconfig, and the X11 and Wayland client libraries GPUI links.
# Run: Mesa lavapipe (software Vulkan), Xvfb, a window manager, input and capture tools,
# CJK fonts, and fcitx5 with Pinyin to type Chinese through XIM.
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential clang cmake pkg-config git ca-certificates \
      libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
      libxcb1-dev libx11-xcb-dev libxcb-randr0-dev libxcb-xfixes0-dev \
      libvulkan1 mesa-vulkan-drivers vulkan-tools \
      xvfb xauth openbox xdotool xclip x11-utils x11-xkb-utils x11-xserver-utils imagemagick \
      fonts-noto-core fonts-noto-mono fonts-noto-cjk \
      dbus dbus-x11 fcitx5 fcitx5-chinese-addons procps \
    && rm -rf /var/lib/apt/lists/*

# DejaVu Sans Mono is GPUI Kit's default code font on Linux; agents print emoji.
RUN apt-get update && apt-get install -y --no-install-recommends \
      fonts-dejavu-core fonts-noto-color-emoji \
    && rm -rf /var/lib/apt/lists/*

# Programs to run inside the embedded terminal, and curl for vendor.sh.
RUN apt-get update && apt-get install -y --no-install-recommends vim htop less curl \
    && rm -rf /var/lib/apt/lists/*

# Cache volumes mounted on these paths inherit the unprivileged owner.
RUN useradd --create-home --uid 1000 spike \
    && mkdir -p /cargo-target /usr/local/cargo/registry \
    && chown spike /cargo-target /usr/local/cargo/registry
ENV CARGO_TARGET_DIR=/cargo-target
USER spike
WORKDIR /work
