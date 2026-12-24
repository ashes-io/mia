# The computer of someone who uses mia: a desktop and an agent, and nothing to build with. It is
# as old as a system may be on which mia runs.
ARG DEV
FROM $DEV AS dev

FROM public.ecr.aws/docker/library/debian:bookworm-slim

# First what mia's own package asks for, then a desktop and the tools that play its user.
RUN apt-get update && apt-get install -y --no-install-recommends \
      libfontconfig1 libxcb1 libxcb-randr0 libxcb-xfixes0 libxkbcommon0 libxkbcommon-x11-0 libx11-xcb1 \
      libwayland-client0 libvulkan1 mesa-vulkan-drivers git ca-certificates \
      xvfb openbox xdotool x11-utils imagemagick dbus fonts-noto-core libglib2.0-bin procps \
    && rm -rf /var/lib/apt/lists/*

COPY --from=dev /usr/local/bin/claude /usr/local/bin/claude
COPY --from=dev /usr/local/lib/node_modules/@anthropic-ai /usr/local/lib/node_modules/@anthropic-ai

RUN useradd --create-home --uid 1000 mia
USER mia
WORKDIR /mia
