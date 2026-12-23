// mia inside Pi while Pi shows its own interface. The user is asked there, and Pi itself declares
// to the terminal what it is doing. The rest goes through `mia hook`: what only an extension
// knows, and what mia wants.
//
// Nothing here may throw where Pi does not catch it, because that would end Pi.

import { execFile } from "node:child_process";
import { writeFileSync } from "node:fs";
import { setTimeout as pause } from "node:timers/promises";
import mia, { contextOf } from "./common.js";

// In milliseconds: how long Pi waits for mia at most, and how long it takes until mia is asked
// again for its orders if it did not listen.
const LIMIT = 5000;
const PAUSE = 5000;

const nothing = () => ({ input: 0, output: 0, cacheRead: 0, cacheWrite: 0 });

export default function (pi) {
	const { ready, server } = JSON.parse(process.env.MIA_PI);
	// The conversation that mia knows of.
	let known;
	// Since the end of the last turn.
	let usage = nothing();
	let failure;
	// Aborted when Pi leaves the conversation.
	let leaving;

	// Resolves to what mia says to a hook, and that is nothing if mia is not there.
	const hook = (words, input, options) =>
		new Promise((resolve) => {
			const program = execFile(server.command, ["hook", ...words], { maxBuffer: Infinity, ...options }, (_, said) =>
				resolve(said),
			);
			// It may be gone before it has read anything.
			program.stdin.on("error", () => {});
			program.stdin.end(JSON.stringify(input));
		}).catch(() => "");
	const tell = (report) => hook(["Report"], report, { timeout: LIMIT, killSignal: "SIGKILL" });

	const tellConversation = async (ctx) => {
		const id = ctx.sessionManager.getSessionId();
		if (id === known) return;
		known = id;
		await tell({ type: "session", id, isNew: false });
	};

	const count = (more) => {
		for (const kind in usage) usage[kind] += more?.[kind] ?? 0;
	};

	pi.on("session_start", async ({ reason }, ctx) => {
		// From now on Pi keeps what the user sends until it can begin with it.
		writeFileSync(ready, "");
		leaving = new AbortController();
		obey(ctx, leaving.signal).catch(() => {});
		// The user has gone to a conversation that exists. A new one cannot be resumed before
		// something is said in it.
		if (reason === "resume" || reason === "fork") await tellConversation(ctx);
	});
	pi.on("session_shutdown", () => leaving?.abort());

	pi.on("message_end", async ({ message }, ctx) => {
		if (message.role === "assistant") {
			count(message.usage);
			failure = message.stopReason === "error" ? (message.errorMessage ?? "") : undefined;
		}
		if (message.role === "assistant" || message.role === "user") await tellConversation(ctx);
	});
	pi.on("session_compact", ({ compactionEntry }) => count(compactionEntry.usage));

	// Pi declares only after this that the turn is over.
	pi.on("agent_settled", async ({ aborted }, ctx) => {
		// Names the conversation again, because the first report may have been lost.
		const id = ctx.sessionManager.getSessionId();
		const report = { type: "settled", id, aborted, failure, usage, context: contextOf(ctx) };
		usage = nothing();
		failure = undefined;
		await tell(report);
	});

	const orders = {
		...mia(pi, { approve, decide }),
		interrupt: (_, ctx) => {
			if (!ctx.isIdle()) ctx.abort();
		},
	};

	// Does what mia wants, for as long as Pi stays in the conversation.
	const obey = async (ctx, signal) => {
		while (!signal.aborted) {
			const said = await hook(["--wait", "Orders"], null, { signal });
			if (!said) await pause(PAUSE, undefined, { signal, ref: false });
			for (const { type, ...order } of said ? JSON.parse(said) : []) {
				try {
					await orders[type](order, ctx);
				} catch (error) {
					ctx.ui.notify(error.message, "error");
				}
			}
		}
	};
}

const ALLOW = "Allow";
const DENY = "Deny";

// The first line is also what mia shows of it.
async function approve({ tool, input, subject, scope, signal }, { ui }) {
	const always = shown(`Allow ${scope} for the whole conversation`);
	const title = shown(`${tool}: ${subject ?? JSON.stringify(input)}`);
	const picked = await ui.select(title, [ALLOW, always, DENY], { signal, blockedKind: "permission" });
	if (signal?.aborted) return;
	return { [ALLOW]: "allow", [always]: "allow_for_session" }[picked] ?? "deny";
}

async function decide({ question, answers, signal }, { ui }) {
	const title = shown(question);
	const choices = answers.map(({ text, detail }) => shown(detail ? `${text}: ${detail}` : text));
	const other = "Something else";
	const picked = choices.length > 0 ? await ui.select(title, [...choices, other], { signal }) : other;
	return picked === other ? ui.input(title, undefined, { signal }) : answers[choices.indexOf(picked)]?.text;
}

// A model could use characters that the terminal does not show, or obeys, to hide what it asks for.
const shown = (text) =>
	text.replace(/[^\P{C}\n\t]/gu, (hidden) => `\\u{${hidden.codePointAt(0).toString(16)}}`);
