import fs from "node:fs";
import path from "node:path";
import process from "node:process";

const ROOT = process.cwd();
const BUDGET_PATH = path.join(ROOT, "size-budget.json");

function formatBytes(bytes) {
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }
  return `${(bytes / 1024).toFixed(1)} KB`;
}

function collectFiles(dir) {
  const results = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...collectFiles(full));
    } else if (entry.isFile()) {
      results.push({ path: full, size: fs.statSync(full).size });
    }
  }
  return results;
}

function checkDist(budget) {
  const distDir = path.join(ROOT, "dist");
  if (!fs.existsSync(distDir)) {
    console.error("size-check: dist/ does not exist. Run `pnpm build` first.");
    process.exit(1);
  }
  const files = collectFiles(distDir).sort((a, b) => b.size - a.size);
  const totalBytes = files.reduce((sum, f) => sum + f.size, 0);
  const largest = files[0] ?? { path: "(none)", size: 0 };

  console.log(`dist total: ${formatBytes(totalBytes)} (budget: ${formatBytes(budget.dist.maxTotalBytes)})`);
  console.log("top 5 files:");
  for (const file of files.slice(0, 5)) {
    const rel = path.relative(distDir, file.path).replaceAll("\\", "/");
    console.log(`  ${rel}: ${formatBytes(file.size)}`);
  }

  let failed = false;
  if (totalBytes > budget.dist.maxTotalBytes) {
    console.error(
      `size-check FAIL: dist total ${formatBytes(totalBytes)} exceeds budget ${formatBytes(budget.dist.maxTotalBytes)}`,
    );
    failed = true;
  }
  if (largest.size > budget.dist.maxSingleFileBytes) {
    const rel = path.relative(distDir, largest.path).replaceAll("\\", "/");
    console.error(
      `size-check FAIL: largest file ${rel} (${formatBytes(largest.size)}) exceeds budget ${formatBytes(budget.dist.maxSingleFileBytes)}`,
    );
    failed = true;
  }
  if (failed) {
    process.exit(1);
  }
  console.log("size-check PASS: dist is within budget.");
}

function checkArtifact(budget, key, filePath) {
  const maxBytes = budget.artifacts?.[key];
  if (typeof maxBytes !== "number") {
    console.error(`size-check: unknown artifact budget key "${key}"`);
    process.exit(1);
  }
  if (!fs.existsSync(filePath)) {
    console.error(`size-check: artifact not found at ${filePath}`);
    process.exit(1);
  }
  const size = fs.statSync(filePath).size;
  console.log(`${key} (${path.basename(filePath)}): ${formatBytes(size)} (budget: ${formatBytes(maxBytes)})`);
  if (size > maxBytes) {
    console.error(
      `size-check FAIL: ${key} ${formatBytes(size)} exceeds budget ${formatBytes(maxBytes)}`,
    );
    process.exit(1);
  }
  console.log(`size-check PASS: ${key} is within budget.`);
}

const budget = JSON.parse(fs.readFileSync(BUDGET_PATH, "utf8"));
const args = process.argv.slice(2);

if (args.length === 0 || args[0] === "--dist") {
  checkDist(budget);
} else if (args[0] === "--artifact" && args[1] && args[2]) {
  checkArtifact(budget, args[1], args[2]);
} else {
  console.error("Usage: node scripts/check-size.mjs [--dist | --artifact <key> <path>]");
  process.exit(1);
}
