# Mia goes by its own name

Codex, Claude Code and OpenCode tell their provider which program drives them. Mia gives them its own name for that: in the introduction to the server of Codex, and in the variables `CLAUDE_CODE_ENTRYPOINT` and `OPENCODE_CLIENT`. Antigravity hears it in the introduction too. Pi has no place for it.

For a while Mia introduced itself to Codex as Codex, because some gateways let only that name through. But the name is how a provider tells the programs apart that use its service, and the sign-in at stake is the user's. OpenAI asks integrations to identify themselves, and Anthropic asks products not to appear to be Claude Code. Orca does the same as Mia does now.

Each agent works with the one sign-in that the user gave it. Mia stores no accounts, does not switch to another one when a limit is reached, and asks no provider about usage.

## Considered options

- **The name of the agent's own interface**: works with every gateway, but tells the provider something untrue on the user's behalf.
- **A switch in Mia for the name**: Codex already has a variable for it, which goes before what Mia says. Whoever needs it sets it in the environment of the agent.
- **ACP for OpenCode, as in Orca**: it is the same program with the same sign-in on either way. ACP has no request for a command that the user gives to the shell, and the terminal mode needs the server in any case.

## Consequences

- Where the user works in the interface of Claude Code itself, in the terminal mode, that says its own name. Codex and OpenCode name Mia there as well, because their interface is a second client of a server that Mia runs.
- A gateway that lets only the name of Codex through refuses Mia until the user sets `CODEX_INTERNAL_ORIGINATOR_OVERRIDE`.
- The variable of Claude Code is not documented. Should it stop working, requests carry the name `sdk-cli` again, and a test tells.
