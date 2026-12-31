// The look's values (look.ts) are Tailwind's theme, and the websites'
// classes (card.ts) say each of its recipes, so an app styled from the
// values looks as the websites do.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import * as look from "./look.ts";
import * as card from "./card.ts";
import { flowerDefaults } from "@link-flowers/shared/settings";

const theme = readFileSync(createRequire(import.meta.url).resolve("tailwindcss/theme.css"), "utf8");

/** A variable of Tailwind's theme, as written. */
function variable(name: string): string {
  const found = theme.match(new RegExp(`--${name}:\\s*([^;]+);`));
  assert.ok(found, `Tailwind's theme has --${name}`);
  return found[1].trim();
}

/** OKLCH, as Tailwind writes its colors, in sRGB hex, as a browser paints it. */
function hex(oklch: string): string {
  const [l, c, h] = oklch.replace(/^oklch\(|\)$/g, "").split(/\s+/).map((v) => (v === "none" ? 0 : parseFloat(v)));
  const L = l / 100, a = c * Math.cos((h * Math.PI) / 180), b = c * Math.sin((h * Math.PI) / 180);
  const lms = [L + 0.3963377774 * a + 0.2158037573 * b, L - 0.1055613458 * a - 0.0638541728 * b, L - 0.0894841775 * a - 1.291485548 * b].map((v) => v ** 3);
  const rgb = [
    4.0767416621 * lms[0] - 3.3077115913 * lms[1] + 0.2309699292 * lms[2],
    -1.2684380046 * lms[0] + 2.6097574011 * lms[1] - 0.3413193965 * lms[2],
    -0.0041960863 * lms[0] - 0.7034186147 * lms[1] + 1.707614701 * lms[2],
  ];
  return `#${rgb
    .map((x) => Math.min(1, Math.max(0, x)))
    .map((x) => (x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055))
    .map((x) => Math.round(x * 255).toString(16).padStart(2, "0"))
    .join("")}`;
}

const rem = (v: string) => parseFloat(v) * 16;

/** The sunflower's colors: the flowers' own petals, and the site's theme says them for Tailwind. */
const sunflower = { sunflower: flowerDefaults.petals.innerColor, "sunflower-dark": flowerDefaults.petals.outerColor } as const;

test("the palette is Tailwind's colors, and the sunflower's", () => {
  const styles = readFileSync(new URL("./globals.css", import.meta.url), "utf8");
  for (const [name, value] of Object.entries(look.palette)) {
    if (name in sunflower) {
      assert.equal(value, sunflower[name as keyof typeof sunflower].toLowerCase(), `${name} is the flowers' petal`);
      assert.match(styles, new RegExp(`--color-${name}: ${value};`), `globals.css's theme has ${name}`);
      continue;
    }
    const want = name === "white" ? "#ffffff" : name === "black" ? "#000000" : hex(variable(`color-${name}`));
    assert.equal(value, want, name);
  }
});

test("sizes, radii, shadows and blurs are Tailwind's", () => {
  for (const [name, { size, line }] of Object.entries(look.text)) {
    assert.equal(size, rem(variable(`text-${name}`)), `text-${name}`);
    const ratio = variable(`text-${name}--line-height`).match(/calc\(([\d.]+) \/ ([\d.]+)\)|^([\d.]+)$/)!;
    const lineHeight = ratio[3] ? parseFloat(ratio[3]) * size : (parseFloat(ratio[1]) / parseFloat(ratio[2])) * size;
    assert.equal(line, lineHeight, `text-${name} line height`);
  }
  for (const [name, px] of Object.entries(look.radius)) if (name !== "full") assert.equal(px, rem(variable(`radius-${name}`)), `radius-${name}`);
  for (const [name, px] of Object.entries(look.blur)) assert.equal(px, parseFloat(variable(`blur-${name}`)), `blur-${name}`);
  assert.equal(look.tracking.tight, parseFloat(variable("tracking-tight")));
  for (const [name, layers] of Object.entries(look.shadow)) {
    const want = layers.map(([x, y, b, s]) => `${x}${x ? "px" : ""} ${y}px ${b}px ${s}${s ? "px" : ""} rgb(0 0 0 / ${look.shadowOpacity})`).join(", ");
    assert.equal(variable(`shadow-${name}`), want, `shadow-${name}`);
  }
});

/** A paint as Tailwind's color class suffix: `white/90`. */
const color = (p: look.Paint) => (typeof p === "string" ? p : `${p[0]}/${Math.round(p[1] * 100)}`);

/** The classes a surface's recipe takes. */
function classes(s: look.Surface): string[] {
  return [
    `rounded-${s.radius}`,
    `bg-${color(s.fill)}`,
    `text-${s.ink}`,
    ...(s.ring ? [`ring-${s.ringWidth ?? 1}`, `ring-${color(s.ring)}`] : []),
    ...(s.shadow ? [`shadow-${s.shadow}`] : []),
    ...(s.shadowColor ? [`shadow-${color(s.shadowColor)}`] : []),
    ...(s.blur ? [`backdrop-blur-${s.blur}`] : []),
  ];
}

/** Tailwind's spacing class for pixels: `px-5` for 20. */
const space = (axis: "x" | "y", px: number) => `p${axis}-${px / 4}`;

function has(className: string, want: string[], what: string) {
  const got = new Set(className.split(/\s+/));
  for (const c of want) assert.ok(got.has(c), `${what} has ${c}: ${className}`);
}

test("card.ts says each recipe of the look", () => {
  has(card.frost, classes(look.frost), "frost");
  has(card.pill, [...classes(look.pill), `hover:bg-${look.pillHover.fill}`, `hover:text-${look.pillHover.ink}`], "pill");
  has(card.dark, [...classes(look.main), `hover:bg-${look.mainHover.fill}`], "dark");
  has(card.pillSelected, classes(look.pillSelected), "pillSelected");
  for (const name of ["action", "button", "primary"] as const) {
    has(card[name], classes(look.main), `${name} contrasts with a light card`);
    assert.ok(card[name].includes("site-action"), `${name} follows the shared dark appearance`);
  }
  has(card.field, [...classes(look.field), `text-${look.fieldRoom.size}`, space("x", look.fieldRoom.padX), space("y", look.fieldRoom.padY)], "field");
  has(card.selected, [`bg-${look.highlighted.fill}`, `text-${look.highlighted.ink}`, `ring-${look.selected.ringWidth}`, `ring-${look.selected.ring}`], "selected");
  has(card.highlighted, [`hover:bg-${look.highlighted.fill}`, `hover:text-${look.highlighted.ink}`, `focus-visible:bg-${look.highlighted.fill}`], "highlighted");
  has(card.highlightedInCard, [`hover:bg-${look.highlightedInCard.fill}`, `hover:text-${look.highlightedInCard.ink}`, `focus-visible:bg-${look.highlightedInCard.fill}`], "highlightedInCard");
  has(card.row, [`rounded-${look.row.radius}`, space("x", look.rowRoom.padX), space("y", look.rowRoom.padY), ...card.highlightedInCard.split(" ")], "row");
  assert.doesNotMatch(card.row, /\bring-|\bshadow-|\bbg-white\/\d/, "a row at rest is flat: no box inside a card");
  has(card.disabled, [`disabled:opacity-${look.disabled * 100}`], "disabled");
  for (const name of ["card", "cardWide"] as const) assert.ok(card.card.includes(name === "card" ? `p-${look.layout.card / 4}` : `sm:p-${look.layout.cardWide / 4}`), `card padding ${name}`);
  const l = look.layout;
  has(card.column, ["max-w-3xl", space("x", l.gutter), `sm:${space("x", l.gutterWide)}`, `gap-${l.gap / 4}`, `pb-${l.bottom / 4}`, `sm:pb-${l.bottomWide / 4}`, `lg:max-w-[${l.most / 16}rem]`, `lg:${space("x", l.gutterThree)}`], "the column");
  const side = `clamp(${l.side.least / 16}rem,${l.side.share * 100}vw,${l.side.most / 16}rem)`;
  has(card.spread, [`lg:grid-cols-[${side}_minmax(0,${l.column / 16}rem)_${side}]`, `lg:gap-${l.gapThree / 4}`, "lg:justify-center"], "the three columns");
  has(card.middle, ["lg:col-start-2"], "the cards' column");
  assert.equal(l.column, 768, "the column is Tailwind's 3xl");
  assert.equal(l.wide, 640, "wide is Tailwind's sm");
  assert.equal(l.three, 1024, "three columns is Tailwind's lg");
});

test("card.ts says each shape and tone", () => {
  for (const [name, t] of Object.entries(look.tones)) has(card.tones[name as look.Tone], [`bg-${color(t.fill)}`, `text-${t.ink}`, `ring-${color(t.ring)}`], `tone ${name}`);
  const shape = [`text-${look.shape.size}`, `font-${look.shape.weight}`, space("x", look.shape.padX), space("y", look.shape.padY)];
  for (const which of ["button", "primary", "tab", "action"] as const) has(card[which], shape, which);
  for (const name of ["tag", "notice"] as const) {
    const t = look[name];
    has(card[name], [`text-${t.size}`, `font-${t.weight}`, space("x", t.padX), space("y", t.padY), `rounded-${t.radius}`, "ring-1"], name);
    assert.doesNotMatch(card[name], /shadow/, `${name} is flat: nothing you read looks pressable`);
  }
  for (const [name, w] of Object.entries(look.words)) {
    const want = [`text-${w.size}`, `text-${w.ink}`, ...(w.weight === "normal" ? [] : [`font-${w.weight}`]), ...(w.tight ? ["tracking-tight"] : [])];
    has(card[name as keyof typeof look.words], want, name);
  }
});

test("there is one yellow, the sunflower's, see-through, so its pill never reads as a button", () => {
  assert.deepEqual(look.tones.warn, look.tones.offer);
  assert.equal(card.tones.warn, card.tones.offer);
  for (const name of Object.keys(look.palette)) assert.doesNotMatch(name, /amber|yellow|orange/, `${name}: no second yellow`);
  const fill = look.tones.offer.fill;
  assert.ok(Array.isArray(fill) && fill[0] === "sunflower" && fill[1] < 0.5, "the sunflower's fill is see-through");
});

test("type comes in two sizes: a card's heading, and everything else", () => {
  assert.deepEqual(Object.keys(look.text).sort(), ["2xl", "base"]);
  const sizes = /\btext-(xs|sm|lg|xl|[3-9]xl)\b/;
  for (const [name, value] of Object.entries(card)) {
    if (typeof value === "string" && !["headline", "section"].includes(name)) assert.doesNotMatch(value, sizes, `${name} has no size of its own`);
  }
});

test("selected and highlighted never look the same, and neither is the main action", () => {
  const pairs = [[look.pillHover, look.pillSelected], [look.rowHover, look.rowSelected], [look.tileHover, look.tileSelected], [look.flatTileHover, look.flatTileSelected]] as const;
  for (const [lit, picked] of pairs) {
    assert.notEqual(look.boxShadow({ ...look.row, ...lit }), look.boxShadow({ ...look.row, ...picked }), "a selected thing wears a ring a highlighted one doesn't");
    assert.equal(picked.ring, look.selected.ring);
    assert.equal(picked.ringWidth, 2);
    assert.notEqual((lit as look.Surface).ringWidth, 2, "nothing highlighted wears the selected ring");
  }
  assert.equal(look.pillHover.fill, look.highlighted.fill);
  assert.equal(look.rowHover.fill, look.highlightedInCard.fill, "a row in a card, already on white, highlights faint gray");
  assert.equal(look.tileHover.fill, look.highlighted.fill);
  assert.equal(look.flatTileHover.fill, look.highlightedInCard.fill);
  assert.notEqual(look.highlightedInCard.fill, look.frost.fill, "the gray shows on a card's white");
  assert.notEqual(look.pillSelected.fill, look.main.fill, "the tab you're on never looks like the main button");
  assert.equal(look.row.ring, undefined, "a row at rest has no ring");
  assert.match(look.boxShadow(look.pillSelected)!, /^0 0 0 2px #18181b/);
});

test("the page grid is the look's, in the websites' CSS and an app's columns", () => {
  const styles = readFileSync(new URL("./globals.css", import.meta.url), "utf8");
  const rule = (selector: string) => styles.match(new RegExp(`\\n${selector.replace(/[.:]/g, "\\$&")} \\{([^}]*)\\}`))![1];
  const g = look.grid;
  assert.match(rule(".page-grid"), new RegExp(`minmax\\(min\\(100%, ${g.least / 16}rem\\), 1fr\\)`));
  assert.match(rule(".page-grid"), new RegExp(`gap: ${g.gap / 16}rem;`));
  assert.match(rule(".page-card-copy"), new RegExp(`padding: ${g.room / 16}rem;`));
  assert.match(rule(".page-card-intro"), new RegExp(`-webkit-line-clamp: ${g.lines};`));
  const card = rule(".page-card"), hover = rule(".page-card:hover");
  const [fill, opacity] = look.tile.fill as readonly [look.Color, number];
  assert.equal(fill, "white");
  assert.match(card, new RegExp(`background: rgb\\(255 255 255 / ${opacity}\\);`));
  assert.match(card, new RegExp(`border-radius: ${look.radius[look.tile.radius] / 16}rem;`));
  assert.match(card, new RegExp(`backdrop-filter: blur\\(${look.blur[look.tile.blur!]}px\\);`));
  const shadow = (name: keyof typeof look.shadow) => look.shadow[name].map(([x, y, b, s]) => `${x}${x ? "px" : ""} ${y}px ${b}px ${s}${s ? "px" : ""} rgb(0 0 0 / ${look.shadowOpacity})`).join(", ");
  assert.match(card, new RegExp(`box-shadow: ${shadow(look.tile.shadow!).replace(/[()/.]/g, "\\$&")};`));
  assert.match(hover, new RegExp(`background: ${look.tileHover.fill};`));
  assert.match(hover, new RegExp(`box-shadow: ${shadow(look.tileHover.shadow!).replace(/[()/.]/g, "\\$&")};`));
  // As a browser lays the auto-fit grid: a phone's column holds one, the widest three.
  for (const [width, want] of [[295, 1], [464, 2], [644, 2], [704, 3]] as const) assert.equal(look.gridColumns(width), want, `${width} pixels`);
});

test("a grid inside a card is flat, as a card's list is", () => {
  for (const flat of [look.row, look.flatTile]) {
    assert.deepEqual(flat.fill, ["white", 0], "see-through at rest");
    assert.equal(flat.ring, undefined, "no ring at rest");
    assert.equal(flat.shadow, undefined, "no shadow at rest");
    assert.equal(flat.blur, undefined);
    assert.equal(look.boxShadow(flat), undefined, "no box inside a card");
  }
  assert.equal(look.flatTile.radius, look.row.radius);
  assert.equal(look.flatTileHover.shadow, undefined, "highlighted, it turns white and stays flat");
});

test("a website's own navigation marks the page you're on selected, never with the dark pill", () => {
  const nav = readFileSync(new URL("./nav.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(nav, /\bdark\b(?! one)/, "nav uses no dark pill");
  assert.match(nav, /lit \? pillSelected : pill/, "the tab you're on is the selected pill");
  assert.equal((nav.match(/\? selected :/g) ?? []).length, 2, "the tree's page you're on is selected");
});

test("a surface is CSS any renderer reads", () => {
  assert.deepEqual(look.css(look.pill), {
    backgroundColor: "rgba(255, 255, 255, 0.8)",
    color: "#3f3f46",
    borderRadius: 24,
    boxShadow: "0 0 0 1px rgba(0, 0, 0, 0.05), 0px 4px 6px -1px rgba(0, 0, 0, 0.15), 0px 2px 4px -2px rgba(0, 0, 0, 0.15)",
    backdropFilter: "blur(12px)",
  });
});

test("the wordmark's CSS is the look's", () => {
  const styles = readFileSync(new URL("./globals.css", import.meta.url), "utf8");
  const rule = (selector: string) => styles.match(new RegExp(`${selector.replace(/[.+]/g, "\\$&")} \\{([^}]*)\\}`))![1];
  const b = look.brand;
  assert.match(rule(".site-brand"), new RegExp(`font-size: clamp\\(${b.least / 16}rem, ${b.share * 100}vw, ${b.most / 16}rem\\);`));
  assert.match(rule(".site-brand"), new RegExp(`font-weight: ${look.weight[b.weight]};`));
  assert.match(rule(".site-brand"), new RegExp(`line-height: ${b.line};`));
  assert.match(rule(".site-brand"), new RegExp(`letter-spacing: ${b.tracking}em;`));
  assert.match(rule(".site-brand"), new RegExp(`padding: ${b.top / 16}rem 1rem ${b.below}em;`));
  assert.match(rule(".site-main"), new RegExp(`padding-top: ${look.layout.top}px;`));
  assert.match(rule(".site-brand a"), new RegExp(`gap: ${b.gap / 16}rem;`));
  assert.match(rule(".site-brand a"), new RegExp(`color: ${look.palette[b.ink]};`));
  assert.match(rule(".site-brand-flower"), new RegExp(`width: ${b.flower}em;`));
});

test("the cards' width is the column's, at every screen", () => {
  // As the websites measure it in a browser whose scrollbar takes 15 pixels.
  for (const [screen, want] of [[390, 343], [768, 673], [1280, 708], [1680, 768]] as const) {
    assert.equal(Math.round(look.cardsWidth(screen, screen - 15)), want, `${screen} pixels`);
  }
});
