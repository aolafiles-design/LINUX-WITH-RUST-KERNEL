# CONNECTOR DYNAMIC MODEL SELECTOR & RESPONSIVE DESKTOP DOCTRINE

## 1. Context & Activation Scope
Triggered when developing, refactoring, or testing the Sovereign AI Connector (`flowork-connector`, `connector-rs`, or its browser dashboard), model synchronization endpoints, or compositor menu rules.

## 2. Mandatory Behavioral Invariants
- **Accessible Model Selector:** Keep model selection searchable and keyboard-accessible; group thinking variants (`Low`, `Medium`, `High`) to prevent long, cluttered lists.
- **Zero Dropdown Transparency:** Explicitly lock compositor menu rules (`popup_menu`, `dropdown_menu`, `menu`) to `opacity = 1.0; fade = false;` in `picom-quantum.conf` across runtime and system templates.
- **Autonomous Model Lifecycle:** The Rust backend (`models_sync.rs`) must periodically synchronize live CloudCode models into `models.json`. Newly detected models appear automatically; deprecated models disappear with zero manual edits.
- **Responsive Dashboard:** Account email and last-used values must truncate or wrap without forcing excessive page width. Header badges, tabs, and action bars must remain usable on laptop and narrow screens.

## 3. Strict Prohibitions
- Never allow popup or dropdown menus to render transparent or bleed background text.
- Never hardcode static model lists in the GUI without live fallback and automatic discovery.
- Never omit ellipsize or fixed sizing on user data columns that force window width expansion.
