import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const uiRoot = path.join(repoRoot, "ui");
const nodeModules = path.join(uiRoot, "node_modules");
const stampFile = path.join(nodeModules, ".aone-install-state");
const lockInputs = ["package-lock.json", ".npmrc", ".nvmrc"];
const windows = process.platform === "win32";
const requiredBins = windows
  ? [".bin/vite.cmd", ".bin/tauri.cmd"]
  : [".bin/vite", ".bin/tauri"];

function runNpm(args, options = {}) {
  // npm is a .cmd shim on Windows. Launch cmd.exe explicitly instead of asking
  // Node to create a shell around an argument array (DEP0190 on modern Node).
  // All arguments are fixed internal npm flags/commands, never user input.
  const command = windows ? (process.env.ComSpec || "cmd.exe") : "npm";
  const commandArgs = windows ? ["/d", "/s", "/c", `npm ${args.join(" ")}`] : args;

  return spawnSync(command, commandArgs, {
    cwd: uiRoot,
    encoding: "utf8",
    ...options,
    shell: false
  });
}

async function dependencyFingerprint() {
  const packageJson = JSON.parse(await readFile(path.join(uiRoot, "package.json"), "utf8"));
  const dependencyContract = {
    packageManager: packageJson.packageManager,
    engines: packageJson.engines,
    workspaces: packageJson.workspaces,
    dependencies: packageJson.dependencies,
    devDependencies: packageJson.devDependencies,
    optionalDependencies: packageJson.optionalDependencies,
    peerDependencies: packageJson.peerDependencies,
    peerDependenciesMeta: packageJson.peerDependenciesMeta,
    bundledDependencies: packageJson.bundledDependencies,
    overrides: packageJson.overrides,
    os: packageJson.os,
    cpu: packageJson.cpu
  };

  const npmVersionResult = runNpm(["--version"]);
  if (npmVersionResult.error || npmVersionResult.status !== 0) {
    throw new Error("npm is unavailable: " + (npmVersionResult.error?.message ?? npmVersionResult.stderr));
  }

  const hash = createHash("sha256");
  hash.update(JSON.stringify({
    node: process.version,
    npm: String(npmVersionResult.stdout).trim(),
    platform: process.platform,
    arch: process.arch,
    dependencyContract
  }));

  for (const relative of lockInputs) {
    hash.update("\0");
    hash.update(relative);
    hash.update("\0");
    hash.update(await readFile(path.join(uiRoot, relative)));
  }
  return hash.digest("hex");
}

async function dependenciesAreReady(expected) {
  try {
    const actual = (await readFile(stampFile, "utf8")).trim();
    if (actual !== expected) return false;
    for (const relative of requiredBins) {
      await readFile(path.join(nodeModules, relative));
    }
    return true;
  } catch {
    return false;
  }
}

async function main() {
  const expected = await dependencyFingerprint();
  if (await dependenciesAreReady(expected)) {
    console.log("[UI] Lockfile, dependency contract and Node/npm runtime are unchanged; reusing node_modules.");
    return;
  }

  console.log("[UI] UI dependencies changed or incomplete; running npm ci.");
  const install = runNpm(["ci", "--no-audit", "--no-fund"], { stdio: "inherit" });
  if (install.error || install.status !== 0) {
    throw new Error("npm ci failed: " + (install.error?.message ?? "exit code " + install.status));
  }

  for (const relative of requiredBins) {
    try {
      await readFile(path.join(nodeModules, relative));
    } catch {
      throw new Error("npm ci completed but required tool is missing: " + relative);
    }
  }

  await writeFile(stampFile, expected + "\n", "utf8");
  console.log("[UI] Dependency install verified; future unchanged updates will reuse node_modules.");
}

main().catch(error => {
  console.error("[UI] Dependency preparation failed:", error.message);
  process.exitCode = 1;
});
