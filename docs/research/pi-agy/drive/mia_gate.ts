// What mia would load into Pi with `pi -e`: an approval gate, a bot inbox, an ask-a-bot tool and session-only MCP servers.
// Dialogs travel over the RPC extension UI protocol, so mia needs no socket of its own.
export default function (pi) {
	const mcp = process.env.MIA_MCP;
	if (mcp) for (const [name, config] of Object.entries(JSON.parse(mcp))) pi.registerMcpServer(name, config);

	const free = new Set(["read", "grep", "find", "ls", "mia_ask_bot"]);
	pi.on("tool_call", async (event, ctx) => {
		if (free.has(event.toolName)) return;
		const title = JSON.stringify({ mia: "approval", toolCallId: event.toolCallId, tool: event.toolName, input: event.input });
		const choice = await ctx.ui.select(title, ["allow", "allow_always", "deny"], { signal: ctx.signal });
		if (choice === "allow_always") free.add(event.toolName);
		if (choice !== "allow" && choice !== "allow_always") return { block: true, reason: "Denied by the user" };
	});

	// `/mia_inbox {"from":"reviewer","text":"...","deliverAs":"steer"}` sent as an RPC prompt.
	pi.registerCommand("mia_inbox", {
		description: "Deliver a message from another mia bot",
		handler: async (args) => {
			const { from, text, deliverAs = "steer" } = JSON.parse(args);
			pi.sendMessage(
				{ customType: "mia-bot", display: true, details: { from }, content: `<bot_message from="${from}">\n${text}\n</bot_message>` },
				{ deliverAs, triggerTurn: true },
			);
		},
	});

	pi.registerTool({
		name: "mia_ask_bot",
		label: "Ask bot",
		description: "Ask another bot in this workspace and wait for its answer",
		parameters: { type: "object", properties: { bot: { type: "string" }, message: { type: "string" } }, required: ["bot", "message"] },
		async execute(toolCallId, params, signal, _onUpdate, ctx) {
			const answer = await ctx.ui.input(JSON.stringify({ mia: "ask_bot", toolCallId, ...params }), "", { signal });
			if (answer === undefined) throw new Error("The other bot did not answer");
			return { content: [{ type: "text", text: `<bot_message from="${params.bot}">\n${answer}\n</bot_message>` }], details: {} };
		},
	});
}
