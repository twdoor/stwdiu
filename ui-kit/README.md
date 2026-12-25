# Contwr UI Kit (`crates/contwr`)

`contwr` is an app-agnostic, platform-agnostic borderless editorial GPUI component library built on official `gpui = "=0.3.0"` and `gpui-base = "=1.1.0"`. It powers Stwdiu today and is designed to be reused directly by other apps (such as `twck`) or extracted into its own repository.

## Architecture

- **Engine:** Official `gpui = "=0.3.0"` + `gpui_platform = "=0.3.0"` (desktop) and `itsbalamurali/gpui-mobile` (`a6d4262a4d2b5cb75faf609b9e325e4df08f78c4`, `gpui_renderer_wgpu = "=0.3.0"`, Android).
- **Behavior foundation:** `gpui-base = "=1.1.0"` (Apache-2.0 unstyled primitives from `longbridge/gpui-kit`, enabled with feature `"gpui-pre"` which selects official `gpui = "=0.3.0"` in `gpui-base 1.1.0`).
- **Icons:** `gpui-kit-assets = "=1.1.0"` via `icon_assets!`, bundling the 106 Lucide SVGs plus canonical kebab-case lookup and aliases (`known_icon_names`, `parse_icon_name`, `resolve_icon`).
- **Toolchain:** Rust `1.100` (`rust-version = "1.100"` in workspace manifests).
- **Design tokens:** Reference specification lives in [`tokens.toml`](./tokens.toml); runtime theme palettes, borderless tonal helpers (`control_bg`, `control_well`), `Tone`, `Motion`, `IntoPx`, radii (`corner_radius`, `page_radius`), and shadow metrics live in `crates/contwr/src/theme.rs`.

## Crate layout

```
crates/contwr/
  README.md                # Standalone crate overview
  THIRD-PARTY.md           # Apache-2.0 (gpui-base, gpui-kit-assets) & MIT (markdown port) notices
  src/
    lib.rs                 # init(cx), init_for_tests(cx), re-exports (incl. IntoPx, Motion), Tab/Shift-Tab bindings
    theme.rs               # Mode, Tone, Palette (tonal helpers), Theme, Motion, IntoPx, ActiveTheme, sync_base_theme
    icons.rs               # 106-icon Assets bundle, Icon, IconNameExt, known_icon_names, parse_icon_name, resolve_icon
    primitives.rs          # FocusNext/FocusPrev, FocusRing, FocusScope (FocusTrap), tab_stop, fuzzy, hold
    layout.rs              # column, row, icon, small_label, panel_message, preview_card, with_width, grid
    surfaces.rs            # Reveal, Cutout (configurable shadow/bg/radius/gutter), PanelOrigin, ScrollEdges, paper_with, paper_shadows_with
    search.rs              # SearchPanel, match_rank
    canvas.rs / plane.rs   # Frame, Viewport, Topic, InfiniteCanvas
    controls/
      button.rs            # Borderless tonal Button / ButtonVariant with tooltip & Styled support
      checkbox.rs          # Borderless Checkbox (checked / indeterminate) over gpui_base::Checkbox
      choice.rs            # Choice, marked_row, ProgressRing
      color_picker.rs      # Borderless ColorSwatch & ColorPicker with aligned channel sliders
      field.rs             # Borderless Field shell around TextInput (leading icon, trailing slot, clear button)
      icon_button.rs       # Square IconButton with variant/color/focus_handle/Styled & Cutout Tooltip
      input.rs             # TextInput over gpui_base::input (InputState / TextareaState + deferred ops)
      scroll.rs            # Scrollbar & ScrollArea (real ScrollEdges fades with configurable reach, color, insets, scrollbar mode)
      slider.rs            # Borderless Slider over gpui_base::slider::Slider (aligned indicator/thumb + keyboard focus)
      smooth_scroll.rs     # SmoothScroll wheel interpolation helper
      switch.rs            # Borderless Switch (Sm/Md/Lg, custom accent) over gpui_base::Switch
    overlays/
      tooltip.rs           # Cutout Tooltip (`contwr-tooltip`)
      menu.rs              # menu_item, styled_menu_item, menu_panel, menu_panel_with_width
      image_viewer.rs      # Generic zoom/pan/pinch ImageViewer (loader + on_close callbacks)
    display/
      mod.rs               # heading, text, badge, stat, progress_bar, key_value_list, data_table, bar_chart,
                           # callout, code_block, divider, empty_state, card, tabs, timeline, Countdown, Collapsible
    declarative/
      mod.rs               # StyleProps, Align, Justify, SurfaceKind, SelectOption, CustomNode, ViewNode<Ext>
      render.rs            # ViewHost<Ext>, render_view (keyed TextInput fallback, borderless DeclarativeSelect, Scroll edge_fade)
    lua/                   # Optional (`feature = "lua"`), VM-agnostic Lua 5.4 & Luau UI builders + parser
      mod.rs               # register_ui_module, UiModuleBuilder, make_node_table, attach_builder, raw_get helpers,
                           # parse_view_node, parse_view_node_with, fluent chainable metatable (incl. :edge_fade)
    markdown/              # MIT-adapted parser/AST/tree + RaTeX math + Mermaid diagrams + MarkdownRenderer
```

## Flexible edge shadows & borderless styling

- **`IntoPx`:** Lengths accept `Pixels`, `f32`, `f64`, `i32`, `u32`, `u16`, and `usize` — e.g. `.extent(28)`, `.edge_fade(16.5)`, `paper_shadows_with(12, cx)`.
- **Scroll edge fades:** `ScrollEdges` (vertical/horizontal, custom extent, color, start/end insets, opacity, `Styled`) and `ScrollArea::shadows()` / `.edge_fade(n)` / `.edge_fade_color(c)` / `.edge_fade_insets(start, end)`.
- **Paper & cutout shadows:** `paper_shadows_with(extent, cx)`, `paper_with(extent, cx)`, and `Cutout::{shadow_extent, bg, sheet_bg, radius, gutter}`. Passing `0` disables the shadow cleanly.
- **Theme defaults:** `Theme::{scroll_edge_fade, edge_shadow, edge_shadow_opacity, page_radius_scale, focus_ring_width, tooltip_max_width_px, motion}` plus `Theme::dark()`, `Theme::light()`, and `Theme::with_palette(...)`.
- **Borderless controls:** Buttons, switches, sliders, checkboxes, swatches, color pickers, selects, and Markdown boxes use `Palette::control_bg()` / `control_hover()` / `control_active()` / `control_well()` / `control_well_hover()` tonal surfaces and subtle shadows with no stroked borders.

## Reusing in another app (e.g. `twck`) & Lua/Luau plugin UI

1. **Pure UI + native Rust display widgets:**
   Depend on `contwr = { path = "..." }` (zero Stwdiu domain types, zero `gpui_platform` dependency). Call `contwr::init(cx)` at startup and use `controls::*`, `display::*`, `overlays::*`, `surfaces::*`, `layout::*`, and `search::*` directly.
2. **Declarative UI with host hooks:**
   Build a `ViewNode<Ext>` tree (`CustomNode` by default, or a typed host enum like Stwdiu's `StwdiuNode`) and render it via `contwr::declarative::render_view(node, id_prefix, &host, cx)`. Implement `ViewHost<Ext>` to wire action dispatch, optional input entity lookup (`None` falls back to built-in keyed state), link navigation, and custom domain widgets (`render_custom` + `is_full_bleed`).
3. **VM-agnostic Lua 5.4 / Luau plugin hooks:**
   Enable `features = ["lua"]` (and let the host app pick `lua54` or `luau` — or enable `contwr`'s `lua54` / `luau` feature directly when standalone).
   - **Low floor:** one-liner constructors such as `ui.button("Run", "run")`, `ui.card({ ui.stat("Open", 4) })`, `ui.input("q", "", "search")`.
   - **High ceiling:** composable `StyleProps` and fluent chainable modifiers (`:gap(8):pad(12):justify("between"):surface("card"):border(true):tooltip("..."):edge_fade(24)`), full kit controls (`slider`, `checkbox`, `select`, `icon_button`, `collapsible`, `scroll`, `box`, `spacer`, `empty`), icon/tone introspection (`ui.icons`, `ui.has_icon`, `ui.tones`), and host-registered domain builders (`UiModuleBuilder` / `attach_builder` / `make_node_table`) plus `ui.custom(kind, props, children)`.
   - All parser helpers use `raw_get` so metatable methods never collide with missing option keys.

## Key design rules

1. **Platform-agnostic & app-agnostic:** Never add `gpui_platform` or app-domain types to `crates/contwr` so both Android builds and sibling apps stay clean.
2. **Tokens over literals:** Palette colors, tonal fills/wells, radii, spacing, motion, and shadow defaults come from `cx.theme()` (`ActiveTheme`) and sync to `gpui_base::Theme` via `sync_base_theme`.
3. **Borderless & non-layout-shifting:** Controls separate via tonal fills, wells, and soft elevation shadows — never stroked borders. Focus rings use spread `BoxShadow` rings instead of toggling borders on focus.
4. **Explicit `Window` ownership for input mutations:** `TextInput::set_text` / `insert` require `&mut Window`; use `set_text_deferred` / `insert_deferred` when mutating without a `Window` (replayed on the next `render`).
5. **Direct Markdown hooks:** `MarkdownRenderer` supports `.paragraph(...)`, `.heading(...)`, `.list(...)`, `.image(...)`, `.code(...)`, `.body_px(Pixels)`, and `.line_spacing(f32)`.

## Licensing

- `gpui-base` and `gpui-kit-assets`: Apache-2.0.
- `crates/contwr/src/markdown/` parser/AST/tree/math/diagram modules adapted from MIT-licensed `ely-documents`.
- See `crates/contwr/THIRD-PARTY.md` for full attribution notices.
