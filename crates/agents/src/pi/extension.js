// mia inside Pi. It asks before a tool is used, which Pi itself never does, gives Pi the tools of
// mia, and does for mia what Pi's protocol has no command for.
//
// Pi waits for these handlers, so none of them may wait for mia without an end: whatever they
// wait for is also over when the turn is.

import { existsSync, lstatSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { getSupportedThinkingLevels } from "@earendil-works/pi-ai";
import { CONFIG_DIR_NAME } from "@earendil-works/pi-coding-agent";

// They change nothing. What a script in `codemode` does goes through other tools, one by one.
const HARMLESS = ["read", "grep", "find", "ls", "codemode", "tool_search", "mia_question"];

// What a call is about, where a tool does very different things from call to call.
const SUBJECT = { bash: "command", powershell: "command", edit: "path", write: "path" };

export default function (pi) {
	let { permission, server } = JSON.parse(process.env.MIA_PI);
	let say = () => {};
	// The model Pi began with, if that was its own choice.
	let usual;
	// What mia was asked and has not answered: the functions that take the answers.
	const open = new Map();
	const allowed = new Set();

	if (server) pi.registerMcpServer("mia", server);

	// Resolves to mia's answer, or to nothing when the turn is over before it comes.
	const ask = (request, signal) =>
		new Promise((answer) => {
			const close = () => {
				open.delete(request.id);
				answer();
			};
			if (signal?.aborted) return close();
			signal?.addEventListener("abort", close, { once: true });
			open.set(request.id, (given) => {
				signal?.removeEventListener("abort", close);
				open.delete(request.id);
				answer(given);
			});
			say(request);
		});

	pi.on("session_start", (_, ctx) => {
		say = (message) => ctx.ui.setStatus("mia", JSON.stringify(message));
		if (!process.argv.includes("--model")) usual = ctx.model;
		const { sessionManager } = ctx;
		const isNew = !sessionManager.getEntries().some((entry) => entry.type === "message");
		say({ type: "session", id: sessionManager.getSessionId(), isNew });
	});

	pi.on("tool_call", async ({ toolCallId: id, toolName: tool, input }, ctx) => {
		if (tool === "write" && !existsSync(placeOf(input.path, ctx.cwd))) say({ type: "creates", id });
		if (HARMLESS.includes(tool) || tool.startsWith("mcp__mia__") || permission === "fullAccess") return;
		const isEdit = tool === "edit" || tool === "write";
		if (isEdit && permission === "acceptEdits" && isInProject(input.path, ctx.cwd)) return;
		const scope = SUBJECT[tool] ? `${tool}(${input[SUBJECT[tool]]})` : tool;
		if (allowed.has(scope)) return;

		const answer = await ask({ type: "approval", id, tool, input, scope }, ctx.signal);
		if (answer === "allow_for_session") allowed.add(scope);
		if (answer === "allow" || answer === "allow_for_session") return;
		if (answer === "deny") say({ type: "denied", id });
		const reason = answer === "deny" ? "The user denied this." : "The user could not be asked, so this was not done.";
		return { block: true, reason };
	});

	pi.registerTool({
		name: "mia_question",
		label: "Question",
		description: "Ask the user to decide something you cannot go on without. Waits for the answer.",
		// Scripts do not wait as long as a user may take.
		exposure: "model-only",
		parameters: {
			type: "object",
			properties: {
				question: { type: "string" },
				answers: {
					type: "array",
					description: "Answers to pick from. The user can also write one.",
					items: {
						type: "object",
						properties: {
							text: { type: "string" },
							detail: { type: "string", description: "What follows from this answer" },
						},
						required: ["text"],
					},
				},
			},
			required: ["question", "answers"],
		},
		async execute(id, { question, answers }, signal) {
			const answer = await ask({ type: "question", id, question, answers }, signal);
			if (answer === undefined) throw new Error("The user did not answer.");
			return { content: [{ type: "text", text: answer }] };
		},
	});

	pi.on("turn_end", (_, ctx) => {
		const { tokens, contextWindow } = ctx.getContextUsage() ?? {};
		if (tokens) say({ type: "context", model: nameOf(ctx.model), used: tokens, window: contextWindow });
	});

	// Those of other extensions. Some close by themselves after a while.
	pi.on("ui_prompt_end", () => say({ type: "dialogs_closed" }));

	const orders = {
		answer: ({ id, answer }) => open.get(id)?.(answer),

		mail: ({ id, text }) =>
			pi.sendMessage(
				{ customType: "mia", content: text, display: true, details: { id } },
				{ deliverAs: "followUp", triggerTurn: true },
			),

		permission: (order) => {
			permission = order.permission;
		},

		selection: async ({ provider, model: id, thinking }, ctx) => {
			const settings = pi.getSettings();
			const model = provider
				? ctx.modelRegistry.find(provider, id)
				: (ctx.modelRegistry.find(settings.defaultProvider, settings.defaultModel) ?? usual ?? ctx.model);
			if (!model || !(await pi.setModel(model))) throw new Error(`Pi cannot use the model ${provider}/${id}.`);
			const byDefault = settings.modelThinkingLevels?.[nameOf(model)] ?? settings.defaultThinkingLevel;
			pi.setThinkingLevel(thinking ?? byDefault ?? "medium");
		},

		models: (_, ctx) => {
			const models = ctx.modelRegistry.getAvailable().map((model) => ({
				id: nameOf(model),
				name: model.name,
				contextWindow: model.contextWindow,
				maxTokens: model.maxTokens,
				levels: getSupportedThinkingLevels(model),
			}));
			const isUsual = ({ id }) => ctx.model && id === nameOf(ctx.model);
			say({ type: "models", models: [...models.filter(isUsual), ...models.filter((model) => !isUsual(model))] });
		},
	};
	pi.registerCommand("mia", {
		description: "For mia itself",
		handler: (order, ctx) => {
			const { type, ...rest } = JSON.parse(order);
			return orders[type](rest, ctx);
		},
	});
}

const nameOf = (model) => `${model.provider}/${model.id}`;

// Where Pi looks for a file.
const placeOf = (path, cwd) =>
	resolve(cwd, path.startsWith("file:") ? fileURLToPath(path) : path.replace(/^~(?=\/|$)/, () => homedir()));

// Whether this is a file of the project, and none with which it could make Git or Pi run something.
function isInProject(path, cwd) {
	// Links are followed. What does not exist yet will be created in the nearest folder that does.
	let known = placeOf(path, cwd);
	let missing = "";
	for (;;) {
		try {
			known = realpathSync(known);
			break;
		} catch {
			// It is there, and still leads nowhere.
			if (lstatSync(known, { throwIfNoEntry: false })) return false;
			missing = join(basename(known), missing);
			known = dirname(known);
		}
	}
	const parts = relative(realpathSync(cwd), join(known, missing)).split(sep);
	return !parts.some((part) => ["..", ".git", CONFIG_DIR_NAME].includes(part));
}
