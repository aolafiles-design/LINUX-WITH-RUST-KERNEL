# FXCALC SOVEREIGN POSITION & RISK ENGINE INVARIANTS

## 1. Context & Activation Scope
Active when modifying or routing the Forex Position Size & Risk Calculator (`fxcalc.py`) or its CLI binary dispatcher.

## 2. Mandatory Behavioral Invariants
- **Canonical Engine Path**: Located exclusively at `/opt/floworkos/engine/fxcalc/fxcalc.py`. Never move to `/opt/floworkos/apps/`.
- **Binary Dispatcher**: `/opt/floworkos/bin/flowork-fxcalc` routes CLI args to headless JSON calculations; no-argument calls show CLI help.
- **Upstream Math Parity**: Preserve Stop Loss, High Price, Low Price, Risk Capital, Available Margin, Broker Leverage, Account Currency, and Pair Spread. Compute Avg, High, and Low variants with WCMA and Margin Utilization.
- **Commodity Invariants**: For Gold (`XAU/USD`), recognise `base_currency == "XAU"` ($0.10/pip/micro-lot) and normalize base-to-home exchange rate.

## 3. Strict Prohibitions
- Never omit Stop Loss, High Price, or Low Price features.
- Never hardcode uniform pip math across forex and commodity pairs.
- Never output unvalidated position sizes exceeding maximum leverage capacity.
