# Xach vs. A Better Antivirus

**Want to watch your own Windows account without an admin prompt?** Xach installs for one user, leaves Windows audit settings alone and lets you stop monitoring from the tray. On Windows 11, it can also quarantine an eligible program if you miss the alert.

[Download Xach for Windows x64](https://github.com/Exortal/Xach/releases/latest/download/Xach-Setup-x64.exe) · [Watch the 32-second demo](https://exortal.github.io/Xach/#demo) · [Verify the installer](guide.md#verify-a-download)

These 20 comparisons cover [Xach 0.1.12](https://github.com/Exortal/Xach/releases/tag/v0.1.12) and [ABA 0.12.3](https://github.com/vulnix0x4/a-better-antivirus/releases/tag/v0.12.3) on Windows. Both have desktop apps, tray controls, decoy files, safe tests and signed update checks.

## Fewer changes to Windows

| Your priority | Xach | ABA |
| --- | --- | --- |
| Install without admin rights | Standard Windows account | Regular installer requests elevation |
| Keep the install personal | Installs under your Local AppData folder | Installs under Program Files |
| Choose when to start | Open Xach when you want it. Setup adds no startup task. | Service starts automatically. The tray app starts at sign-in. |
| Stop from the tray | **Exit Xach** ends monitoring. No background service remains. | The LocalSystem service runs independently of the tray app. |
| Preserve audit settings | Leaves Windows audit policy unchanged | Enables successful file system access auditing |
| Keep your existing PATH | No change to PATH | Adds the program folder to PATH |

**Start Xach each time you sign in.** Choose **Close to tray** to keep it watching when you close the dashboard. ABA’s service starts with Windows.

[How Xach installs](guide.md#windows-installer) · [Xach setup source](../installer/Xach.iss) · [ABA setup source](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/installer/aba.iss#L73-L79) · [ABA system changes](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/README.md#what-gets-changed-on-your-pc)

## If you miss an alert

If an eligible background app opens a decoy while you’re away, Xach can freeze it and start a two-minute countdown. This is the default for new installations on Windows 11. Closing the alert leaves the timer running.

| Your priority | Xach | ABA |
| --- | --- | --- |
| Set a deadline for a decision | After two minutes, rechecks the app and tries to quarantine its verified executable | Balanced mode freezes and blocks internet access for critical cases, and sends a notification for warnings |
| Limit what gets paused | Freezes at most one eligible background process at a time | Can freeze a process tree |
| Keep network settings unchanged | Adds no firewall filters | Can block a program’s connections or isolate the PC |
| Resume first, review later | **Resume now** cancels the timer and keeps the alert open. **Allow once** also marks it reviewed. | Offers a one-time unfreeze as well as trust rules |
| Trust only this run | **Trust this session** covers one running process and decoy type. It expires when Xach exits. | Can save trust for observed baits by signer, file hash or exact command |

**False alarms can stop legitimate apps.** Xach checks the paused app again and, if eligible, stops it and saves an encrypted copy before removing the original. The executable must be verified and no larger than 32 MiB. **There’s no built-in restore.** Choose a manual decision in Settings if you want to approve removal yourself. Upgrades preserve your choice. Windows 10 supports alerts only.

[Countdown and controls](guide.md#process-controls) · [Xach alert review](guide.md#getting-started) · [Xach response code](../engine/src/runtime.rs) · [ABA response modes](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/README.md#how-it-works) · [ABA one-time release](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/README.md#when-its-one-of-your-apps) · [ABA trust rules](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/internal/trust/trust.go)

## Less personal data to handle

| Your priority | Xach | ABA |
| --- | --- | --- |
| Keep arguments out of logs | Omits command lines from history | Can save command lines with the alert |
| Skip connection records | Keeps no record of the app’s network connections | Can capture connections for investigation |
| Ask for help without sharing paths | **Copy summary** uses fixed text and counts. It leaves out names, paths, IDs and raw messages. | Offers a detailed incident report for investigating what happened |
| Keep personal folders tidy | Groups its password notes in dedicated subfolders | Places password notes directly in Home, Desktop and Documents |

Xach still records executable paths in its local, plaintext history. Keep **Copy details** private. In **History**, filter by **Still awaiting review** to find pending alerts after a restart. Each alert has its own response history.

Open **Decoys** to inspect the files on your PC. Xach supports 16 general decoy types and nine browser families. Its synthetic browser files use separate profiles. Programs that only scan the top level of a folder or active profiles may miss those files.

[Xach storage](guide.md#private-storage-and-recovery) · [Decoy catalog](guide.md#what-is-monitored) · [ABA alert fields](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/internal/alerts/alerts.go) · [ABA file locations](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/internal/baits/catalog_windows.go) · [ABA reports](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/README.md#after-a-catch-did-it-take-your-real-data)

## Test it, inspect it and keep it current

| Your priority | Xach | ABA |
| --- | --- | --- |
| Practice inside the app | **Preview alert** opens a fictional case without running a command or adding a history entry | Offers a browser demo with fictional data and a guided test during setup |
| Check each step | **Run self-test** checks creation, arming, reading, detection and cleanup, even while paused. **Show report** reopens the results. | Its safe test demonstrates a simulated reader getting frozen |
| Check for updates more often | Installed copies check on launch, on reopen and every six hours while running | Service checks 5–20 minutes after startup, then every 24–26 hours |
| Finish reviewing before a restart | Updates wait for unresolved alerts, active freezes and self-tests | Service skips an update check during a freeze or network isolation |
| Inspect the app you installed | Installer includes the Rust source for the desktop app and engine, plus licenses | GitHub documents the CLI build and provides a separate app installer notice |

Reopen Xach with a verified update ready and you have eight seconds to choose **Update now** or **Later** before it restarts automatically. Xach can reuse a complete download offline after rechecking the signature and checksum. The installer itself has no Windows publisher signature, so SmartScreen may warn you.

[Xach self-test](guide.md#getting-started) · [Xach updater](../desktop/src/updates.rs) · [Packaging](../scripts/package.py) · [ABA safe test](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/README.md#install) · [ABA update schedule](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/internal/service/updater.go) · [ABA build instructions](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/README.md#building) · [ABA app notice](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/LICENSE-APP.md)

## When ABA is a better fit

Choose ABA if you need a service that starts with Windows, network isolation, richer incident reports or [automatic rollback after a failed update](https://github.com/vulnix0x4/a-better-antivirus/blob/v0.12.3/README.md#updates). ABA also offers Windows Arm64, macOS and Linux builds. Xach targets Windows 10 and 11 x64.

**Keep your antivirus enabled.** A legitimate app can open a decoy. The file holder Xach observes may differ from the original reader. A stealer could reach your real files first or skip decoys entirely. Quarantine cannot reverse an earlier transfer.

## How we checked

Reviewed on 14 December 2026 against both projects’ tagged GitHub sources and documentation. ABA’s website may distribute a newer build. We didn’t run ABA or benchmark either product’s speed, resource use or detection rate.

Xach is an independent Rust rewrite based on A Better Antivirus by Vulnix. The [ABA 0.12.3 source](https://github.com/vulnix0x4/a-better-antivirus/tree/b2bbf14614a6ff7dc64710eaba8bd5a1ca06d94a) matches the original migration reference. The GitHub tag archive and the reviewed ZIP share the same SHA-256 digest.

```
9a19cfe0900f5656f551555a67b875f22a8b396b5cc65cc10ab0d5fda71911c7
```
