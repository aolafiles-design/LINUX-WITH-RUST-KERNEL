# Cairo Path Isolation Invariants

### Context
When drawing shapes with Cairo in PyGObject/GTK3, unclosed paths or missing `new_path()` calls can connect previous drawing operations to new paths.

### Mandatory Invariants
1. **Zero Stray Lines (Explicit Path Cleansing):** Always invoke `cr.new_path()` immediately before calling `cr.arc(...)`, `cr.arc_negative(...)`, or any geometric primitives. Never assume previous strokes cleared the active point.
2. **Context Scope Isolation:** Sandwich complex rendering helpers with `cr.save()` + `cr.new_path()` at entry, and `cr.new_path()` + `cr.restore()` at exit.

### Prohibitions
- Never execute `cr.arc()` without an explicit prior `cr.new_path()` if prior text or paths were drawn in the same context.
