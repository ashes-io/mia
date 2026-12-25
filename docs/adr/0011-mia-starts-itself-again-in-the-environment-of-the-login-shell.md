# Mia starts itself again in the environment of the login shell

A launcher starts Mia without what the user's shell profile sets up. Agents that a version manager has installed are then not on the `PATH`, and keys that the profile exports are missing.

So `mia service` runs the login shell once, has it tell its environment, and then replaces itself with `mia serve`, which is the service, in that environment. From there on everything has it by inheritance: agents and all they start, git, `gh`, and Mia's own look at a variable. A window has no use for it. No module knows that there was a question, and nothing is stored or logged.

When Mia is started in a terminal the environment is there already, so nobody is asked. A profile that takes longer than ten seconds or fails is given up, and Mia goes on with what it has.

## Considered options

- **Passing the environment to each place that starts a program**: every adapter, git and the keys would need it, and whoever forgets it gets the wrong one without noticing.
- **Changing Mia's own environment while it runs**: not safe in a program with threads, and `unsafe` is forbidden here.
- **Having the shell start Mia**: a slow or broken profile could then keep Mia from starting at all.
