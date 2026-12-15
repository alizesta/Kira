import { createHash } from "node:crypto";
import {
  lstat,
  mkdir,
  readFile,
  readdir,
  rename,
  stat,
  writeFile
} from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

process.env.NODE_ENV ??= "production";

const uiRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const distRoot = path.join(uiRoot, "dist");
const cacheRoot = path.join(uiRoot, ".cache");
const cacheFile = path.join(cacheRoot, "vite-build.json");
const force = process.argv.includes("--force") || process.env.KIRA_FORCE_UI_BUILD === "1";

const fixedInputs = [
  "index.html",
  "package.json",
  "package-lock.json",
  ".npmrc",
  ".nvmrc",
  "vite.config.js",
  "tsconfig.json",
  "tsconfig.js.json",
  "scripts/build-if-changed.mjs"
];
const inputDirectories = ["src", "packages", "catalogue", "public"];

async function collectFiles(directory, relativeDirectory = "") {
  let entries;
  try {
    entries = await readdir(directory, { withFileTypes: true });
  } catch (error) {
    if (error?.code === "ENOENT") return [];
    throw error;
  }

  const files = [];
  for (const entry of entries.sort((a, b) => a.name.localeCompare(b.name))) {
    if (entry.name === "node_modules" || entry.name === "dist" || entry.name === ".cache") continue;
    const absolute = path.join(directory, entry.name);
    const relative = path.posix.join(relativeDirectory, entry.name);
    if (entry.isDirectory()) {
      files.push(...await collectFiles(absolute, relative));
    } else if (entry.isFile()) {
      files.push({ absolute, relative });
    }
  }
  return files;
}

async function collectInputs() {
  const files = [];
  for (const relative of fixedInputs) {
    const absolute = path.join(uiRoot, relative);
    try {
      if ((await lstat(absolute)).isFile()) files.push({ absolute, relative });
    } catch (error) {
      if (error?.code !== "ENOENT") throw error;
    }
  }

  for (const directory of inputDirectories) {
    files.push(...await collectFiles(path.join(uiRoot, directory), directory));
  }

  const rootEntries = await readdir(uiRoot, { withFileTypes: true });
  for (const entry of rootEntries) {
    if (entry.isFile() && (entry.name === ".env" || entry.name.startsWith(".env."))) {
      files.push({ absolute: path.join(uiRoot, entry.name), relative: entry.name });
    }
  }

  return files.sort((a, b) => a.relative.localeCompare(b.relative));
}

async function fingerprintInputs() {
  const hash = createHash("sha256");
  hash.update(JSON.stringify({
    node: process.version,
    platform: process.platform,
    arch: process.arch,
    nodeEnv: process.env.NODE_ENV,
    viteEnvironment: Object.fromEntries(
      Object.entries(process.env)
        .filter(([name]) => name.startsWith("VITE_"))
        .sort(([a], [b]) => a.localeCompare(b))
    )
  }));

  for (const file of await collectInputs()) {
    hash.update("\0");
    hash.update(file.relative);
    hash.update("\0");
    hash.update(await readFile(file.absolute));
  }
  return hash.digest("hex");
}

async function collectOutputs(directory = distRoot, relativeDirectory = "") {
  const entries = await readdir(directory, { withFileTypes: true });
  const outputs = [];
  for (const entry of entries) {
    const absolute = path.join(directory, entry.name);
    const relative = path.posix.join(relativeDirectory, entry.name);
    if (entry.isDirectory()) {
      outputs.push(...await collectOutputs(absolute, relative));
    } else if (entry.isFile()) {
      const contents = await readFile(absolute);
      outputs.push({
        path: relative,
        size: contents.length,
        sha256: createHash("sha256").update(contents).digest("hex")
      });
    }
  }
  return outputs.sort((a, b) => a.path.localeCompare(b.path));
}

async function cacheIsUsable(cache, fingerprint) {
  if (cache?.version !== 2 || cache.fingerprint !== fingerprint ||
      !Array.isArray(cache.outputs) || cache.outputs.length === 0) {
    return false;
  }

  const currentOutputs = await collectOutputs();
  if (!currentOutputs.some(output => output.path === "index.html") ||
      currentOutputs.length !== cache.outputs.length) {
    return false;
  }

  return currentOutputs.every((current, index) => {
    const cached = cache.outputs[index];
    return cached &&
      cached.path === current.path &&
      cached.size === current.size &&
      cached.sha256 === current.sha256;
  });
}

const fingerprint = await fingerprintInputs();
let previousCache = null;
try {
  previousCache = JSON.parse(await readFile(cacheFile, "utf8"));
} catch {
  // A missing or malformed cache is a cache miss, never a build failure.
}

if (!force && await cacheIsUsable(previousCache, fingerprint)) {
  console.log("[UI] Sources and build inputs are unchanged; reusing the existing Vite dist output.");
  process.exit(0);
}

console.log(force
  ? "[UI] Forced frontend production build requested."
  : "[UI] Frontend inputs changed or cached output is incomplete; rebuilding Vite output.");

const { build } = await import("vite");
await build({
  configFile: path.join(uiRoot, "vite.config.js"),
  root: uiRoot,
  mode: "production"
});

const outputs = await collectOutputs();
if (!outputs.some(output => output.path === "index.html")) {
  throw new Error("Vite completed without producing dist/index.html.");
}

await mkdir(cacheRoot, { recursive: true });
const temporaryCache = cacheFile + ".tmp";
await writeFile(temporaryCache, JSON.stringify({
  version: 2,
  fingerprint,
  outputs
}, null, 2), "utf8");
await rename(temporaryCache, cacheFile);

console.log("[UI] Production output cached (" + outputs.length + " files).");
