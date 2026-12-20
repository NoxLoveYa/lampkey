# Presets: superseded design

Text replaced in [PRESETS.md](PRESETS.md). Kept for reference; the current rules are there.

## Detail card (v1)

Replaced by [PRESETS.md § Detail card (v2)](PRESETS.md#detail-card-v2) on 2026-12-20, after
the owner found the built card "a bit cheap". Renders: `mockup/shots/presets-library.png`,
`-light`, `presets-effect.png`.

- **Detail** (scrolls; the action row is pinned): preview card with the large keyboard
  (max 420 px wide), animated while visible; title + source chip (Built in / Yours / Online);
  meta line "by kiko · Profile · 2 layers: Per-key paint, Wave · 3.1 KB · made on Wooting Two
  HE (ISO)"; compatibility note; description; tags (click = search that tag); the reactive
  privacy note when a layer is reactive.
- **Preview:** "Preview on your <keyboard>" with keys matched by name. When keys are missing,
  it starts on "As made" (source layout), with a segmented control to switch.
- **Compatibility note:** ok "Works on any keyboard" (no keys), ok "Fits your <keyboard>",
  warn "N painted keys are not on your <keyboard>: <regions>. You choose where they go when
  you add it.", error "Not downloaded yet" when offline.
- Slint: the detail is `VerticalLayout { ScrollView { … }; ActionRow }`.
