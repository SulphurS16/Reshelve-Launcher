Reshelve Launcher @VERSION@
One launcher for SulphurS16's PC ports. It gets them from GitHub, keeps them up
to date and plays them with your own copies of the games. Nothing of any game is
included.


START
1. Unzip everything into a folder of its own, not into Program Files.
2. Start Reshelve.exe.
3. Open All Games, choose one and press Install.
4. Choose your game folder, prepare the shaders and press Play.

Windows may warn about an unknown program, as it does for every new one that
isn't sold. Choose "More info" and "Run anyway".
To check your download, compare its SHA-256 with the one on the release page.
    certutil -hashfile Reshelve-Launcher-@VERSION@.zip SHA256
The SHA-256 of Reshelve.exe itself is
    @PROGRAM@


YOUR PC
Windows 10 or 11, 64-bit
A graphics card with DirectX 12. Without one the launcher works too, only slower.
What a game needs is on the page of its port


GOOD TO KNOW
- Ports you unzipped yourself are found where they are. Where one isn't, press
  Locate.
- Updates come by themselves only where you say so, for each game and for the
  launcher.
- Everything works with a controller too. For a TV there is Big Screen in the
  settings.
- The settings also put the launcher on your desktop, into the Start menu and into
  Steam.
- The launcher talks to GitHub, and to the Discord app on your PC while its
  status is on. There is no account and nothing is collected.
- Its settings and your play time are in %APPDATA%\Reshelve, its backups and logs
  in %LOCALAPPDATA%\Reshelve. With a file named portable.txt beside Reshelve.exe
  all of it is in the folder data there.
- To update by hand, unzip the new version over the old one.
- Something is wrong with the launcher? Report a Bug and Open Logs are in its
  settings. What goes wrong in a game belongs on the page of its port, with the
  log that Open Logs beside Play marks.
- Remove Everything in the settings takes it off your PC, with all it put there.


Copyright (C) 2026 SulphurS16
Reshelve Launcher is free software under the GNU General Public License, version
3 or later (LICENSE.txt), and comes without any warranty. Its source is at
https://github.com/SulphurS16/Reshelve-Launcher, and what it is built with keeps
its own licenses, in the folder licenses. It is not affiliated with the makers
of the games.
