# What mia says about itself.

cannot-open-window = mia cannot open its window
no-desktop = There is no desktop here. mia needs one with Wayland or X11.
closed-desktop = The desktop cannot be reached: { $reason }
no-graphics = mia found no driver to draw with. Install the Vulkan driver of your graphics card and start mia again. On Debian, Ubuntu and Fedora it is in the package mesa-vulkan-drivers; NVIDIA's own driver brings it along. ({ $reason })
quitting-cuts-off = Something is at work. The command `mia quit --now` cuts it off and ends mia.
not-debugged = mia runs already, but without `--debug`. End it first with `mia quit`.
opens-later = mia opens in a while
older-mia-works = The mia from before the update is still at work. The new one opens as soon as that is done. The command `mia quit --now` ends it at once.

mia-crashed = mia came upon a mistake of its own when it last ran. The report about it contains nothing of your work.
open-the-report = Open the report
silent-shell = { $shell } did not get through its profile, so mia may not find your agents and keys. Repair the profile, or start mia in a terminal.
service-returns = mia's service has stopped. It is being started again.
service-stops-again = mia's service has stopped once more, soon after it was started again.
service-lost = mia's service has stopped and cannot be started again: { $reason }
service-is-back = mia's service had stopped and runs again. Work that was cut off can go on.
