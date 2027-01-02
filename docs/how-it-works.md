# How it works

[Back to the main page](../README.md)

**The ports.** The launcher has one entry for each port, in the folder `catalog`. It says where the port's releases are, what its settings are called and where it keeps its files. A new port is one more entry.

**Downloads.** A port comes from the releases on its own GitHub page and from nowhere else. Every release is signed. The launcher checks the signature before it unpacks anything, and what doesn't fit is thrown away. Its own updates go the same way.

**Installing and updating.** The new files are laid out beside the old ones first and then put in place together. If the PC goes off in the middle, the next start puts everything back as it was.

**Your copy of the game.** The port's own program checks it. The launcher only reads it, for the check and for the names and icons of the trophies. It never changes it.

**What it talks to.** GitHub, to look for new versions and to get them. NVIDIA's file for DLSS comes from NVIDIA's own page there. The Discord app on your PC, while **Discord Status** is on, to show the game you play. That is all. There is no account, and nothing about you, your PC or your saves is sent. GitHub sees your internet address, as with every download.

**Logs.** They stay on your PC and leave out your user name and your PC's name. When a game closes by itself, the launcher adds to the game's own log how it ended and what Windows says about it.
