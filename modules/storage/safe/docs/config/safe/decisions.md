# Decisions

Why Link Safe keeps control files where the folders are and guards the folders as described. [Security](security.md) says what each guard promises.

## Layout

The choices below decide which files Link Safe holds and where each of the folders sits.

### Why More Than One Folder?

Each folder serves different readers. `~/Link/Safe` is for people and holds what you choose, such as settings, specifications, and grants. `~/.lnk/safe` is for developers and Local Link and holds what Local Link records. `/etc/lnk` is root's and holds the machine's own settings, which only an administrator changes.

### Why Keep Control Apart From Data and Programs?

The split keeps any agent from widening the access given to the agent. Control steers Local Link, data is what a run may be granted, and installed programs are what a run may execute. Local Link never reads control from data. No sandbox writes installed programs, so no agent can plant a program another runs.

### Why Are Locks and Sockets Kept Elsewhere?

A file's lock steers nothing, so no lock is control. A socket, a harness's ports, and a proxy's traffic live only while something runs. All of them belong in the runtime folder. A data file's lock stays beside the file, where the writer already writes and where no runtime folder is needed.

### Why Do Some Boot Files Stay in Link Safe?

A service needs some files again when the system starts at boot, such as a sandbox's rules. A restart empties the runtime folder, so files kept there would be gone. Logs and measurements steer nothing and are data instead.

## Guards

The choices below decide what every sandbox and Local Link's control reader refuse to do.

### Why Hide Every File and Not Only Secrets?

No agent should change what steers the agent, even through a setting that isn't secret. Every sandbox therefore hides Link Safe whole, for reading and writing. No list of which files are secret has to stay correct.

### Why Refuse a Write of a Parent Folder?

A program that writes a parent could move the protected folder aside and put another in place. Hiding the folder would not help once the folder at that path is a different one. A read of the parent can't move anything and stays allowed.

### Why Make the Safe Folders Before a Run?

A run that started before a Safe folder existed could create and fill the folder first. Making each folder ahead of the run means no later program can. A missing `~/Link` is the exception, since making one at the old path of a moved folder would start a second control tree.

### Why Refuse Links in Control Reads?

A link is an alias, and an alias can lead from Link Safe into data that a program writes. The reader walks folders through open handles and never through aliases that can change. Renaming an opened folder doesn't redirect the next step.

### Why Follow a Link Above Your Home Folder?

Some systems reach a home folder through a link, as `/home` is `var/home` on Fedora Atomic, and a network home is often linked in. Refusing the link would leave such a machine with no settings. The reader resolves that root once and checks every folder on the real path.

### Why Check the Folders of a Missing File?

A missing file means the defaults apply. Checking the folders shows that the file is missing because its owners left the file out, not because another user removed it.
