# Only the field makes a command for the shell

What the user writes behind `!` is run by the shell without asking, outside of the agent's sandbox and permissions, as in the agents' own interfaces. But much goes to an agent in the user's name that they have not typed there: how a landing went, what a proposal was changed to, what stands in an item or in mail. So an exclamation mark at the beginning is never enough. The field of a session in which the user types marks the words (`Words::for_shell`), and nothing else does; the engine passes only such words on as an input for the shell, and every other text stays a text, whatever it begins with.

Codex, OpenCode and Pi run such a command themselves and remember it for their model. Claude Code and Antigravity leave that to their own interface, so Mia runs it for them, and tells Claude Code in the words that its interface would use.

- **Recognising the exclamation mark in the adapters**: needs no mark on the words, but a text from another agent or a web page that begins with one would be executed with the user's rights.
- **Always running it in Mia**: one way for all agents, but those that have a request for it also keep their own record of what was run, and would not hear of it as their models expect.
