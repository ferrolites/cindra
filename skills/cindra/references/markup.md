# Cindra markup reference

Generated from the compiler by `cargo run -p cindra-compiler --example skill`. Do not edit by hand.

```text
CINDRA MARKUP REFERENCE
One file is one screen with a single root element. Write plain HTML with
Alpine-style attributes. There is no JavaScript. Everything not listed is a
compile error. Close every tag: `<div></div>`, never `<div />`.

ELEMENTS
main div section article header footer nav aside h1 h2 h3 h4 p span button label ul li
input (single line; type="text" or none)
input type="checkbox" (x-model a bool; a click flips it)
canvas (the app draws it with Window::canvas; needs an id, is empty, 300 by 150
        unless sized, not in x-for. `<canvas gpu>` is not supported yet and stays empty)
template (only with x-if or x-for)
An element holds text or elements, not both. Put text in a <span>.

ATTRIBUTES
class, id
x-text="expr"       text of an empty element; a RichText field shows its styles
x-show="expr"       keep the element, hide it while false
x-model="field"     on <input>: a text field (String), written as you type,
                    or on a checkbox a bool field
x-stick="bottom"    on a scrolling element: stay at the end as items are added,
                    unless the user has scrolled up. For chats and logs; its items
                    may differ in height, and all exist, so keep it to about 1000
:class="{ 'classes': expr }"   classes that apply while expr is true
@click="action(args)"   call a method of the app
@keydown.enter="action(args)"   on a text <input>: call it when Enter is pressed
<template x-if="expr">   mount its contents while expr is true
<template x-for="item in list" :key="item.id">   one copy per item; :key is required
<template x-for="(item, i) in list" :key="i">   i is the position, from 0
Not supported: x-data, x-ref, x-init, x-effect, x-transition, modifiers such as
.debounce or .stop, other keys, style="...", other attributes.

COMPONENTS
components/user-card.html, next to the screen, is <user-card></user-card> in it. The
name needs a `-`. The file is one root element, with its props before it:
<props name role="'Guest'" active="false"></props>
A prop with a default (a literal; text in quotes) may be left out. On the tag,
:name="expr" gives a value and name="text" gives text. Inside, only the props can be
read, not the app's fields or actions.
class, :class, id and events on the tag go to the root element; x-* do not.
<slot></slot> holds what is inside the tag, <slot name="foot"> the elements with
slot="foot", and what is in the <slot> itself shows if there is none.
<props text @copy> declares an event, @click="copy(text)" inside sends it with
one value or none, and @copy="save($event)" on the tag handles it.
<link rel="components" href="crate-name"> before the root brings the components of a
crate the app depends on. Their tags start with the crate's prefix.
Not supported: a component inside itself.

EXPRESSIONS
Fields of the app (`name`, `user.name`, `users[i]`), loop variables, numbers,
'text', true, false, `!`, `&&`, `||`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `+` and
parentheses.
`==` and `!=` accept an Option; everything else needs the plain type. Conditions
are bool. `+` adds numbers or joins text.
Not supported: `a ? b : c`, `.length`, `-`, `*`, `/`, assignment, method calls,
toggle(), set(). Put the logic in a method of the app.

CLASSES
flex hidden flex-row flex-col flex-wrap flex-1 grow shrink-0 overflow-y-auto overflow-y-scroll items-start items-center items-end items-stretch justify-start justify-center justify-end justify-between justify-around justify-evenly w-full h-full rounded rounded-md rounded-lg rounded-xl rounded-full text-xs text-sm text-base text-lg text-xl text-2xl text-3xl text-4xl text-5xl font-light font-normal font-medium font-semibold font-bold border border-0 border-2 border-4
gap-N w-N h-N p-N px-N py-N pt-N pr-N pb-N pl-N m-N mx-N my-N mt-N mr-N mb-N ml-N   (N is a number of 4 pixel units, such as p-4 or w-64)
bg-COLOR  text-COLOR  border-COLOR   COLOR is white, black, or FAMILY-SHADE
hover:bg-COLOR  active:bg-COLOR   (the element also needs a bg-* class)
FAMILY: slate gray zinc red green blue
SHADE: 50 100 200 300 400 500 600 700 800 900 950
A div stacks its children. Add `flex` to put them in a row.
A border takes room and is the same on every side.
Text starts at the top left of its box. To centre or right-align it, put it
in a <span> and give the parent flex justify-center items-center.
Not supported: grid, positioning, shadows, text-center, other variants.

STYLE SHEETS
Name a look you use more than once. Put <link rel="stylesheet" href="style.css">
before the root element; the path is relative to the HTML file. A rule is one class:
.btn { @apply px-4 h-10 rounded bg-blue-600; padding: 8px 16px; }
.btn:hover { @apply bg-blue-500; }
@apply lists utility classes. Properties: width height min-width min-height
max-width max-height padding margin (and -top -right -bottom -left) gap background
color font-size font-weight border (1px solid #333) border-width border-color
border-radius display (flex, block, none) flex-direction flex-wrap
flex-grow flex-shrink align-items justify-content overflow-y. Lengths are px, rem, %
or auto; colours are #rgb or #rrggbb. Only the background can change on :hover and
:active. Classes on an element apply in the order written, so the last one wins.
A class name must not be a built-in class.
Variables: declare them in :root { --accent: #2563eb; } and use var(--accent) or
var(--accent, #fff) as a property value. They work across all linked sheets, but
not inside @apply.
Not supported: other selectors, @media, @import, calc(), rgb(), !important, <style>,
style="...".

EXAMPLE
<main class="flex flex-col gap-2 p-4 bg-zinc-950 text-white">
  <input id="draft" class="w-64 h-8 px-2 rounded bg-zinc-800" x-model="draft" @keydown.enter="add()">
  <button class="px-3 h-8 rounded bg-blue-600 hover:bg-blue-500" @click="add()">Add</button>
  <p x-show="open" x-text="draft"></p>
  <div class="overflow-y-auto h-48 flex flex-col gap-1">
    <template x-for="(todo, i) in todos" :key="todo.id">
      <div class="flex gap-2 h-8 px-2 bg-zinc-900" :class="{ 'bg-blue-900': selected == todo.id }"
           @click="select(todo.id)">
        <span x-text="todo.title"></span>
        <template x-if="selected == todo.id"><span>*</span></template>
      </div>
    </template>
  </div>
</main>
```
