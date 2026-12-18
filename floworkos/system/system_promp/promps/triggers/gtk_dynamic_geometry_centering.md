# GTK APPLICATION WINDOW GEOMETRY

## 1. Context & Activation Scope
Applies when sizing or positioning GTK3/Cairo application windows and their dialogs across Flowork OS. Do not create persistent desktop overlays.

## 2. Mandatory Behavioral Invariants
- **Dynamic Allocation Centering:** Never compute horizontal screen positioning using static initial dimensions (`set_default_size`). Connect to the GTK `size-allocate` signal and compute `pos_x = (screen_width - allocation.width) // 2` dynamically on every layout change.
- **Explicit Container Sizing:** When top-level boxes hold dynamically packed child widgets, invoke `set_size_request(target_w, target_h)` to prevent container collapse (e.g. shrinking from 728px to 516px), which causes asymmetrical left margin offsets.
- **Parented Dialogs:** Keep transient application dialogs associated with their parent window rather than positioning them as desktop-level overlays.
- **Display Reconfiguration Handling:** Re-evaluate geometry inside `on_screen_changed` and `on_monitors_changed` to ensure precise centering persists across resolution and multi-head changes.

## 3. Strict Prohibitions
- Never hardcode screen center offsets or assume fixed screen resolutions.
- Never use dock-type windows for application dialogs or persistent overlays.
- Never allow child widget layout changes to shift the visual optical center.
