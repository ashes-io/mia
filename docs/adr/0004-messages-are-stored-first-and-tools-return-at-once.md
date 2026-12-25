# Messages are stored first, and tools return at once

Bots and workers talk only through Mia's mailbox. A message is saved before anything tries to deliver it, so idle, busy, stopped and restarted receivers are one case. The tools Mia injects into agents never wait for another agent: a reply arrives later as a new message.

A message whose delivery cannot be confirmed after a crash is shown to the user and not sent again by itself, because carrying out an instruction twice can do harm.

## Considered options

- **Tools that wait for the answer**: simpler for the model, but the four CLIs cut such calls off after anything from one minute to hours, and two bots waiting for each other would hang until then.
- **Typing messages into terminals**: a paste into an open approval dialog approved a command in our tests.
