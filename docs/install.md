# Install, update and uninstall

[Back to the main page](../README.md)

## What you need

- Windows 10 or 11, 64-bit.
- A graphics card with DirectX 12. Without one the launcher works too, only slower. The games need more, see [System requirements](requirements.md).
- Your own copy of each game you want to play. Which release and update of it you need is on the page of its port.
- About 35 MB for the launcher and up to 170 MB for each port, and room for the games' shaders and saves.

## Install

1. Download `Reshelve-Launcher-<version>.zip` from the [latest release](https://github.com/SulphurS16/Reshelve-Launcher/releases/latest).
2. Unzip it into a folder of its own, for example `C:\Games\Reshelve`. Don't use Program Files, where it can't update itself.
3. Start `Reshelve.exe`. If Windows says "Windows protected your PC", click **More info**, then **Run anyway**. The program has no certificate that Windows knows.

## Get a port and play

1. Open **All Games**, choose one and click **Install**. Ports you have already are found where they are and are in the list on the left. Where one isn't, click **Locate** on its page and choose its folder.
2. Click **Choose Game Folder** and choose your copy of the game. The port checks it and says what is missing.
3. Click **Prepare Shaders** and wait until they are ready. It takes a few minutes and is needed once, and again after a new graphics driver. Without it the game may stutter.
4. Click **Play**.

## Update

- A port with a newer version says **Update Available**. Its page shows what is new, and **Update** installs it. Your saves and settings are backed up first and stay as they are.
- **Go Back** in the menu with the three dots brings back the version before.
- **Update Automatically** in a game's settings installs new versions by itself while the game is closed. It is off until you turn it on.
- The launcher updates itself the same way. A newer version shows at the bottom of the library. **Update Automatically** and **Go Back** for it are in its own settings.

You can also unzip a new version of the launcher over the old one. Your settings stay.

## Uninstall

**Uninstall** in the menu with the three dots removes a port. Your saves stay unless you choose otherwise. Your copy of the game is never touched.

**Remove Everything** in the launcher's settings removes the ports it installed, all shortcuts and its own settings. Your saves and their backups stay unless you choose otherwise, and so do ports you unzipped yourself. Then delete the folder with `Reshelve.exe`, which opens by itself.

## Where things are

| What | Where |
| --- | --- |
| The launcher's settings and your play time | `%APPDATA%\Reshelve` |
| Its logs and its backups of your saves | `%LOCALAPPDATA%\Reshelve` |
| The ports it installs | the folder `Games` in your user folder, or the one you choose |
| The settings and saves of a game | where its port keeps them, see the page of the port |

To keep the launcher's own things in one place, put an empty file named `portable.txt` beside `Reshelve.exe`. All of them then go into the folder `data` there.
