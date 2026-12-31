# Look

One set of values draws every Local Link interface, from its frosted cards to
its pills, tones, type, and wordmark. A website spells them as Tailwind
classes, and an app that can't run Tailwind reads the same values, so the two
match to the pixel.

## Parts

A page sits in one column under the wordmark, the sunflower beside the name
`local.link`. Every part on it is one of a few kinds, below.

### Column

The column sets where cards sit and how wide they are, the same in every app.
On a phone, cards fill the screen less a 16-pixel margin each side. From 640
pixels wide the margin is 40 pixels, up to 768-pixel cards. `cardsWidth` gives
the cards' width for a screen's width and the page's, which is the screen's
less any scrollbar.

### Three Columns

From 1024 pixels wide the column holds three. A side column on each side is
18% of the screen's width, between 160 and 256 pixels, and the cards sit
between them, 24 pixels apart, at most 768 pixels wide. A website shows its
page tree in the left side column, and a page without one leaves both sides
empty, so the cards keep one width and one center either way.

### Cards

Content sits in frosted cards: white at 90%, a 24-pixel background blur,
rounded 16-pixel corners, a faint one-pixel ring, and a small shadow. Text
reads easily over the flowers, and their colors still show softly through.

### Pills

White pills are the tabs and the buttons. Each is white at 80% with a
12-pixel blur, a ring, and a deeper shadow, and it turns solid white with
darker text under the pointer. The dark pill is a card's main action and its
calls to action, and nothing else. A website's own navigation marks the page
you're on as selected, as an app marks its tab. Pills use a radius capped at
24 pixels, so one-line controls stay round and wrapped labels keep readable
corners. Every button has one size, and every tab another. The bottom
page-navigation buttons use the default neutral pills.

### Calls to Action

Action links and form buttons contrast with their cards. Light appearance
uses a solid dark pill with white text. Dark appearance uses a solid white
pill with dark text. Hover keeps that contrast. Navigation and appearance
settings keep their own selected states. The shared `action`, `button`, and
`primary` recipes own these surfaces across the websites. The Previous and
Next buttons at a page's foot are the default neutral pills.

### Selected and Highlighted

A thing is highlighted while the pointer is over it or it has the keyboard's
focus. A highlighted pill or grid card turns solid white with the darkest
words. A highlighted row or flat tile inside a card, already on white, takes
a faint gray instead (`highlightedInCard`), so the highlight shows. Nothing
highlighted wears a ring. A thing is selected when it's the
tab you're on or the pick you made. A selected thing wears a dark two-pixel
ring, which nothing highlighted wears. The two states never look the same,
and neither looks like the dark main action.

### Rows and Fields

A row is one item of a card's list or one pick among several. A row is flat,
with no fill or ring, so spacing alone sets one row apart from the next, and
no box ever sits inside a card. A field is a white pill to type in, rounded
like a card when it takes several lines.

### Page Grid

The page grid lays cards in as many columns as fit, each at least 224 pixels
wide and 16 pixels apart. Each card in it pads its words by 24 pixels and
shows at most three lines of summary. On a website's collection of pages,
each grid card is a card of its own beside the page's other cards. A grid
inside a card lays the same columns with the same spacing, and each item is
a flat tile (`flatTile`), as a row of a card's list is: no fill, border, or
shadow at rest, so no card sits inside a card. `gridColumns` gives how many
columns fit in a width.

## Tones and Messages

What a page tells you, good or bad, takes a tone, sits in a notice, and
puts the button that acts on it on its own line.

### Tones

Tones are the only colors besides the zinc greys. A notice, a full-width line,
or a badge, a short label, takes one of four. Note, in zinc, is news that's
neither good nor bad. Good, in emerald, says something went well. Warn, in
amber, is something to see to, and bad, in red, says something failed. An
interface never picks another color for a label, a price, or a state, so a new
kind of message takes one of these tones, or the look gains a tone first.

### Messages and Actions

A notice is a full-width flat panel with 12-pixel corners and 16 pixels
of padding. A message uses normal copy weight and keeps its tone without
a button's shadow. Short badges use a compact label with a radius capped
at 16 pixels. Wrapped text keeps modest corners in both shapes.

### Message Actions

A message and the button that acts on it each take their own line. The
message is a paragraph, and its button sits below it, never at the end of the
sentence. "This didn't load." is one line, and Try Again is
the next. A button on its own line reads as a choice, while one trailing a
sentence reads as part of it.

## Words

Every interface writes in Geist, the websites' font, at three weights:
regular for text, medium for buttons and badges, and semibold for headings.
Text sizes follow Tailwind's scale. A card's heading is 24 pixels, set tight.
Its copy is 16 pixels in a dark grey, and a quieter line is 14 pixels in a
lighter one.

### Casing

Headings, buttons, and tabs are in title case: "Your Agents", "Create an
Agent", "Back to Agents". Short joining words such as "a", "of", and "with"
stay lowercase inside a title. Everything else, a badge, a notice, a label,
or a sentence, is in sentence case. No interface writes a label in capitals or
spaces its letters apart.

### Names

Each website's header names the site: `local.link`, `docs.local.link`, or `cloud.local.link`. The wordmark keeps its original centered position and links to that website's own home page. Navigation and one background controls button sit in the header. The button's right edge aligns with the main card through shared `frame` and `columns` recipes. Prose names the company and product Local Link, in title case. A product is Link and its name, such as Link Harness or Link Models, never Local Link Harness.

### Header Spacing

The navigation sits inside the same `frame` as the page. Its row keeps
the frame's side gutters when tabs overflow on a phone or tablet and
remains centered when it fits. Borders, shadows and focus outlines have
space. Appearance stays beside the wordmark, aligned with the main
card's right edge. They scroll away together while navigation stays
pinned 16 pixels from the top.

#### Initial Loading

Navigation reserves the same size before and after hydration. Its
scrolling viewport reaches the frame's outer edge. A 16 pixel gap
separates the header from the page content on initial load. Header
measurement updates the page tree and anchor offsets without changing
that gap.

### Dark Appearance

Dark Mode changes the entire website to black surfaces, white text, and neutral gray controls. White action pills use dark text. Selected and disabled appearance controls retain white text. Text and surfaces switch together to preserve contrast during appearance changes. The provider resolves saved appearance into the document's `data-theme` before paint. `web/packages/site/src/theme.css` themes the shared styles. Light appearance restores white cards and dark text. Geometry, spacing, photographs, and artwork retain their values.

## One Look, Two Spellings

The look's values live in `@link-web/site/look` (`web/packages/site/src/look.ts`),
which imports nothing, so any app can read it. It names each part in
Tailwind's own words: a card's fill is `white` at 0.9, its radius `2xl`, its
shadow `sm`. Beside it, `@link-web/site/card` (`card.ts`) spells each part as
Tailwind classes, such as `rounded-2xl bg-white/90 shadow-sm`.

### Tailwind

Tailwind CSS builds a stylesheet from the class names a page uses, each class
one style, such as `rounded-2xl` for 16-pixel corners. Tailwind defines its
colors in OKLCH, a color space browsers convert to the screen's sRGB as they
paint. The look keeps each color it uses in sRGB hex, the value a browser
paints.

### React Native

React Native draws native views from JavaScript and has no stylesheet, so it
can't read Tailwind's classes. An app built on it styles each piece from the
look's values instead. `css` turns a part into plain style values: a hex or
`rgba()` color, a radius, and a box shadow with the ring first, as Tailwind
stacks them. A background blur is CSS, so it shows on the web, and a phone
draws the rest.

### Held Together by a Test

`look.test.mts` reads Tailwind's own theme from the installed `tailwindcss`
package and holds every spelling to the look:

- every color converts to the look's hex, and every size, radius, shadow, and
  blur matches;
- each class string in `card.ts` holds the classes the look's recipe for that
  part names;
- the wordmark's CSS in `globals.css` uses the look's sizes, and `cardsWidth`
  gives the widths a browser measures for the column's classes;
- the page grid's CSS matches the look's grid, a flat tile is as flat as a
  row, and selected and highlighted never look the same.

A change to one spelling without the other fails `npm test`.

## Named Parts

**A class list written twice is a name in `card.ts`.** A page that copies the
same Tailwind into a second place drifts from the first, so the shared look
names it once: `terminal` for a command's box, `tile` for a card in a grid,
`tray` for a row of pills in a card, `icon` for a round action, `link` for a
link in a card's words, and `dialog` for a modal. Two components draw them
for every site: `picture-grid` (a gallery of cards, each a picture over a
title, words and actions) and `modal` (a dialog).

## Accessibility

Every shared piece names itself to assistive technology, and a new one does
the same.

- A modal is the browser's `<dialog>`: Escape, its Close button and a click
  on the dimmed page close it, the page behind it can't be reached, and focus
  returns to what opened it.
- A page starts with a skip link to its `main`, and each landmark has its own
  name: the tabs, the tree (Pages) and the previous and next pages differ.
- A link that opens a new tab says so to a screen reader, and a decorative
  picture is hidden from it.
- A change a person doesn't see, such as Copied after a copy or the count
  after a filter, is a `role="status"` line.

## Change the Look

Change a value or add a part in `look.ts` first, then spell it in `card.ts`,
and run the package's tests. A website picks up the class. An app styled from
the look picks up the value, with nothing of its own to change.

```sh
cd web/packages/site
npm test
```
