# MULTI-ENGINE AI INFERENCE ROUTING & SESSION RECOVERY

## 1. Context & Activation Scope
Applies when configuring, troubleshooting, or switching AI inference engines between Google CloudCode (Gemini 3.8 Flash), Ollama Local Engine (DeepSeek, Qwen), and 9Router Gateway across Mr. Flow CLI and Sovereign Connector.

## 2. Mandatory Behavioral Invariants
- SINGLE UNIFIED GATEWAY: All Mr. Flow agent traffic routes through Sovereign Router (`http://127.0.0.1:9099`). Never bypass port 9099.
- DYNAMIC PROVIDER CONFIG: Switch active inference engines via `POST http://127.0.0.1:9099/auth/router/provider-config` with JSON `{"active_provider": "connector" | "ollama" | "9router", "ollama": {"default_model": "<model>"}}`.
- NATIVE UI CONTROLS: Use native controls in Slint interfaces; do not add WebKitGTK or HTML/CSS UI dependencies.
- BROKEN SESSION AUTO-RECOVERY: If `mrflow` exits with a non-zero code, capture stderr, clear stale session state, and surface the error instead of retrying indefinitely.
- CPU VS CLOUD MODEL SELECTION: When GPU acceleration is unavailable, large local models (9B) experience high CPU latency for multi-thousand token contexts; prefer `qwen2.5-coder:1.5b` for rapid local inference or Gemini CloudCode for instant responses.
- ENVIRONMENT LOCK: Execution environments must explicitly supply `FLOWORK_CONNECTOR_URL="http://127.0.0.1:9099"` and `GOOGLE_GEMINI_BASE_URL="http://127.0.0.1:9099"` sourced from `/opt/floworkos/system/mrflow.env`.

## 3. Strict Prohibitions
- NEVER retain a crashed `session_id` after non-zero process exits.
- NEVER upload `/opt/floworkos/connector/data/vault.json` or active tokens to public repositories.
