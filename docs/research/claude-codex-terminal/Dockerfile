# The two agent CLIs plus a terminal emulator for tests. Build it on top of the
# image from ../claude-codex/Dockerfile; the containers run without internet.
FROM mia-spike-cc-agents:cc2.1.357-codex0.180.0
USER root
RUN npm install --prefix /opt/term --no-fund --no-audit @xterm/headless@6.0.0
USER node
