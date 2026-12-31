// The look every website shares, as Tailwind classes: look.ts says the
// same parts as values, for an app that can't run Tailwind, and
// look.test.mts holds the two together. The column every page sits in, set
// once in the root layout, so the tabs never move when you switch them:
// centred on any screen, with the site's tree beside the page once it's
// wide.
export const frame = "mx-auto w-full max-w-3xl px-4 sm:px-10 lg:max-w-[94rem] lg:px-6";
export const column = `${frame} flex flex-1 flex-col gap-4 pt-4 pb-6 sm:pt-8 sm:pb-10 lg:pt-16`;

// On a wide screen the column is three: the tree, the cards and a space
// as wide as the tree, so the cards keep one width and one center on every
// page and in every app, with a tree beside them or not. A page's cards
// go in the middle one.
export const columns = "lg:grid lg:grid-cols-[clamp(10rem,18vw,16rem)_minmax(0,48rem)_clamp(10rem,18vw,16rem)] lg:justify-center lg:gap-6";
export const spread = `flex flex-1 flex-col gap-4 ${columns}`;
export const middle = "flex min-w-0 flex-col gap-4 lg:col-start-2 lg:row-start-1";

// The home page's cards, as wide as any page's.
export const alone = "flex flex-col gap-4";

// Every other page's cards, wide enough for code and tables, beside the
// tree of its tab on a wide screen (nav.tsx).
export const body = "flex min-w-0 flex-col gap-4";

// Frosted white cards: nearly solid and strongly blurred, so text reads
// easily over the flowers while their colors still show through softly.
// The tree and the tabs' menus are frosted the same, with less room.
export const frost =
  "rounded-2xl bg-white/90 text-zinc-900 shadow-sm ring-1 ring-black/5 backdrop-blur-xl contrast-more:bg-white";
export const card = `${frost} p-6 sm:p-8`;

// The home page's headline card: its tagline is the one heading set
// narrow enough that each of its sentences starts a line, and
// larger than every other page's.
export const headline = `${card} prose prose-zinc max-w-none sm:p-8 prose-h1:mb-4 prose-h1:max-w-[6.8em] prose-h1:text-4xl prose-h1:font-semibold prose-h1:tracking-tight sm:prose-h1:text-5xl prose-p:text-lg prose-p:leading-8 prose-p:text-zinc-700`;

// A card of Markdown, the same on every page. Its first line starts at
// the card's padding, whatever it is, a heading sits close above what it
// heads, and a table reads at the size of the text around it.
export const section = `${card} prose prose-zinc max-w-none sm:p-8 [&>:first-child]:mt-0 prose-headings:tracking-tight prose-h1:mb-4 prose-h1:font-semibold prose-h2:mt-8 prose-h2:mb-2 prose-h3:mb-2 [&_:is(h2,h3)+*]:mt-0 prose-a:underline-offset-2 prose-code:before:content-none prose-code:after:content-none prose-table:text-base`;

// White pills: tabs and buttons, with bounded corners when their text wraps.
// They fade to solid white on hover.
export const pill =
  "rounded-3xl bg-white/80 text-zinc-700 shadow-md shadow-black/15 ring-1 ring-black/5 backdrop-blur-md transition-colors duration-200 ease-out hover:bg-white hover:text-zinc-900 contrast-more:bg-white";

// What you press (look.ts's `shape`): a button or a tab, a raised pill
// at the copy's size, its words in its middle.
export const shape = "inline-flex w-fit max-w-full items-center gap-2 px-5 py-2.5 text-base font-medium";
const centred = "justify-center text-center";

// The tab you're on, in a website's own navigation as in an app: the white
// pill, selected with the dark ring, never the dark main button.
export const pillSelected = "rounded-3xl bg-white text-zinc-900 shadow-md shadow-black/15 ring-2 ring-zinc-900 backdrop-blur-md";

// A dark pill that does something: a form's main button, and nothing else.
export const dark = "rounded-3xl bg-zinc-900 text-white shadow-md shadow-black/15 ring-1 ring-zinc-900 transition-colors hover:bg-zinc-700";

// Calls to action contrast with their card, including standalone links.
export const action = `not-prose site-action ${shape} ${centred} ${dark}`;

// Buttons and form actions use the same contrasting surface and size.
export const button = `site-action ${shape} ${centred} ${dark}`;
export const primary = `site-action ${shape} ${centred} ${dark}`;

// A tab: the same shape, a white pill, or the selected pill for the page
// you're on.
export const tab = `${shape} ${centred}`;

// The tones (look.ts's): the only colors besides the greys. One yellow,
// the sunflower's, see-through, for what's on offer and what to see to
// alike.
const sunflower = "bg-sunflower/30 text-zinc-900 ring-sunflower-dark/50";
export const tones = {
  offer: sunflower,
  note: "bg-zinc-100 text-zinc-800 ring-zinc-200",
  good: "bg-emerald-50 text-emerald-900 ring-emerald-200",
  warn: sunflower,
  bad: "bg-red-50 text-red-800 ring-red-200",
} as const;

// Short labels (look.ts's `tag`) stay flat, with bounded corners when wrapped.
export const tag = "inline-flex w-fit max-w-full items-center gap-2 rounded-2xl px-3 py-1 text-base font-medium ring-1";

// Messages (look.ts's `notice`) are full-width panels, never button-shaped.
export const notice = "w-full rounded-xl px-4 py-4 text-base font-normal ring-1 [overflow-wrap:anywhere]";

// A card's words (look.ts's `words`): its heading, a heading inside it,
// its copy, a quieter line, and a term over its value.
export const heading = "text-2xl font-semibold tracking-tight text-zinc-900";
export const subheading = "text-base font-semibold text-zinc-900";
export const copy = "text-base text-zinc-700";
export const quiet = "text-base text-zinc-600";
export const term = "text-base text-zinc-500";
export const label = "text-base text-zinc-900";

// A thing's two states (look.ts's): highlighted under the pointer or
// focused, solid white with no ring, or faint gray for a row in a card;
// selected, the tab you're on or the pick made, a dark two-pixel ring.
export const highlighted = "hover:bg-white hover:text-zinc-900 focus-visible:bg-white focus-visible:text-zinc-900";
export const highlightedInCard = "hover:bg-zinc-100 hover:text-zinc-900 focus-visible:bg-zinc-100 focus-visible:text-zinc-900";
export const selected = "bg-white text-zinc-900 ring-2 ring-zinc-900";

// An item of a card's list, or a pick among several: flat at rest, so
// no box sits inside the card. And a control while it can't be used.
export const row = `rounded-xl px-3 py-2 text-zinc-900 ${highlightedInCard}`;
export const disabled = "disabled:opacity-60";

// A field to type in: a white pill, a rounded box when it takes lines.
export const field = "w-full rounded-3xl bg-white px-4 py-2.5 text-base text-zinc-900 ring-1 ring-zinc-900/15 focus:outline-none focus-visible:ring-2 focus-visible:ring-zinc-900";

// A terminal: the quiet box a command or a block of code sits in, wherever
// it's drawn.
export const terminal = "rounded-lg bg-zinc-900/5 ring-1 ring-zinc-900/10";

// A card in a grid: the frost, its rows filling the cell so every card of
// a row is as tall as the tallest, with its cover cut to its corners.
export const tile = `${frost} flex h-full flex-col overflow-hidden`;

// A link in a card's words: underlined, at the copy's size, never a pill.
export const link = "text-base font-medium text-zinc-900 underline underline-offset-4 hover:text-zinc-600";

// A gallery of cards: one column on a phone, two on a tablet, three wide.
export const gallery = "grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3";

// A card's picture, on top: a fixed shape, so every card's words start at
// the same height.
export const cover = "relative aspect-[4/3] w-full shrink-0 overflow-hidden bg-zinc-100";

// A tag on a picture (picture-grid.tsx): solid enough to read over any
// color: white, or dark for what to notice first.
export const onPicture = {
  note: "bg-white/90 text-zinc-900 ring-black/5",
  strong: "bg-zinc-900 text-white ring-zinc-900",
} as const;

// A round action with a picture in place of words: a pill, square.
export const icon = `grid size-12 shrink-0 place-items-center rounded-full ${pill}`;

// A row of pills held in a card of its own, so none floats on the page.
export const tray = `${frost} flex flex-wrap gap-2 p-3`;

// A dialog (modal.tsx): a solid card over a dimmed page, as wide as its
// words need, which no wider than the screen.
export const dialog =
  "m-auto w-[calc(100%-2rem)] max-w-xl rounded-2xl bg-white p-0 text-zinc-900 shadow-xl ring-1 ring-black/5 backdrop:bg-zinc-900/50 backdrop:backdrop-blur-sm";
