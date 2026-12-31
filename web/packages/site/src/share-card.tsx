// The share card: what a link shows when it's posted, on X, in Messages
// or anywhere else that reads Open Graph. It's the header's wordmark,
// large, on sky blue: the sunflower, as tall as both lines, beside
// "local.link" (look.ts's `brand`), and the tagline centered under the
// name. Nothing else, so the
// card still reads as a thumbnail a few hundred pixels wide. Every
// website's card and every app's is this one; share.tsx gives a website's
// its tagline in the page's language.

import { existsSync, realpathSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { ImageResponse } from "next/og";
import { HeadArt } from "@link-flowers/browser/art";
import { brand, palette } from "./look";
import words from "../locales/en.json";

/** A share card's size, the one Open Graph and X's large card both show whole. */
export const shareSize = { width: 1200, height: 630 };

/** The websites' tagline, in English: what the card says under the wordmark. */
export const shareTagline = words.Tagline;

/** The wordmark's size on the card, in pixels: the name's type. */
const WORDMARK = 168;

/**
 * The tagline's size, as a share of the wordmark's: what sets "Own Your
 * Intelligence" exactly as wide as "local.link" in Geist, measured on the
 * rendered card. Another tagline needs its own.
 */
const TAGLINE = 0.38;

/** The flower's size, as a share of the wordmark's: larger than the header's, standing beside both lines. */
const FLOWER = 1.55;

/** Where Geist's semibold face sits inside an installed `geist`. */
const GEIST_FILE = "geist/dist/fonts/geist-sans/Geist-SemiBold.ttf";

/** The folders a module resolves packages from, nearest first: `start`'s `node_modules` and each parent's. */
function modules(start: string): string[] {
  const dirs = [];
  for (let dir = start; dir !== dirname(dir); dir = dirname(dir)) dirs.push(join(dir, "node_modules"));
  return dirs;
}

/**
 * Where Geist's file is, resolved as this package resolves `geist`: from
 * the app's folder, and from this package's own folder wherever the app's
 * workspace installed it, since a workspace may keep `geist` beside this
 * package and not beside the app. None when neither finds it.
 */
export function geistFile(cwd: string = process.cwd()): string | undefined {
  const site = modules(cwd)
    .map((dir) => join(dir, "@link-web/site"))
    .find((dir) => existsSync(join(dir, "package.json")));
  const from = [...modules(cwd), ...(site ? modules(realpathSync(site)) : [])];
  return from.map((dir) => join(dir, GEIST_FILE)).find((file) => existsSync(file));
}

/** Geist, the websites' typeface, when it's found; otherwise nothing is passed, and the renderer's own font draws the card. */
async function geist(): Promise<{ fonts?: { name: string; data: Buffer; weight: 600; style: "normal" }[] }> {
  const file = geistFile();
  return file ? { fonts: [{ name: "Geist", data: await readFile(file), weight: 600, style: "normal" }] } : {};
}

/** The card: the wordmark over `tagline`. */
export async function shareCard(tagline: string = shareTagline): Promise<ImageResponse> {
  return new ImageResponse(
    (
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          gap: Math.round(WORDMARK * 0.25),
          width: "100%",
          height: "100%",
          background: "#87ceeb",
          fontFamily: "Geist",
          fontWeight: 600,
          color: palette[brand.ink],
        }}
      >
        <HeadArt size={Math.round(WORDMARK * FLOWER)} />
        {/* Two lines of one width, flush left: the renderer draws the name's first letter its tracking in, so the tagline starts there too. */}
        <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 20 }}>
          <div style={{ fontSize: WORDMARK, lineHeight: 1, letterSpacing: `${brand.tracking}em`, paddingBottom: Math.round(WORDMARK * 0.08) }}>{brand.name}</div>
          <div style={{ marginLeft: Math.round(-brand.tracking * WORDMARK), fontSize: WORDMARK * TAGLINE, lineHeight: 1.1, letterSpacing: "-0.03em", color: palette["zinc-700"] }}>{tagline}</div>
        </div>
      </div>
    ),
    { ...shareSize, ...(await geist()) },
  );
}
