# What Xach learned from A Better Antivirus

The most important gap was easy to miss. Xach kept just 256 recent events in the review window. Routine setup messages could displace an unresolved alert. A separate queue now keeps those alerts available until someone reviews them. A second change limits how much a single trust decision covers.

## Review scope

The supplied `a-better-antivirus-0.12.3.zip` contains 407 files, including 364 Go files and 113 Go test files. The version here comes from the filename. The archive's changelog starts at 0.10.2. The SHA-256 below identifies the exact input. Its publisher and release tag were not independently verified.

```
9a19cfe0900f5656f551555a67b875f22a8b396b5cc65cc10ab0d5fda71911c7
```

The review checked ZIP integrity, inventoried the Go packages, functions and tests, then traced selected implementations against Xach's Windows engine, UI and installer. It included the packaging and platform boundaries. No ABA programs, installation scripts or tests ran. The results describe source capabilities. They do not establish comparative detection rates, speed or resistance to tampering. The archive includes the GPLv3 license and a separate app notice. Xach implements the changes below in Rust without bundling the supplied Go code.

## Changes in Xach 0.1.1

Paths in the ABA column are relative to `internal/`.

| User need | ABA reference | Xach implementation |
| --- | --- | --- |
| Find an unresolved alert after a restart | `alerts/alerts.go` stores individual detections with IDs and review state. | `engine/src/journal.rs` rebuilds the unresolved queue during replay. History displays 256 recent events, up to 128 additional alerts and any active freeze. It reports the remaining count. Reviewing an older alert brings another into view. |
| Understand what happened to a program | `alerts/alerts.go` records actions and next steps. `autopsy/decide.go` distinguishes available evidence from uncertainty. | `runtime.rs` links actions, releases and failures to an alert ID. `insights.rs` shows recent linked responses in order, the current status and a suggested next step. Two alerts for the same PID stay separate. Historical observations alone cannot authorize a live action. |
| Trust a familiar app narrowly | `trust/trust.go` scopes rules to observed baits. | Trust now checks the process ID, creation time and decoy kind. Access to a different decoy can raise a fresh alert. Matching accesses remain in History. Trust ends when Xach exits and can be cleared in Settings. |
| Tell whether monitoring needs attention | `service/health.go` and `doctor/doctor.go` check installation health and support repairs. | Overview shows the last recorded self-test, unavailable coverage and journal use. A warning appears at 80% of 64 MiB. Recheck protection runs the existing reconciliation process. Running the self-test is a separate action. |
| Ask for help safely | `report/page.go` and `report/serve.go` provide incident reports. | Copy summary uses fixed text and counts. It excludes filenames, program names, paths, IDs and raw messages. Copy details remains available for private review. The clipboard is shared with other Windows applications. |

Older journals retain their authenticated encoding. Existing resolution records already carry an alert ID. Earlier actions without a structured link are left unassigned. Once new linked records are written, 0.1.0 may reject the journal. Response details outside the recent window remain on disk. Monitoring still stops at the journal size limit.

## Personal folders in Xach 0.1.5

ABA 0.12.3 places password notes directly in Home, Desktop and Documents and adds backup codes in Documents (`internal/baits/catalog_windows.go`). Its placement code checks for occupied names and can flag synced locations (`internal/baits/catalog.go`).

Xach already watched a password note in Documents and recovery codes on the Desktop. It now adds a home password list, Desktop sign-in notes and Documents backup codes. Each file contains unique dummy text. Desktop and Documents reuse the existing private folders. Home gets one new private folder. The Decoys screen groups files by location.

Private folders keep generated files together and let Xach check the folder identity on restart. Programs that read only files at the top of a folder can miss them. Sync tools may copy these files or trigger an alert. Xach does not detect every sync provider. Older versions cannot read journal entries for the new types, so avoid downgrading once monitoring starts.

## Other findings and priorities

| Area and ABA evidence | Decision for Xach |
| --- | --- |
| Browser lifecycle in `service/profiles.go`, `service/retire.go` and `baits/apply.go` | ABA moves crowded numbered profiles. Xach already uses separate randomized folders, verifies ownership and checks generated content before retirement. Keep that design. Test more installation and migration combinations in disposable Windows environments. |
| Background coverage in `service/service_windows.go`, `session/` and `notify/desktop_windows.go` | ABA can run independently of its interface. In Xach 0.1.2, closing the dashboard keeps monitoring in the Windows tray. New alerts reopen the dashboard. Exit Xach ends the process. Monitoring requires a running user session. |
| Event interpretation in `instant/`, `classify/`, `origin/`, `provenance/` and `procinfo/` | ABA has more context for classification. Xach relies on a Windows lock signal and a best-effort file holder observation. The holder can differ from the original reader. Keep the uncertainty visible. Evaluate false alarms with benign workloads before changing automatic actions. |
| Evidence and recovery in `recorder/`, `autopsy/`, `netrec/` and `winsec/` | ABA supports deeper investigation. Xach keeps a smaller local record. Prioritize recoverable journal rotation with interruption and replay tests before retaining additional private information. |
| Release integrity in `update/update.go`, `update/apply.go` and `service/updater.go` | ABA verifies signed release checksums and supports rollback. Xach generates an unsigned installer and SHA-256 checksum. Signing and tested rollback require a trusted release key and a journal compatibility plan before enabling updates. |
| Additional protections in `clipbait/`, `canary/`, `minertrap/`, `netguard/` and `notify/phone.go` | These introduce separate access, network or privacy decisions. Xach adds no clipboard monitoring, external callbacks, phone alerts or network controls in this release. |
| Platforms, configuration and testing in `ui/`, `config/`, `integration/`, `fanwatch/`, `eswatch/` and the installer scripts | ABA has a terminal interface, presets and code for multiple operating systems. Xach keeps its native Windows GUI. Its tests use temporary files, owned child processes and an installer round trip. They do not establish behavior on every Windows configuration. |

## How to check the changes

1. Run **Overview → Run self-test**, then open **Protection health**. Check the result after restarting Xach.
2. In **History**, select **Access alerts only** and **Still awaiting review**. Open an alert to review the response history. Compare **Copy summary** with **Copy details** privately.
3. Run `cargo test --workspace --locked --quiet` for replay, retention, live reader and UI tests. The separate Windows tests use `cargo test --workspace --locked --quiet -- --ignored --test-threads=1` and require supported browser registrations and disposable test executables.
4. Follow the [installer verification steps](../README.md) for the release binary, shortcuts, source files, reinstall and uninstall checks.
