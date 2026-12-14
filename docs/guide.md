# Xach for Windows

A local Windows 10/11 x64 tripwire monitor based on [A Better Antivirus](https://github.com/vulnix0x4/a-better-antivirus/tree/b2bbf14614a6ff7dc64710eaba8bd5a1ca06d94a). The installer has no Windows publisher signature. Keep your existing endpoint protection enabled.

**An alert means Windows signaled a conflicting operation on a synthetic file.** Search, backup and security tools may trigger alerts. A process holding the file when checked may differ from the original reader. A clean history says nothing about files outside the monitored files.

## Verify a download

Download [the installer](https://github.com/Exortal/Xach/releases/latest/download/Xach-Setup-x64.exe) and [SHA256SUMS.txt](https://github.com/Exortal/Xach/releases/latest/download/SHA256SUMS.txt) from the same [Exortal/Xach release](https://github.com/Exortal/Xach/releases/latest). Open PowerShell in the download folder and run

```powershell
$actual = (Get-FileHash -LiteralPath .\Xach-Setup-x64.exe -Algorithm SHA256).Hash
$expected = (Get-Content -Raw -LiteralPath .\SHA256SUMS.txt).Trim()
if ($expected -ne "$actual  Xach-Setup-x64.exe") { throw 'Checksum mismatch' }
Write-Output 'Checksum matches'
```

Stop if the hashes differ. Matching hashes check that you have the published bytes. They cannot establish who published them. Windows may display a SmartScreen warning because the installer has no Authenticode signature.

## Getting started

1. Run [Xach-Setup-x64.exe](https://github.com/Exortal/Xach/releases/latest/download/Xach-Setup-x64.exe) under your normal Windows account. Choose your shortcuts and select **Install**, then **Open Xach** on the last page. Only one monitor can use the journal at a time. Use a local fixed NTFS drive with an unredirected Local AppData directory and a graphics driver supporting OpenGL.
2. On **Overview**, check the armed count. **Coverage limited** means some files or browser installations could not be verified. Expand **Protection health** to see the last self-test, local history usage and **Recheck protection**. Open **Decoys** for per-file status and **Recheck applications and files** after resolving a problem.
3. On **Overview**, select **Run self-test**. The report shows whether Xach created a temporary decoy, armed its Windows file watch, read the file locally, detected the opening and removed the file. **Show report** reopens the latest checks. Earlier versions saved only a summary. This local test runs even while monitoring is paused and does not exercise malware blocking or process response.
   - **Preview alert** shows a fictional app and file. It sends no commands and creates no history entry. A new real alert closes the preview.
   - In **Decoys**, select a browser or file name to see its location and details. The single help icon beside **Browser protection** explains how Xach keeps decoys separate from your browser data.
4. Click **Close to tray** in the sidebar or the **×** on the title bar to keep Xach in the Windows notification area. Click the mint X icon near the clock or under **Show hidden icons** to reopen it. New alerts bring the dashboard back. Right-click the icon to pause, resume, or choose **Exit Xach** to stop monitoring and release temporary freezes. If the tray is unavailable, minimize the window instead. Launch Xach again after signing in. **Pause monitoring** persists across launches. Existing synthetic files stay on disk. Application registration checks can still retire them while paused.
5. Use **Review alerts** or select an entry in **History**. Check the time, affected file and available process details. **Allow once** acknowledges that single alert. It does not change Windows file permissions. **Trust this session** covers only this decoy type for the same running process, identified by PID and creation time. A different decoy can still raise an alert. Further matching observations remain in history. Use **Settings** to clear trust. Trust resets at exit.
6. In **History**, choose **Access alerts only** and **Still awaiting review** to find unresolved alerts. Open an alert to see its status, recent responses and suggested next step. **Copy summary** excludes file and program names, paths, identifiers and raw messages. **Copy details** can include private information.

### Process controls

**Settings → When an app opens a decoy → Freeze & ask, then quarantine after 2 minutes** is the default for a new history. Upgrading keeps your previous setting, including the old prompt-only default. Select the timed option to enable it on an existing installation.

On Windows 11, Xach can freeze one eligible background app at a time. Windows 10 can still show alerts. Timed quarantine requires a successful automatic freeze and a verified executable of up to 32 MiB.

1. The app stays paused while the alert and dashboard count down from two minutes. Closing the alert or hiding Xach in the tray leaves the countdown running.
2. **Resume now** cancels the countdown and releases the app without dismissing the incident. **Allow once** also marks it reviewed. Changing the response setting cancels automatic quarantine for this incident. Pausing monitoring or exiting Xach releases the freeze.
3. With no decision, Xach rechecks the paused app and its file at two minutes. If the checks pass, Xach stops the process, verifies the executable again and saves an encrypted copy before removing the original. A separate timer allows up to 30 extra seconds for checks before releasing the freeze. A failed check leaves the alert open for review. See **History** for the outcome.

Legitimate apps can trigger alerts. Stopping them can lose unsaved work. **Xach has no built-in restore for quarantined files.** Choose **Auto-freeze & prompt to delete** or **Freeze & ask what to do (Manual decision)** to require confirmation before removal. These modes, manual freezes and freezes without a verified executable last up to 30 seconds. **Auto-freeze & auto-quarantine** tries to quarantine immediately.

The engine checks a single current holder, process creation time, executable path, user and Windows session again before acting. Freeze and termination also restrict the executable location and signature result, reject critical processes, exclude common browsers and system paths, and check for top-level windows on the enumerated desktop. The action uses the checked process handle. These checks reduce risk but cannot identify every browser helper or rule out changes after the check. Access restrictions, protected processes and unavailable Windows APIs can prevent inspection or response. Do not elevate the app to work around a blocked action.

## What is monitored

Xach monitors only generated files. Its 16 general decoy types use private storage or separate folders under your home folder, Desktop, Documents, Downloads and Roaming AppData. Open **Decoys** and expand a name to check its full path. If Windows syncs one of these locations, a sync app could copy or open a decoy and trigger an alert. The browser catalog covers Chrome, Edge, Brave, Firefox, Opera, Opera GX, Vivaldi, Yandex and Waterfox. Each has synthetic login, cookie and session files. The files contain no usable credentials. A browser decoy uses an isolated, unregistered profile when the browser is installed. Xach can retire an offline decoy after installation. Software that reads only active profiles may never encounter a decoy.

Xach periodically rechecks applications. For registration-based checks such as Exodus it validates the local executable and checks its signature offline. A verified Exodus installation suppresses its wallet decoy. Browser checks use separate installation logic. Portable installations can lack registration and publisher details can change. Check **Decoys** for entries that could not be verified.

A stealer may read real files before touching a decoy or skip decoys entirely. Freezing a process can limit what it does next. It cannot undo earlier transfers. Keep your antivirus enabled.

Windows opportunistic locks can coalesce several opens, miss activity while rearming, or signal after a short-lived reader has already left. The holder query is best effort. An alert is neither a count of individual reads nor proof of theft. The monitor makes no latency guarantee. There is no service, startup task, Security log policy change, ETW collector, signed file-system minifilter, ELAM driver, online canary, or remote threat feed. System-wide pre-access enforcement would require separate driver engineering and signing. ELAM addresses early boot.

## Private storage and recovery

Private storage uses a protected access list for the current account and SYSTEM. The engine walks one path component per directory handle, refuses reparse points, checks final paths, ownership and link counts, and creates new files without replacing existing ones. Retirement checks the recorded file ID and generated bytes on the exclusive handle used for disposition. Unexpected content is preserved. A crash between file creation and journal commit can leave an untracked synthetic file.

`history.jsonl` stores settings, inventory and events. Its first line holds a DPAPI-protected random key. Each following record includes a keyed BLAKE3 digest chained to its predecessor. The journal is readable plaintext, including observed executable paths. It excludes command lines and real credentials. Control and directional formatting characters are filtered and display strings are bounded. Keep the file private. The chain can expose edits and broken records. It cannot detect every rollback or deletion, or protect against a malicious process acting with the same user's DPAPI access.

History shows the latest 256 events and up to 128 additional unresolved alerts. An active freeze stays visible. The remaining count appears in the review queue and older alerts become available as you review newer ones. Pending alerts survive restarts. Response details are limited to recent events. Overview warns at 80% capacity. The full journal is replayed on startup. Monitoring stops if a write would exceed 64 MiB or the journal cannot be safely used. There is no automatic rotation.

**Upgrade note.** Xach 0.1.1 reads existing 0.1.0 journals. Once it records linked responses, older builds can reject the journal. Avoid downgrading against the same data.

- For a lock error, exit any other instance and use **Try again**. For unavailable files, check the reason in **Decoys**. The worker retries temporarily unavailable entries about once a second.
- For integrity failures, unexpected permissions or unexpected redirects, stop the app and preserve the original folder for investigation. Do not follow suspicious links, edit journal lines or weaken permissions.
- For a full journal or an intentional reset, exit all instances. Once the directory has been verified as a regular, private local folder, rename the entire `ABA Watch` folder in place to a unique archive name. Keep that archive private. Relaunching creates new state with monitoring enabled and the two-minute quarantine policy. Archived decoys are no longer watched. Automatic merging and restoration are unsupported.

## Build and verify

Use Windows 11 x64, stable Rust with the MSVC toolchain, Visual Studio Build Tools with Desktop development with C++, and a Windows SDK with `rc.exe`. The tested compiler was Rust 1.99.0. Run from the folder containing the workspace `Cargo.toml`. For the packaged source, first enter `source`.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --component rustfmt --component clippy
cargo +stable-x86_64-pc-windows-msvc build --workspace --release --locked --quiet
```

The executable is `target\release\Xach.exe`. Build dependencies may need internet access on first use. The release executable is a GUI program. PowerShell can wait for its standalone local self-test and read the exit code.

```powershell
$probe = Start-Process -FilePath .\target\release\Xach.exe -ArgumentList '--self-test' -WindowStyle Hidden -Wait -PassThru
$probe.ExitCode
```

Zero means the probe succeeded. Standalone mode bypasses the journal and settings. It tests storage and a real read signal, without testing the entire desktop workflow.

```powershell
cargo +stable-x86_64-pc-windows-msvc fmt --all -- --check
cargo +stable-x86_64-pc-windows-msvc check --workspace --locked
cargo +stable-x86_64-pc-windows-msvc test --workspace --locked -- --nocapture
cargo +stable-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings
```

The first optional command exercises Windows 11 process controls on disposable child processes, including the full two-minute countdown. It requires an unsigned test binary in a qualifying user directory. The second uses a temporary copy of locally installed Microsoft Edge to check rejection of an unexpected publisher.

```powershell
cargo +stable-x86_64-pc-windows-msvc test -p aba-engine --test monitor owned_child --locked -- --ignored --nocapture
cargo +stable-x86_64-pc-windows-msvc test -p aba-engine --lib signed_image_from_another_publisher_is_withheld --locked -- --ignored --nocapture
```

The file symlink subcase reports a skip when Windows denies symlink creation. The junction, hard-link and rename checks run separately. Desktop tests exercise headless egui layout and control states. Interactive Windows usability, accessibility, display scaling, long-running reliability and independent security review remain release qualification work.

## Automatic updates

If you're on 0.1.7 or earlier, or if a newer copy missed an update, choose **Exit Xach** from the tray, run the [current installer](https://github.com/Exortal/Xach/releases/latest/download/Xach-Setup-x64.exe) once and reopen Xach.

Starting with 0.1.10, installed copies check GitHub when you launch Xach, reopen the dashboard from the tray or a shortcut, and every six hours while running. In **Settings → Updates** you can see your version, choose **Check for updates** or turn automatic updates off. Standalone builds outside the installation folder skip these checks.

- **When you open Xach**, a small popup counts down eight seconds once an update is verified. Choose **Update now** to skip the wait or **Later** to postpone that release until you reopen the dashboard. If you do nothing, Xach updates and reopens.
- **While you're using Xach**, a scheduled check can show the same popup without a countdown. Xach waits for you to choose **Update now** or close to the tray.
- **In the tray**, Xach can install a verified update and return to the tray. Closing to the tray respects **Later**. Updates wait until you've reviewed pending alerts and any freezes or self-tests have ended. Monitoring pauses briefly during installation.

The app uses Windows curl to fetch [update.txt](https://github.com/Exortal/Xach/releases/latest/download/update.txt). It verifies the Ed25519 signature with the [embedded public key](../desktop/update.pub), then fetches the installer only for a higher version. It checks the signed SHA-256 digest before caching in `%LOCALAPPDATA%\Xach\Updates` and again before running Setup. If you reopen offline, Xach can reuse a complete download after verifying the cached signature and checksum. GitHub receives normal HTTPS requests, including your IP address. Xach sends no history, filenames or alert details.

If a check fails, Xach shows the result in Settings and retries in 15 minutes. If Setup fails or you cancel it, reopen Xach and choose **Update now** to retry. Xach won't keep restarting to try the same installer.

## Windows installer

Choose **Exit Xach** from the dashboard or right-click the Xach tray icon and choose **Exit Xach** before manually installing an update or removing it through **Settings → Apps → Installed apps** (Windows 10 uses **Apps & features**). Setup uses `%LOCALAPPDATA%\Programs\Xach` for this account without elevation. The Start menu shortcut is selected by default. The Desktop shortcut is optional. Updating remembers these choices. Setup adds no startup task. Keep a portable copy closed when using the installed app.

Updates and uninstall leave preferences in `HKCU\Software\Xach` and private data in `%LOCALAPPDATA%\ABA Watch` intact, including history, quarantined files and decoys. Uninstall does not restore quarantined files. The app folder contains a managed copy of the source code and licenses. Make a separate copy before editing or building that source.

### Build setup

Use the Rust prerequisites above, Python 3.11+ and [Inno Setup](https://jrsoftware.org/isinfo.php) 6.7.3. The build finds `ISCC.exe` in the standard install locations or on PATH. For a custom location, set `$env:ISCC` to the compiler's full path. Run from the workspace root.

```powershell
python scripts/package.py
```

This runs `cargo build --release --locked --quiet`, verifies the x64 binary, runs its self-test, stages the source and third-party notices, and compiles `installer\Xach.iss`. Distribute `dist\Xach-Setup-0.1.12-x64.exe` with `dist\SHA256SUMS.txt`. The version comes from Cargo. The unsigned build may trigger a Windows SmartScreen warning.

### Unattended setup

```powershell
$setup = Start-Process -FilePath .\dist\Xach-Setup-0.1.12-x64.exe -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /TASKS=startmenu' -Wait -PassThru
if ($setup.ExitCode -ne 0) { throw "Setup failed with code $($setup.ExitCode)" }
```

Use `/TASKS=startmenu,desktop` for both shortcuts or `/TASKS=""` for neither. Omit `/TASKS` to use defaults or previously saved choices. If Xach is still running, exit it using the tray menu and select **Retry** in Setup. Closing the window hides it in the tray. Reopen Xach after the update to resume monitoring. Silent setup skips launching Xach and returns code 7 if the executable is in use. Setup rejects alternative `/DIR` destinations, nonempty folders on first install and downgrades.

### Verify the package

On a clean Windows test account, use PowerShell 7 and the standard Cargo target directory. The test performs a real install and uninstall. It stops if Xach is already installed or either shortcut exists.

```powershell
pwsh -NoProfile -File .\scripts\verify-installer.ps1 -Setup .\dist\Xach-Setup-0.1.12-x64.exe
```

The test checks the checksum, destination guard, Apps & Features entry, binary hash, installed self-test, update relaunches, shortcut targets and choices across reinstalls, preservation of an unrelated file and removal of installed files and shortcuts.

## Migration from ABA

See [Xach 0.1.12 vs. A Better Antivirus 0.12.3](aba-comparison.md) for the Windows setup, privacy, response and update differences, with links to both projects' sources.

The original migration reference is commit `b2bbf14614a6ff7dc64710eaba8bd5a1ca06d94a`. This repository contains an independent Rust rewrite.

| Upstream responsibility | Rust implementation |
| --- | --- |
| `cmd/aba`, `internal/cli`, alerts | `desktop` owns the native window, review flows, settings and command-line self-test. |
| `internal/baits` | `engine/src/decoy.rs` owns the catalog, registration checks, generation, verification and retirement. |
| `internal/instant`, event collection | `watch.rs` uses overlapped Windows oplocks and a holder query. Drop cancels and drains pending I/O. |
| Engine, classification, trust and response | `runtime.rs` serializes commands on a worker and publishes snapshots. `process.rs` owns Windows identity, signature and response checks. |
| Configuration and persistent state | `security.rs`, `vault.rs` and `journal.rs` handle Windows permissions, file boundaries, audit history and replay. |
| `installer`, `scripts`, `docs` | `desktop/build.rs` embeds version and icon resources. `scripts/package.py` builds the Windows installer with Inno Setup. |

eframe and egui provide a native window, an AccessKit integration and a Rust rendering path without a WebView. The desktop crate forbids unsafe code. A bounded command queue separates UI rendering from Windows I/O. The engine isolates native calls behind Rust functions with documented safety assumptions and owned handles.

The workspace is GPL-3.0-only. See `LICENSE` for upstream attribution and terms. The distribution includes third-party notices. Dependencies retain their own terms.
