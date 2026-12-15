import test from "node:test";
import assert from "node:assert/strict";
import {
  mkdtemp,
  mkdir,
  readFile,
  rm,
  writeFile
} from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";

const scriptSource = new URL("../scripts/build-if-changed.mjs", import.meta.url);

async function createFixture(t) {
  const root = await mkdtemp(path.join(os.tmpdir(), "kira-vite-cache-"));
  t.after(() => rm(root, { recursive: true, force: true }));

  const ui = path.join(root, "ui");
  const scripts = path.join(ui, "scripts");
  const source = path.join(ui, "src");
  const catalogue = path.join(ui, "catalogue");
  const vite = path.join(ui, "node_modules", "vite");
  await Promise.all([
    mkdir(scripts, { recursive: true }),
    mkdir(source, { recursive: true }),
    mkdir(catalogue, { recursive: true }),
    mkdir(vite, { recursive: true })
  ]);

  await writeFile(path.join(scripts, "build-if-changed.mjs"), await readFile(scriptSource));
  await writeFile(path.join(ui, "package.json"), '{"type":"module"}\n');
  await writeFile(path.join(ui, "index.html"), "<main>Kira</main>\n");
  await writeFile(path.join(ui, "vite.config.js"), "export default {};\n");
  await writeFile(path.join(source, "app.js"), "export const version = 1;\n");
  await writeFile(path.join(catalogue, "catalogue.js"), "export const catalogue = 1;\n");
  await writeFile(path.join(vite, "package.json"), '{"name":"vite","type":"module","exports":"./index.js"}\n');

  const fakeVite = [
    'import { mkdir, readFile, rm, writeFile } from "node:fs/promises";',
    'import path from "node:path";',
    'export async function build({ root }) {',
    '  const dist = path.join(root, "dist");',
    '  await rm(dist, { recursive: true, force: true });',
    '  await mkdir(path.join(dist, "assets"), { recursive: true });',
    '  const marker = path.join(root, ".build-count");',
    '  let count = 0;',
    '  try { count = Number(await readFile(marker, "utf8")); } catch {}',
    '  await writeFile(marker, String(count + 1));',
    '  await writeFile(path.join(dist, "index.html"), "<main>built</main>");',
    '  await writeFile(path.join(dist, "assets", "app.js"), "window.kira = true;");',
    '}'
  ].join("\n");
  await writeFile(path.join(vite, "index.js"), fakeVite);
  return { ui, source, catalogue };
}

function runBuild(ui, env = {}, args = []) {
  const script = path.join(ui, "scripts", "build-if-changed.mjs");
  const result = spawnSync(process.execPath, [script, ...args], {
    cwd: ui,
    encoding: "utf8",
    env: { ...process.env, ...env }
  });
  assert.equal(result.status, 0, result.stderr || result.stdout);
  return result.stdout;
}

async function buildCount(ui) {
  return Number(await readFile(path.join(ui, ".build-count"), "utf8"));
}

test("Vite cache builds once and skips unchanged source inputs", async t => {
  const { ui } = await createFixture(t);
  assert.match(runBuild(ui), /rebuilding Vite output/);
  assert.equal(await buildCount(ui), 1);

  assert.match(runBuild(ui), /reusing the existing Vite dist output/);
  assert.equal(await buildCount(ui), 1);
});

test("Vite cache rebuilds when application or workspace catalogue inputs change", async t => {
  const { ui, source, catalogue } = await createFixture(t);
  runBuild(ui);
  await writeFile(path.join(source, "app.js"), "export const version = 2;\n");
  runBuild(ui);
  assert.equal(await buildCount(ui), 2);

  await writeFile(path.join(catalogue, "catalogue.js"), "export const catalogue = 2;\n");
  runBuild(ui);
  assert.equal(await buildCount(ui), 3);
});

test("Vite cache detects output corruption and unexpected stale files", async t => {
  const { ui } = await createFixture(t);
  runBuild(ui);

  await writeFile(path.join(ui, "dist", "index.html"), "<main>BUILT</main>");
  runBuild(ui);
  assert.equal(await buildCount(ui), 2);

  await writeFile(path.join(ui, "dist", "stale.js"), "stale");
  runBuild(ui);
  assert.equal(await buildCount(ui), 3);
});

test("VITE environment changes invalidate the frontend cache", async t => {
  const { ui } = await createFixture(t);
  runBuild(ui, { VITE_KIRA_MODE: "one" });
  runBuild(ui, { VITE_KIRA_MODE: "two" });
  assert.equal(await buildCount(ui), 2);
});

test("explicit force flag bypasses a valid frontend cache", async t => {
  const { ui } = await createFixture(t);
  runBuild(ui);
  assert.match(runBuild(ui, {}, ["--force"]), /Forced frontend production build requested/);
  assert.equal(await buildCount(ui), 2);
});
