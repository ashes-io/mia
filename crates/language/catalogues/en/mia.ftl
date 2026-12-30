# What Mia says about itself.

cannot-open-window = Mia cannot open its window
no-desktop = There is no desktop here. Mia needs one with Wayland or X11.
closed-desktop = The desktop cannot be reached: { $reason }
no-graphics = Mia found no driver to draw with. Install the Vulkan driver of your graphics card and start Mia again. On Debian, Ubuntu and Fedora it is in the package mesa-vulkan-drivers; NVIDIA's own driver brings it along. ({ $reason })
quitting-cuts-off = Something is at work. The command `mia quit --now` cuts it off and ends Mia.
not-debugged = Mia runs already, but without `--debug`. End it first with `mia quit`.
opens-later = Mia opens in a while
older-mia-works = The Mia from before the update is still at work. The new one opens as soon as that is done. The command `mia quit --now` ends it at once.

mia-crashed = Mia came upon a mistake of its own when it last ran. The report about it contains nothing of your work.
open-the-report = Open the report
silent-shell = { $shell } did not get through its profile, so Mia may not find your agents and keys. Repair the profile, or start Mia in a terminal.
service-returns = Mia's service has stopped. It is being started again.
service-stops-again = Mia's service has stopped once more, soon after it was started again.
service-lost = Mia's service has stopped and cannot be started again: { $reason }
service-is-back = Mia's service had stopped and runs again. Work that was cut off can go on.

# What Mia says on the command line. The columns are those of a terminal, where a Chinese
# character is as wide as two others.
usage =
    usage: mia [OPTIONS] [FOLDER]    open the window, with this folder as a project
           mia [OPTIONS] quit        end Mia, and ask first if something is at work
           mia [OPTIONS] quit --now  end Mia, and cut off what is at work
           mia [OPTIONS] service     work without a window, as long as there is something to do
           mia [OPTIONS] devices     show or change access from other computers (on, off, pair, turn-away)
           mia [OPTIONS] connect CODE [--name NAME]
                                     pair this computer with another computer's Mia
           mia [OPTIONS] disconnect [--all | NAME]
                                     forget a paired computer and work on this computer
           mia [OPTIONS] env [use|rename|remove]
                                     list or switch between this computer and paired remotes
           mia [OPTIONS] mcp         show and operate the Mia that runs with --debug, for an MCP client
           mia --version

    options:
           --data DATA               keep everything in this folder, apart from any other Mia
           --debug                   let every program of yours see and use the window through
                                     `mia mcp`, as if it were you. Mia does not tell its agents
                                     of it and refuses them, but they run as you do: with --debug,
                                     give them only work that you would trust them with yourself

    for agents and for Mia itself:
           mia mcp                   serve Mia's tools to the agent that started this
           mia hook [--wait] EVENT   pass an agent's hook on to Mia, or wait for mail
           mia keep PROGRAM ...      become this program, but end when Mia does
           mia ask SHELL             become this shell and have it tell its environment
           mia tell                  tell it
           mia workflow              run the script of a workflow until it needs an agent
           mia start                 start the service, and return when it can be reached
           mia serve [SHELL]         be the service in the environment that is there
           mia window CALL           open a window for this call
no-home-folder = There is no home folder to keep anything in
mia-has-just-ended = Mia has just ended
