# Goal commands by client

Goal commands differ in judge and cap, so `goal render` takes the carrier
and the limit as arguments. Verified 2026-11-27:

- Claude Code: 4,000 characters; a small model judges the transcript. The
  Stop gate of hex-guard is confirmed live here only.
- Codex CLI: 4,000 characters.
- Copilot CLI, OpenCode, Kiro CLI and Antigravity CLI have a goal command.
- Cursor's was gated.

A client without a goal command takes the paste without the `/goal `
prefix. Re-check at each client minor release.
