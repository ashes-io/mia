# Windows reach the service over WebSocket, here and from afar

The user wants to use Mia from another computer later on, also over the internet, and wants the link to be WebSocket for that. So there is one protocol for every window, wherever it is. This replaces "The link" in "A service does the work, and windows are its clients"; all else there stands.

- **What goes over** stays as it is: the frames of the link, each in one binary message. A window has one connection, and one more for each page of the browser that it shows.
- **On the same machine** the WebSocket runs over the Unix socket that belongs to the user alone. There is still no port, no secret and nothing that another user or a page in a browser could reach. Large pictures may take the way through shared memory there. Both ends agree on that when they meet, and everything works without it.
- **From another computer** it runs over TLS on a port. This is off until the user turns it on, and off again with one click, which cuts everybody off.
- **Who may come in.** A computer is paired once: Mia shows a code that is good for one use and ten minutes, with the address, the fingerprint of Mia's certificate and a secret in it. The new device gets a key of its own from that. The settings list the devices with their names and when they were last there, and each can be turned away, which also ends the windows it has open. There is no password, and no way in without pairing.
- **Mia makes its own certificate**, and a device accepts only the one from its code. For those who have a proxy or a tunnel of their own, Mia can listen on the machine itself without TLS and leave that to them; a device still has to show its key. Mia never listens on anything else without TLS.
- **Until a device is known**, it may send one small message in a few seconds, and only a few may try at once. A connection that a web page has opened, which says so in `Origin`, is turned away.
- **How the machine is reached** over the internet is the user's: a VPN, a tunnel or a port of the router. Mia runs no server of its own in between. It says on which addresses it listens.
- **Where things are.** Projects, files, agents, terminals, the browser and Mia's data are on the machine of the service. The clipboard, notifications, links that are opened, and pictures that are added are on that of the window. A window therefore never reads or names a file by itself; choosing a folder is a question to the service.
- **A slow line** gets less, not later: pictures of a page are compressed and left out when the next is there already, and the text of everything else goes first.

## Considered options

- **WebSocket on a local port as well**, for one way in: any user of the machine and any page in a browser could knock, and a secret would have to lie somewhere to keep them out. The Unix socket has that solved.
- **SSH** as the way in from afar: safe and there already for many, but not on every computer that shows a window, and it is not what the user asked for. It still works, as a tunnel to the port on the machine itself.
- **A server of ours in between**, so that no port has to be opened: it would have to be run, paid for and trusted by everybody.
- **One password for all devices**: easier to type, but guessed, shared and never changed.

## Consequences

- Whoever has a paired device can do with this machine what the user can. The settings say so before it is turned on.
- The key of the certificate is a file that only the user may read, as the host key of SSH is. Of the devices Mia keeps only what it needs to recognise their keys. A device keeps its own key in the keyring of its system.
- On one machine both ends are the same version. From afar they have to speak the same protocol, which has a number of its own, and their versions may differ. A window that meets a service with another number says which versions the two are.
- The computer that shows the window needs Mia installed. A telephone or a browser cannot be a window.
