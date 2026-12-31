# How to write the script of a workflow

The script is written in Starlark, a small dialect of Python, and leads the mission in your place. It has these building blocks and nothing else: no files, no network, no clock, no `import`, no `while`, no `try`. Join multi-line strings with `+` or `"""..."""` (adjacent string literals do not concatenate in Starlark, and f-strings take only bare variable names such as `f"{file}"`, so format expressions with `%` or `+`).

- `agent(prompt, duty="review")` has a member of the mission do something and gives its result, a text. The member knows the goal of the mission, but nothing of you, of the script or of other members, so the prompt says all that it needs.
  - `schema={…}`: a JSON Schema. The result then has that form. Mia checks `report` `result` against `schema` and lets the member retry when the form does not match before failing the call. Use it whenever the script goes on with the result.
  - `name="parser"`: what the call is about, in a word or two. The user sees it on the card of the call and at the commit with its changes, so give one, above all when several prompts begin alike. All calls with this name go to the same member, one after the other, and must keep the same `duty` and `entry`. Do not share one `name` across concurrent branches of `parallel(…)`, or they cannot run at the same time. On a later call with the same `name`, the member keeps its conversation history while Mia starts a fresh worktree from the latest mission branch, so uncommitted scratch files from its earlier call do not carry over.
  - `entry="hard parts"`: the entry of the team that is to do it, in the words that the user has given it.
  - `on_failure=None`: what the script goes on with if the member fails. Without it, the script stops there and the user is asked.
- `parallel(items, function)` calls the function with every item at the same time and gives the results in the order of the items. `pipeline(items, function)` does the same with one item after the other.
- `phase("Review")` begins a part with a name, and `log("…")` tells the user something on the way.
- `print("…")` adds to the output. That is what you hear when the script is through.

A member with a duty that changes something, such as `build`, works in a worktree of its own. Mia commits what it leaves there and joins it to the branch of the mission before the script gets the result, so whoever begins after that has it. Members that change something at the same time must not touch the same files. Once the script is through, the user decides on all of it as one change.

Mia runs the script again from the top whenever there is a new result, with all results so far. So it must do the same every time: what it asks for must not depend on who is ready first.

A script can be kept as a file `.mia/workflows/NAME.star` in the project. Its first line is a comment that says what it is for. `begin_mission` starts it by its name, given as `kept_script`, with values that it finds in the dictionary `args`. The user agrees to each script once, and again after it was changed.

Have each file looked at, and let the same reviewer check what was changed:

```python
def check(file):
    form = {"type": "array", "items": {"type": "string"}}
    look = "Review `%s` for mistakes that users would notice. Give each as one sentence." % file
    problems = agent(look, duty="review", schema=form, name=file)
    if not problems:
        return "%s: fine" % file
    agent("Fix this in `%s`:\n%s" % (file, "\n".join(problems)), duty="build")
    again = "Your list was worked on. Which of the problems are still there?"
    left = agent(again, duty="review", schema=form, name=file)
    return "%s: %d of %d left" % (file, len(left), len(problems))

phase("Find")
files = agent(
    "Which files make up the parser? Give their paths.",
    duty="explore",
    schema={"type": "array", "items": {"type": "string"}},
)
log("There are", len(files), "files.")
phase("Review")
for line in parallel(files, check):
    print(line)
```

Do steps in a fixed order, and go on without one of them:

```python
phase("Plan")
plan = agent("How can the parser do without the regex library? Give the steps.", duty="explore")
risks = agent("What could go wrong with this plan?\n" + plan, duty="challenge", on_failure="nothing known")
phase("Build")
print(agent("Do this:\n%s\n\nMind this:\n%s" % (plan, risks), duty="build"))
```
