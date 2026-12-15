// The share card finds Geist wherever the app's workspace installed it,
// beside the app or beside this package, and finds none without failing.

import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { geistFile } from "./share-card.tsx";

const FONT = "geist/dist/fonts/geist-sans/Geist-SemiBold.ttf";

/** A workspace of its own: an app at apps/docs, this package at packages/site, linked in as @link-web/site. */
function workspace(geistBeside: "app" | "site" | "none") {
  const root = mkdtempSync(join(tmpdir(), "share-card-"));
  const app = join(root, "apps/docs");
  const site = join(root, "packages/site");
  mkdirSync(app, { recursive: true });
  mkdirSync(site, { recursive: true });
  writeFileSync(join(site, "package.json"), "{}");
  mkdirSync(join(root, "node_modules/@link-web"), { recursive: true });
  symlinkSync(site, join(root, "node_modules/@link-web/site"));
  const font = { app: join(root, "node_modules", FONT), site: join(site, "node_modules", FONT), none: undefined }[geistBeside];
  if (font) {
    mkdirSync(join(font, ".."), { recursive: true });
    writeFileSync(font, "font");
  }
  return { root, app, font };
}

for (const beside of ["app", "site"] as const) {
  test(`Geist installed beside the ${beside} is found from the app's folder`, (t) => {
    const { root, app, font } = workspace(beside);
    t.after(() => rmSync(root, { recursive: true, force: true }));
    assert.equal(geistFile(app), font);
  });
}

test("no Geist anywhere is none, not an error", (t) => {
  const { root, app } = workspace("none");
  t.after(() => rmSync(root, { recursive: true, force: true }));
  assert.equal(geistFile(app), undefined);
});

