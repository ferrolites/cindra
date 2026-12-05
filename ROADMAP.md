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
- Single-line text inputs with `x-model`, keyboard editing only

## Next

1. IME composition, clipboard and mouse selection in text inputs
2. Accessibility
3. State macros, HTML/CSS compiler and hot reload

## Phase 1 gate

Before packaging or advanced styling, one working slice has to meet the targets
in [section 10 of the spec](TechSpecs.md).

## Later

DevTools, async tasks, images and SVG.
