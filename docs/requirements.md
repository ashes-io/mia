# Product requirements

What the user has asked Mia to be. Changing any of these is the user's decision.

- Mia is a desktop workbench for coding agents, in the spirit of Orca and Mira. Their **bot** feature is the core of the product; everything else supports it.
- **What Mia is there for is agents that work together.** It brings the patterns of Antigravity to the workbench: **teamwork**, **swarm**, **workflow** and the standard **orchestrator** pattern. Bots lead and take part in them, with every agent that Mia supports. For each duty in a team the user configures which agent does it, with which model and how hard it thinks.
- A bot can be used by several projects without any of them affecting another.
- Each bot has a position, which stands in brackets after its name.
- It is written in Rust with a natively rendered GUI: GPUI or a comparable framework, never a web UI or webview.
- It supports the mainstream agents: Codex, Claude Code, Pi, Antigravity CLI (`agy`) and OpenCode (`opencode`), with room to add more. Every kind of agent has an adapter of its own, and all adapters fit one interface; nothing outside of them knows which agent it deals with.
- A session has one of two modes, as in Orca. **Chat** is Mia's own conversation view over the agent's structured interface. **Terminal** is the agent CLI's own interface, embedded unchanged. The user chooses per agent, with a global default. Bots, work items, messages and status work the same in both.
- Agents keep their own sign-in. Mia drives each CLI as the user has already configured it, and has no login or credential screens for them.
- If any feature of Mia itself calls an AI API, that API is configurable in Mia's settings. This is separate from the agents' own sign-in.
- Those settings have two levels: **Provider** and **Model**. Both are highly customisable, because models differ in what they accept: reasoning effort, for one, has different names, values and forms from model to model. A model or option Mia has never heard of can be set up without a new release.
- Communication among bots, and between bots and the agents they run, is a designed part of the product with defined behaviour, not a side effect of shared files or terminals.
- Visual quality counts as much as function: the workbench has to be beautiful as well as complete. Its look takes Orca and Mira as models. It is lively and never plain or stiff, its colours are clean, its text and controls are small, and it has a fine finish. Cards with small radii and shadows give it depth. It looks of today, not like the software of the early 2000s: no frames in frames and no bars of tools.
- Bots have pictures of characters at the level of Japanese anime, each finely drawn and with a face of its own. The user picks from several sets, at least people and animals, each with a good number to choose from.
- The content area shows several agents at the same time. The user arranges them freely by dragging, without tabs, as in herdr; the other parts of the window keep their places. Content uses the width it has, almost to the edges.
- Mia has a built-in browser, based on Chromium and shown inside its window. Every agent can use it through tools that Mia injects into the session. It is the one place where web content is rendered; Mia's own interface stays native.
- Mia itself offers an MCP interface for debugging: through it, an agent or any other MCP client sees what Mia shows and holds, and uses it as a user would. It and the browser tools are one set: the same server, the same way to look at something and to act on it.
- Mia is properly internationalised. Its texts, plural forms, numbers, dates and times come from the language and region of the user, and a further language is added without touching code.
- Mia has a front and a back. The back does the work and goes on when the interface is closed or breaks; the interface is a client of it. The two talk over WebSocket, so that the user can later use Mia from another computer, also over the internet.
