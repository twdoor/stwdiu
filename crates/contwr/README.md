# Contwr

`contwr` is a borderless, editorial GPUI component library built on official `gpui = "=0.3.0"` and `gpui-base = "=1.1.0"`. It is app-agnostic and platform-agnostic (desktop and Android), designed to be embedded directly or extracted into its own repository.

## Highlights

- **Borderless tonal styling:** Controls (`Button`, `Switch`, `Slider`, `Checkbox`, `ColorSwatch`, `ColorPicker`, menus, selects, and Markdown blocks) use tonal fills (`Palette::control_bg`, `Palette::control_well`) and subtle elevation shadows instead of stroked borders.
- **Flexible surfaces & edge shadows:** Configure edge fade reach and paper/cutout shadow distance with ints, floats, or `Pixels` via `IntoPx` (`ScrollEdges::extent(28)`, `ScrollArea::edge_fade(24.0)`, `paper_shadows_with(10, cx)`, `paper_with(8.0, cx)`, `Cutout::shadow_extent(12)`), or globally via `Theme`.
- **Non-layout-shifting focus:** `FocusRing` and interactive controls render spread `BoxShadow` rings controlled by `Theme::focus_ring_width`.
- **Declarative & Lua/Luau UI:** Optional `lua` feature (`lua54` / `luau`) provides VM-agnostic UI builders with fluent chainable modifiers and custom host node hooks via `ViewNode<Ext>` and `ViewHost<Ext>`.
- **Rich Markdown & Canvas:** Bundled parser, AST, RaTeX math, Mermaid diagrams, `MarkdownRenderer`, and `InfiniteCanvas`.

## Board and editor components

- `canvas::Viewport` maps canvas coordinates to screen coordinates. `canvas::Pinch` tracks a moving touch midpoint and applies zoom within the host's limits. Keep one gesture state per canvas. `InfiniteCanvas` handles mouse, wheel and pinch input for arbitrary layers.
- `canvas::Frame`, `ResizeHandle`, snapping guides, connector routing and stroke geometry operate on coordinates. The host chooses which objects participate in selection, snapping and undo.
- `kanban::Layout<T>` collects lane and card bounds during layout. Use `destination` for both the insertion marker and the final drop. The index excludes the dragged card. `CardStack` scrolls a lane independently and `DragMotion` distinguishes a click from a drag.
- `controls::Picker` manages a search field and a virtualized result list. The host supplies ranked results and handles the selection. `display::gallery_tile` and `display::labeled_swatch` accept resolved content and support host click handlers.
- `markdown::list_edit` computes list continuation for physical and software keyboards, iterates task items and toggles checkboxes without changing surrounding text.

Document identifiers, persistence, platform storage, navigation and edit history belong to the embedding application.

## Quick start

```rust,ignore
contwr::init(cx)?;

let scroll = contwr::controls::ScrollArea::new("notes")
    .vertical()
    .edge_fade(28)
    .child(contwr::controls::Button::new("save", "Save").primary().tooltip("Save note"));
```

## Features

- `default = []`
- `test-support` — enables `init_for_tests` and `gpui`/`gpui-base` test support.
- `lua` — VM-agnostic `mlua` UI builder and parser module (`lua54` / `luau` enable vendored runtimes).

## Licensing

See [`THIRD-PARTY.md`](./THIRD-PARTY.md) for Apache-2.0 (`gpui-base`, `gpui-kit-assets`) and MIT (`markdown/` adaptation) notices.
