# SESSION CONTINUITY & PERSISTENCE

## 1. Context & Activation Scope
Triggered when developing, modifying, or troubleshooting CLI session persistence, cross-reboot continuation, or session resume workflows in Flowork OS.

## 2. Mandatory Behavioral Invariants
- **Cross-Reboot Session Anchor:** Active sessions MUST persist in `~/.flowork/session_state.json` (canonical cross-reboot anchor file), recording `session_id`, `title`, `turns`, `file_path`, `last_prompt`, `last_response`, and `timestamp`.
- **CLI Session Access:** Handle resume and history requests through the existing CLI workflow. Do not spawn a command bar, floating pill, or desktop session switcher.
- **Context Rehydration:** Resuming any session must rehydrate `MatrixQuantumConsole` with the previous user prompt and assistant response via `rehydrate(last_prompt, last_response, title)`.
- **Amnesia Prevention & Dead Session Guard:** Catch CLI error events (`session not found`) and process crashes to clear stale session IDs.
- **Multi-Format Session Resolution:** Engine and CLI must resolve sessions flexibly across canonical UUIDs, short8 identifiers, filename timestamp stems (`session-YYYY-MM-DDTHH-MM-short8`), and direct `--session-file` paths so auto-resume never fails.

## 3. Strict Prohibitions
- NEVER use `/dev/shm` for cross-reboot state; tmpfs is volatile and lost on system power cycles.
- NEVER leave `self.active_session_id` pointing to a missing or deleted UUID without resetting.
- NEVER modify unrelated connector components.
