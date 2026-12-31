# <img src="assets/fjaer.svg" width="34" alt=""> Fjær

A feather-light Windows app for Spotify: one small file, nothing to install, and a mini player that stays on top.
*Fjær* is Norwegian for feather.

![The mini player with a cover, the song's name, and buttons for previous, pause and next](assets/mini-player.png)

It shows Spotify's own web player, using the web engine that is already part of Windows. So it works with Free and
Premium, your playlists and liked songs are there, and you sign in on Spotify's real page.

## What it does

- **Mini player.** Play something and minimise the window: a small player takes its place. Drag it wherever you like,
  and click the cover to go back. Its cross switches it off, and **Mini player** in the feather's menu switches it on
  again.
- **Keeps playing when you close it.** Click the feather next to the clock to bring the window back, or right-click it
  for the menu. Windows hides new icons behind the small arrow (^) there. Drag the feather out to keep it in view.
- **Media keys** on your keyboard work as usual.
- **Nothing else.** No autostart, no updater, and no tracking by Fjær itself. Spotify's page still measures what you do,
  as it does in a browser.

## Getting it

1. Download `fjaer.exe` from the [latest release](../../releases/latest). It needs 64-bit Windows 10 or 11.
2. Your browser may hold the file back, because hardly anyone has downloaded it yet.
   - **Edge:** in the list of downloads, point at the file, click the three dots and **Keep**. Then click the small arrow
     on the **Delete** button and **Keep anyway**.
   - **Chrome:** click the file in the list of downloads, then **Download suspicious file**.
3. Open it, or [check it first](#is-it-safe). Windows may show a blue box, "Windows protected your PC". Click
   **More info**, then **Run anyway**.
4. Sign in with your email address and the code Spotify sends you. The Google button may refuse, because Google does not
   allow signing in inside other apps.

These warnings come up for every new small program without a paid signature, good or bad.

Fjær does not update itself. For a new version, first pick **Quit** in the feather's menu and delete the old `fjaer.exe`.
Then download the new one and put it in the same place. The warnings come again, but you stay signed in.

If Windows 11 has **Smart App Control** switched on, it blocks Fjær, and it has no exception for a single app. (On a new
PC it can also switch itself on later.) Leave it on, and use Spotify in your browser instead.

To find Fjær in the Start menu, pick **Quit** in the feather's menu and move `fjaer.exe` to a folder where it can stay.
Open it there, right-click the feather and pick **Show in Start menu**.

## Is it safe?

Being careful with random downloads is right. So here is what you can check instead of just believing it:

- **All of Fjær's own code is here.** It is about 2,600 lines, plus [one short script](src/bridge.js) that tells the mini
  player which song is on. The rest of the file comes from Rust itself, other open-source projects and Microsoft.
  [This list](THIRD-PARTY.md) has them all.
- **GitHub's machines build the file, not someone's PC.** Each release comes straight out of
  [this build](.github/workflows/build.yml). It makes the file twice to see that both come out the same, scans it with
  Microsoft Defender, and clicks through it the way a person would.
- **You can check your copy** before you open it. Press the Windows key, type `PowerShell` and press Enter. Paste this
  line and press Enter again. Scams ask for this too, but
  [this line](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/get-filehash) only reads
  the file and shows its number:

  ```powershell
  Get-FileHash $HOME\Downloads\fjaer.exe
  ```

  Then open the newest entry in [GitHub's list of what this build has made](../../attestations). The long number behind
  `sha256:` there must be the one you see. If not, delete the file. Capital or small letters make no difference.

None of this proves that a program is harmless, but anyone can read how it is made.

Fjær itself asks the internet for one thing: the cover of the current song, for the mini player. Everything else comes
from Spotify's page and from Microsoft's web engine, as it would in a browser (see [the small print](#the-small-print)).
Fjær does not look at your password or your account. It keeps its settings and your sign-in in one folder,
`%LOCALAPPDATA%\Fjaer`.

## Is it light?

Fjær itself is: the file is 0.4 MB, and it uses about 2 MB of memory. The rest is Spotify's page and Microsoft's engine.
All Fjær can do about those is let them doze while you are not looking. This is what GitHub's Windows machine measured on
31 December 2026, counted the way Task Manager does:

| Signed out | Fjær itself | With the engine and Spotify's page | Processor |
| --- | --- | --- | --- |
| Window open, nothing playing | 2 MB | 293 MB | 5 % of one core |
| Minimised, playing a test recording | 2 MB | 278 MB | 3 % of one core |
| Closed to the tray, paused | 2 MB | 146 MB | 1 % of one core |

Expect more when you are signed in. Someone else has
[measured that](https://github.com/new-Sinote/Rustify/blob/main/docs/PERFORMANCE_RESEARCH.md) on a Windows 11 PC, with
music playing: 374 MB for Spotify's page in a plain window like this one, and 575 MB for Spotify's own app. We have not
repeated that comparison.

If your browser is open all day anyway, Spotify in one of its tabs is lighter still, because much of the engine is running
there already.

## Good to know

- **Sound quality** is what Spotify gives its web player: 128 kbit/s on Free and 256 on Premium. Spotify's own app
  [goes higher](https://support.spotify.com/us/article/audio-quality/), up to lossless, and can play offline. If you
  need that, it is the better choice.
- **Songs from files on your own PC** do not play, because Spotify's web player cannot reach them.
- **Ads** on Free play as usual, and the next button does nothing until they are over.
- **When the music plays on another device**, the mini player shows the song but cannot pause it.
- **Windows does not say "Fjær" for the sound.** The volume mixer says "Microsoft Edge WebView2", because that is the part
  that plays it. The media pop-up of Windows 11 may say "Unknown app".
- **Windows N** needs Microsoft's
  [Media Feature Pack](https://support.microsoft.com/en-us/windows/media-feature-pack-for-windows-n-8622b390-4ce6-43c9-9b42-549e5328e407)
  to play music.

## Removing it

Untick **Show in Start menu** if you used it, pick **Quit** in the feather's menu, and delete `fjaer.exe`. Then open any
folder, type `%LOCALAPPDATA%` in the address bar, press Enter, and delete the folder `Fjaer` there.

## Building it yourself

With [Rust](https://rustup.rs) and Microsoft's C++ build tools, which the Rust installer offers to add:

```powershell
cargo build --release
```

The file ends up in `target\release`.

## The small print

Fjær is not made, approved or supported by Spotify. Spotify is a trademark of Spotify AB.

The web engine is Microsoft Edge WebView2, which includes Microsoft Defender SmartScreen. It collects information about
the pages you visit and sends it to Microsoft, as described in the
[Microsoft Privacy Statement](https://aka.ms/privacy) and under SmartScreen in
[User data and privacy in Microsoft Edge](https://learn.microsoft.com/en-us/legal/microsoft-edge/privacy). The engine also
sends Microsoft [data about how well it runs](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/data-privacy).

Fjær has the [MIT licence](LICENSE). The parts of other projects in it [have their own](THIRD-PARTY.md).
