#!/bin/sh
# What each CLI contacts at startup when every name resolves to the mock. Run with `run.sh sink`.
export GEMINI_API_KEY=dummy-key GOOGLE_GEMINI_BASE_URL=http://mock:8080 PI_CODING_AGENT_DIR=/tmp/pi-agent MOCK_KEY=dummy-key
mark() { curl -s -o /dev/null -X POST -H 'content-type: application/json' -d '{}' "http://mock:8080/mark/$1"; }
S=~/.gemini/antigravity-cli; mkdir -p $S /tmp/pi-agent
rpc() { printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}}' \
  '{"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":"/workspace","mcpServers":[]}}'; sleep 12; }
mark pi-default;            sleep 8 | timeout 15 pi --mode rpc --no-session >/dev/null 2>&1
mark pi-offline;            sleep 8 | PI_OFFLINE=1 timeout 15 pi --mode rpc --no-session >/dev/null 2>&1
mark agy-acp-signed-out;    (unset GEMINI_API_KEY; rpc | timeout 20 agy acp >/dev/null 2>&1)
echo '{"modelProvider":"gemini"}' > $S/settings.json
mark agy-acp-key-default;   rpc | timeout 20 agy acp >/dev/null 2>&1
mark agy-acp-key-quiet;     rpc | AGY_CLI_DISABLE_AUTO_UPDATE=true timeout 20 agy acp --disable-telemetry >/dev/null 2>&1
mark agy-print-key-default; timeout 30 agy -p "Say hello. mock:plain" >/dev/null 2>&1
mark agy-print-key-quiet;   AGY_CLI_DISABLE_AUTO_UPDATE=true ANTIGRAVITY_DISABLE_TELEMETRY=true timeout 30 agy -p "Say hello. mock:plain" >/dev/null 2>&1
mark end
