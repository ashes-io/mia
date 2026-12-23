// What mia would load into interactive Pi with `pi -e`: reports to a Unix socket, takes messages from it, and gates tools.
import net from "node:net";

export default function (pi) {
	const path = process.env.MIA_SOCK;
	if (!path) return;
	let ctx: any, socket: any, queue: string[] = [];
	const report = (event: string, data: object = {}) => {
		const line = JSON.stringify({ event, ...data }) + "\n";
		if (socket?.writable) socket.write(line);
		else queue.push(line);
	};
	const text = (m: any) => (Array.isArray(m?.content) ? m.content.filter((c) => c.type === "text").map((c) => c.text).join("") : (m?.content ?? ""));
	const answers = new Map<string, (choice: string) => void>();

	const commands: Record<string, (m: any) => void> = {
		message: ({ from, text, deliverAs = "steer", triggerTurn = true }) =>
			pi.sendMessage(
				{ customType: "mia-bot", display: true, details: { from }, content: `<bot_message from="${from}">\n${text}\n</bot_message>` },
				{ deliverAs, triggerTurn },
			),
		user: ({ text, deliverAs }) => pi.sendUserMessage(text, deliverAs ? { deliverAs } : undefined),
		state: () => report("state", { idle: ctx.isIdle(), pending: ctx.hasPendingMessages(), editor: ctx.ui.getEditorText() }),
		answer: ({ toolCallId, choice }) => answers.get(toolCallId)?.(choice),
		abort: () => ctx.abort(),
		shutdown: () => ctx.shutdown(),
		model: async ({ provider, id, thinking }) => {
			if (id) await pi.setModel(ctx.modelRegistry.find(provider, id));
			if (thinking) pi.setThinkingLevel(thinking);
		},
	};
	const connect = () => {
		socket = net.connect(path, () => { for (const l of queue.splice(0)) socket.write(l); });
		let buffer = "";
		socket.on("data", (d) => {
			buffer += d;
			for (let i; (i = buffer.indexOf("\n")) >= 0; buffer = buffer.slice(i + 1)) {
				const m = JSON.parse(buffer.slice(0, i));
				Promise.resolve().then(() => commands[m.cmd](m)).catch((e) => report("command_failed", { cmd: m.cmd, error: String(e) }));
			}
		});
		socket.on("error", () => {});
		socket.unref();
	};
	connect();

	const on = (name: string, data: (e: any) => object = () => ({})) => pi.on(name as any, async (e: any, c: any) => { ctx = c; report(name, data(e)); });
	pi.on("session_start", async (e, c) => {
		ctx = c;
		report("session_start", { reason: e.reason, mode: c.mode, sessionId: c.sessionManager.getSessionId(), sessionFile: c.sessionManager.getSessionFile(),
			model: `${c.model?.provider}/${c.model?.id}`, thinking: pi.getThinkingLevel() });
	});
	on("session_shutdown", (e) => ({ reason: e.reason }));
	on("input", (e) => ({ source: e.source, text: e.text, streamingBehavior: e.streamingBehavior }));
	on("before_agent_start", (e) => ({ messageType: e.messageType, prompt: e.prompt }));
	on("agent_start"); on("turn_start"); on("turn_end", (e) => ({ outcome: e.outcome }));
	on("message_end", (e) => ({ role: e.message.role, stopReason: e.message.stopReason, errorMessage: e.message.errorMessage, usage: e.message.usage?.totalTokens, text: text(e.message).slice(0, 200) }));
	on("tool_execution_start", (e) => ({ toolCallId: e.toolCallId, toolName: e.toolName }));
	on("tool_execution_end", (e) => ({ toolCallId: e.toolCallId, isError: e.isError }));
	on("ui_prompt_start", (e) => ({ kind: e.kind, title: e.title })); on("ui_prompt_end");
	on("agent_end", (e) => ({ messages: e.messages.length })); on("agent_settled", (e) => ({ aborted: e.aborted }));
	on("model_select", (e) => ({ model: `${e.model.provider}/${e.model.id}` })); on("thinking_level_select", (e) => ({ level: e.level }));

	const free = new Set(["read", "grep", "find", "ls"]);
	pi.on("tool_call", async (event, c) => {
		if (free.has(event.toolName) || process.env.MIA_GATE === "off") return;
		// The dialog in the terminal and an answer from mia race; whichever comes first wins.
		const outside = new AbortController();
		let remote: string | undefined;
		answers.set(event.toolCallId, (choice) => { remote = choice; outside.abort(); });
		report("approval_requested", { toolCallId: event.toolCallId, tool: event.toolName, input: event.input });
		const local = await c.ui.select(`Allow ${event.toolName}? ${JSON.stringify(event.input)}`, ["Allow", "Always allow", "Deny"], { signal: AbortSignal.any([outside.signal, c.signal].filter(Boolean) as any), blockedKind: "permission" });
		answers.delete(event.toolCallId);
		const choice = remote ?? local ?? "Deny";
		report("approval_resolved", { toolCallId: event.toolCallId, choice, from: remote ? "mia" : "terminal" });
		if (choice === "Always allow") free.add(event.toolName);
		if (choice === "Deny") return { block: true, reason: "Denied by the user" };
	});

	if (process.env.MIA_MCP) for (const [name, config] of Object.entries(JSON.parse(process.env.MIA_MCP))) pi.registerMcpServer(name, config as any);
}
