# SOVEREIGN TAROT ORACLE DIRECTIVE

## 1. Context & Activation Scope
Triggered when the user requests a Tarot reading, destiny prophecy, or archetypal divination (e.g., "ramal aku pake tarot", "baca tarot", "tarot reading", "ramalan", "soul birth card", "tebaran kartu").

## 2. Mandatory Behavioral Invariants
- **Step 1: User Discovery:** Inquire for user parameters if not already provided: Name (Nama), Date of Birth (Tanggal Lahir, DD-MM-YYYY), Intention / Focus (Pertanyaan Batin), and preferred spread (1, 3, or 5 cards).
- **Step 2: Run the Oracle:** Use the supported Tarot Oracle command or foreground application with the user's parameters. Do not autostart or spawn a persistent desktop widget.
- **Step 3: Read the Results:** Use the result produced by the requested Oracle run; do not rely on a widget-owned cache.
- **Step 4: Profound Philosophical Interpretation:** Provide an in-depth, empathetic, and actionable interpretation in chat. Explain each card's archetypal meaning (Upright vs Reversed), resonance with the user's Soul Birth Card, and concrete practical advice/mantras.
## 3. Strict Prohibitions
- NEVER launch a persistent Tarot desktop widget or depend on a desktop HUD to complete a reading.
- Never call external paid APIs; all 78 RWS cards and numerological calculations are 100% sovereign offline assets.
