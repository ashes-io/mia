// mia inside Pi while mia shows the conversation. What it says goes through a status, which Pi
// passes on over its protocol, and what mia wants arrives as a command.

import { existsSync } from "node:fs";
import { getSupportedThinkingLevels } from "@earendil-works/pi-ai";
import mia, { contextOf, nameOf, placeOf } from "./common.js";

export default function (pi) {
	let say = () => {};
	// What mia was asked and has not answered: the functions that take the answers.
	const open = new Map();

	// Resolves to mia's answer, or to nothing when the turn is over before it comes.
	const ask = ({ signal, ...request }) =>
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
		const { sessionManager } = ctx;
		const isNew = !sessionManager.getEntries().some((entry) => entry.type === "message");
		say({ type: "session", id: sessionManager.getSessionId(), isNew });
	});

	// Comes before the call is asked about.
	pi.on("tool_call", ({ toolCallId: id, toolName: tool, input }, ctx) => {
		if (tool === "write" && !existsSync(placeOf(input.path, ctx.cwd))) say({ type: "creates", id });
	});

	pi.on("turn_end", (_, ctx) => {
		const context = contextOf(ctx);
		if (context) say({ type: "context", ...context });
	});

	// Those of other extensions. Some close by themselves after a while.
	pi.on("ui_prompt_end", () => say({ type: "dialogs_closed" }));

	const orders = {
		...mia(pi, {
			approve: async (call) => {
				const answer = await ask({ type: "approval", ...call });
				if (answer === "deny") say({ type: "denied", id: call.id });
				return answer;
			},
			decide: (question) => ask({ type: "question", ...question }),
		}),

		answer: ({ id, answer }) => open.get(id)?.(answer),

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
