import test from "node:test";
import assert from "node:assert/strict";
import { fontCss, fontFaces } from "./font-picker.js";

const files = { "./fonts/Sahel-Bold.ttf": "/a.ttf", "./fonts/Estedad[wght].woff2": "/b.woff2" };

test("builds faces from file names", () => {
  assert.match(fontFaces(files, "sahel"), /url\("\/a\.ttf"\);font-weight:700/);
  assert.match(fontFaces(files, "estedad"), /font-weight:100 900/);
});

test("changes nothing when the font has no file", () => {
  assert.equal(fontCss(files, "mikhak"), "");
});
