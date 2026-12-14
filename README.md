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
  &nbsp; · &nbsp; <a href="docs/guide.md">Read the guide</a>
</p>

Xach creates files that look like password exports, browser logins and other sensitive data. They contain no working credentials. When Windows signals access to one, Xach shows you the file and, when available, the app holding it open.

[![Xach showing the five steps of a successful local self-test](docs/media/report.png)](https://exortal.github.io/Xach/#demo)

<p align="center">
  <a href="docs/media/preview.png">Example alert</a> &nbsp; · &nbsp;
  <a href="docs/media/decoys.png">Decoy list</a> &nbsp; · &nbsp;
  <a href="docs/media/light.png">Light theme</a> &nbsp; · &nbsp;
  <a href="https://github.com/Exortal/Xach/releases/latest">Release notes and checksums</a>
</p>

## Try it on your PC

1. Install Xach under your usual Windows account. Choose **Run self-test** on Overview to see Windows catch a test file opening.
2. Select **Preview alert** to practice reviewing an example. Closing the dashboard keeps the monitor in the tray. Open Xach again after signing in to Windows.
3. Check **Settings → When an app opens a decoy**. On Windows 11, new installations freeze an eligible background app and ask what to do. If you miss the prompt, Xach tries to [quarantine the verified executable after two minutes](docs/guide.md#process-controls). **Resume now** cancels the countdown. Upgrades keep your previous setting.

**Keep your antivirus enabled.** Backup tools and search indexers can trigger alerts. The app holding a file may differ from the app that opened it. A stealer can read real files first or miss the decoys entirely. Quarantine cannot undo an earlier transfer.

## Downloads and updates

The installer has no Windows publisher signature, so SmartScreen may warn you. [Check the SHA-256](docs/guide.md#verify-a-download) before running it. If an older copy hasn't updated, choose **Exit Xach** in the tray and run the latest installer once.

Xach checks GitHub when you open it and every six hours. When you reopen Xach with a verified update ready, a small popup counts down eight seconds before restarting. Choose **Later** to wait until the next time you open it. Check your version or turn off [automatic updates](docs/guide.md#automatic-updates) in **Settings → Updates**.

---

[Build from source](docs/guide.md#build-and-verify) · [How monitoring works](docs/guide.md#what-is-monitored) · [Report an issue](https://github.com/Exortal/Xach/issues) · [GPL-3.0](LICENSE)

Xach is a Rust rewrite based on [A Better Antivirus by Vulnix](https://github.com/vulnix0x4/a-better-antivirus/tree/b2bbf14614a6ff7dc64710eaba8bd5a1ca06d94a). [Read the comparison](docs/aba-comparison.md). Screenshots and demo show 0.1.7.
