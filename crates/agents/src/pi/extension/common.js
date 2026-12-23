// What mia does inside Pi in either mode: it asks before a tool is used, which Pi itself never
// does, and gives Pi the tools of mia. `chat.js` and `terminal.js` use it, and know how to reach
// the user and mia.

import { lstatSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { CONFIG_DIR_NAME } from "@earendil-works/pi-coding-agent";

// They change nothing. What a script in `codemode` does goes through other tools, one by one.
const HARMLESS = ["read", "grep", "find", "ls", "codemode", "tool_search", "mia_question"];

// What a call is about, where a tool does very different things from call to call.
const SUBJECT = { bash: "command", powershell: "command", edit: "path", write: "path" };

// `user.approve(call, ctx)` resolves to "allow", "allow_for_session" or "deny", and
// `user.decide(question, ctx)` to the answer. Both resolve to nothing if there was no answer. Pi
// waits for them, so they have to be over when `signal` in what they are given says that the turn
// is.
//
// Returns what mia can order here.
export default function (pi, user) {
	const options = JSON.parse(process.env.MIA_PI);
	const allowed = new Set();
	// The model Pi began with, if that was its own choice.
	let usual;

	if (options.server) pi.registerMcpServer("mia", options.server);

	pi.on("session_start", (_, ctx) => {
		if (!process.argv.includes("--model")) usual = ctx.model;
	});

	pi.on("tool_call", async ({ toolCallId: id, toolName: tool, input }, ctx) => {
		const { permission } = options;
		if (HARMLESS.includes(tool) || tool.startsWith("mcp__mia__") || permission === "fullAccess") return;
		const isEdit = tool === "edit" || tool === "write";
		if (isEdit && permission === "acceptEdits" && isInProject(input.path, ctx.cwd)) return;
		const subject = input[SUBJECT[tool]];
		const scope = subject === undefined ? tool : `${tool}(${subject})`;
		if (allowed.has(scope)) return;

		const answer = await user.approve({ id, tool, input, subject, scope, signal: ctx.signal }, ctx);
		if (answer === "allow_for_session") allowed.add(scope);
		if (answer === "allow" || answer === "allow_for_session") return;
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
		async execute(id, { question, answers }, signal, _, ctx) {
			const answer = await user.decide({ id, question, answers, signal }, ctx);
			if (answer === undefined) throw new Error("The user did not answer.");
			return { content: [{ type: "text", text: answer }] };
		},
	});

	return {
		mail: ({ id, text }) =>
			pi.sendMessage(
				{ customType: "mia", content: text, display: true, details: { id } },
				{ deliverAs: "followUp", triggerTurn: true },
			),

		permission: ({ permission }) => {
			options.permission = permission;
			// Pi loads its extensions again for another conversation.
			process.env.MIA_PI = JSON.stringify(options);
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
	};
}

export const nameOf = (model) => `${model.provider}/${model.id}`;

// How full the context is, once Pi knows it.
export const contextOf = (ctx) => {
	const { tokens, contextWindow } = ctx.getContextUsage() ?? {};
	return tokens ? { model: nameOf(ctx.model), used: tokens, window: contextWindow } : undefined;
};

// Where Pi looks for a file.
export const placeOf = (path, cwd) =>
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
