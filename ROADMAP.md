# Roadmap

No dates. Order can change as we learn things. Design details are in the
[technical spec](TechSpecs.md) and [architecture notes](TechArchitecture.md).

## Done

- Window, CPU rendering and dirty-region repaint
- Flexbox layout, hover and click
- Generational node IDs

## Now: run a UI from the IR

- IR types, validation and schema hash
- Expression evaluator and reactive bindings, from a hand-built module
- `x-show`, class bindings and click events
- `x-if`, and `x-for` with keyed rows
- Scroll containers with a virtualized list (rows of one height)
- Single-line text inputs with `x-model`: keyboard editing, drag selection, IME, the clipboard, undo and a right-click menu
- State macros, the HTML compiler and hot reload

## Next

1. Accessibility
2. Components and computed methods (see [the plan](COMPILER_PLAN.md))
3. The rest of the `cindra` CLI: `new` and `ship`

## Phase 1 gate

Before packaging or advanced styling, one working slice has to meet the targets
in [section 10 of the spec](TechSpecs.md).

## Later

DevTools, async tasks, images and SVG.
