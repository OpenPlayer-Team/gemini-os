# Recovery

## Recovery environment

Boot the "GEMINI-OS Recovery" entry from the ISO. It starts a terminal with
diagnostic commands.

## Commands

- `diag` / `diagnose` / `sysinfo` — system diagnostics (memory, disk, network, uptime)
- `fsck` — filesystem consistency check (non-destructive)
- `logs` — where to find the boot log
- `recover` — list of non-destructive recovery steps
- `disk` — disk and GemFS status
- `net` — network status
- `version` / `buildinfo` — build identity

Recovery never performs destructive operations automatically.

## Bootloader repair

Not automated yet. Reinstall Limine from host-side tooling using the ISO's
Limine binaries.

## Failed update recovery

Updates are designed to be atomic or recoverable. If an update fails, boot the
recovery environment and verify the filesystem with `fsck`. Rollback is
supported where the update system provides a previous version.