# Xach maintenance

Use RTK for supported commands where available. Use `rtk bypass` for unfiltered output.

When the owner asks for a completed Xach app update in this checkout, include the release in that task unless they request local work only.

1. Only publish to `https://github.com/Exortal/Xach.git`. Verify the push URL and the authenticated GitHub identity (`Exortal`, ID `118594080`) immediately before pushing. Do not switch accounts or push elsewhere.
2. Set a new numeric workspace version in Cargo.toml above all previous releases. Increment the patch by default. Refresh the local package entries in Cargo.lock and write user-facing changes in .github/release-notes.md. Keep the existing update key and the stable asset names.
3. Run cargo fmt --all -- --check, cargo test --workspace --locked and cargo clippy --workspace --all-targets --locked -- -D warnings on Windows. Use scripts/package.py to test packaging. Only run scripts/verify-installer.ps1 on a clean test account.
4. Review the full staged diff. Exclude unrelated edits, private files, keys and build outputs. Commit the intended changes and push main without force. Documentation-only changes need no version bump.
5. Follow the Windows release workflow through completion. Verify the new published version and run `cargo test -p xach --locked published_feed -- --ignored --nocapture`. Report the release link and any unresolved failures. Do not overwrite previous releases.
