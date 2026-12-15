import { access, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const entryFiles = [
  "ARCHITECTURE.md",
  "docs/ARCHITECTURE.md",
  "docs/ARCHITECTURE_FA.md",
  "docs/README.md",
  "docs/README_FA.md"
];

const failures = [];
const linkPattern = /!?\[[^\]]*\]\(\s*(?:<([^>]+)>|([^\s)]+))/g;

for (const relativeFile of entryFiles) {
  const sourcePath = path.resolve(root, relativeFile);
  const source = await readFile(sourcePath, "utf8");
  linkPattern.lastIndex = 0;

  for (const match of source.matchAll(linkPattern)) {
    const raw = match[1] ?? match[2] ?? "";
    if (!raw || /^(?:[a-z][a-z0-9+.-]*:|#)/i.test(raw)) continue;

    let destination;
    try {
      destination = decodeURIComponent(raw.split(/[?#]/, 1)[0]);
    } catch {
      failures.push(`${relativeFile}: invalid URL encoding in ${raw}`);
      continue;
    }
    if (!destination) continue;

    const target = path.resolve(path.dirname(sourcePath), destination);
    const relativeTarget = path.relative(root, target);
    if (relativeTarget === ".." || relativeTarget.startsWith(`..${path.sep}`) || path.isAbsolute(relativeTarget)) {
      failures.push(`${relativeFile}: link escapes repository root: ${raw}`);
      continue;
    }

    try {
      await access(target);
    } catch {
      failures.push(`${relativeFile}: missing internal link: ${raw}`);
    }
  }
}

if (failures.length) {
  process.stderr.write(`Architecture documentation link check failed (${failures.length} issue(s)):\n`);
  for (const failure of failures) process.stderr.write(`- ${failure}\n`);
  process.exitCode = 1;
} else {
  process.stdout.write(`Architecture documentation links OK (${entryFiles.length} entry-point files).\n`);
}
