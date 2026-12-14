<p align="center">
  <a href="https://exortal.github.io/Xach/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="docs/media/xach-dark.svg">
      <img src="docs/media/xach-light.svg" alt="Xach" width="200">
    </picture>
  </a>
</p>

<p align="center"><strong>A file tripwire for Windows 10 and 11</strong></p>

<p align="center">
  <a href="https://github.com/Exortal/Xach/releases/latest/download/Xach-Setup-x64.exe"><strong>Download for Windows x64</strong></a>
  &nbsp; · &nbsp; <a href="https://exortal.github.io/Xach/#demo">Watch the 32-second demo</a>
  &nbsp; · &nbsp; <a href="#xach-vs-aba">Xach vs. ABA</a>
  &nbsp; · &nbsp; <a href="docs/guide.md">Read the guide</a>
</p>

Xach creates files that look like password exports, browser logins and other sensitive data. They contain no working credentials. When Windows signals access to one, Xach shows you the file and, when available, the app holding it open.

**[What's new in 0.1.12](https://github.com/Exortal/Xach/releases/tag/v0.1.12)** · Dragging the window no longer redraws the whole dashboard on every move. Alerts, resizing and display scaling changes still refresh it.

[![Xach showing the five steps of a successful local self-test](docs/media/report.png)](https://exortal.github.io/Xach/#demo)

<p align="center">
  <a href="docs/media/preview.png">Example alert</a> &nbsp; · &nbsp;
  <a href="docs/media/decoys.png">Decoy list</a> &nbsp; · &nbsp;
  <a href="docs/media/light.png">Light theme</a> &nbsp; · &nbsp;
  <a href="https://github.com/Exortal/Xach/releases/latest">Release notes and checksums</a>
</p>

## Try it on your PC

1. Install under your usual Windows account. On **Overview**, select **Run self-test** to see all five checks, from creating a temporary file to cleaning it up.
2. Open **Decoys** to see what's armed on your PC. Xach covers [16 general decoy types and nine browser families](docs/guide.md#what-is-monitored). Try **Preview alert** on Overview to practice with a fictional case.
3. Check **Settings → When an app opens a decoy**. On Windows 11, a fresh installation freezes one eligible background app and asks what to do. If you miss the prompt, Xach tries to [quarantine the verified executable after two minutes](docs/guide.md#process-controls). **Resume now** cancels the countdown. Upgrades keep your previous setting.
4. Click **Close to tray** to keep watching. New alerts bring the dashboard back. **Exit Xach** stops monitoring. Launch Xach again after signing in to Windows.

**Keep your antivirus enabled.** Backup tools and search indexers can trigger alerts. The app holding a file may differ from the app that opened it. A stealer can read real files first or miss the decoys entirely. Quarantine cannot undo an earlier transfer, and Xach has no built-in restore.

## Xach vs. ABA

You can set up Xach on a standard Windows account, check that it works and stop it from the tray. No administrator password or Windows service required.

| What matters to you | Xach 0.1.12 | A Better Antivirus 0.12.3 |
| --- | --- | --- |
| **Install as a standard user** | Installs in your account without elevation | Standard Windows setup requires admin rights |
| **Choose when it runs** | One tray app, no service or startup task | Auto-start service and sign-in tray app |
| **Preserve audit policy and PATH** | Leaves both unchanged | Enables file auditing and adds its folder to PATH |
| **Limit interruptions** | Freezes at most one eligible app on Windows 11, leaves network settings alone | Balanced mode can freeze a process tree and block its internet access |
| **Keep less private data in logs** | Omits command lines and network connections | Can record both for investigations |
| **Check for updates more often** | Checks on launch, on reopen and every six hours while running | Service checks after startup and about once a day |

[**Explore all 20 comparisons and sources →**](docs/aba-comparison.md) See how timed quarantine, temporary trust and self-tests work, and where ABA offers more coverage.

## Downloads and updates

The installer has no Windows publisher signature, so SmartScreen may warn you. [Check the SHA-256](docs/guide.md#verify-a-download) before running it. If an older copy hasn't updated, choose **Exit Xach** in the tray and run the latest installer once.

Installed copies verify the release signature and installer checksum. Open Xach with an update ready and a small popup gives you eight seconds to choose **Update now** or **Later**. Xach can also update in the tray. Pending alerts, freezes and self-tests delay installation. Check your version or turn off [automatic updates](docs/guide.md#automatic-updates) in **Settings → Updates**.

---

[Build from source](docs/guide.md#build-and-verify) · [How monitoring works](docs/guide.md#what-is-monitored) · [Report an issue](https://github.com/Exortal/Xach/issues) · [GPL-3.0](LICENSE)

Xach is a Rust rewrite based on [A Better Antivirus by Vulnix](https://github.com/vulnix0x4/a-better-antivirus/tree/b2bbf14614a6ff7dc64710eaba8bd5a1ca06d94a). Screenshots and demo show 0.1.7.
