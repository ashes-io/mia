# Both agent CLIs at pinned versions. Everything is downloaded here; the
# containers run on a Docker network without internet.
# The full (not slim) base already has git, curl, python3 and CA certificates.
FROM public.ecr.aws/docker/library/node:22-trixie

ARG CLAUDE_CODE_VERSION=2.1.357
ARG CODEX_VERSION=0.180.0
RUN npm install -g --no-fund --no-audit \
      @anthropic-ai/claude-code@${CLAUDE_CODE_VERSION} \
      @openai/codex@${CODEX_VERSION} \
 && claude --version && codex --version

RUN mkdir /work && chown node:node /work
USER node
WORKDIR /work
