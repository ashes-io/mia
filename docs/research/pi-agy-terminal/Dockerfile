# The pinned Pi and Antigravity CLI from ../pi-agy, plus a terminal emulator for the PTY driver.
FROM mia-spike-pa-agents:pi1.11.0-agy1.6.3
USER root
RUN apt-get update && apt-get install -y --no-install-recommends python3-pyte && rm -rf /var/lib/apt/lists/*
USER agent
