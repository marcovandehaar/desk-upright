// Bump Desk Upright's version everywhere at once: `npm run bump -- patch|minor|major`.
// package.json is the app's version (tauri.conf.json reads it); Cargo.toml's workspace version
// follows it, and Cargo.lock catches up on the next build. A higher version is what lets a new
// setup upgrade an installed Desk Upright in place.

import { execSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const level = process.argv[2];
if (!["patch", "minor", "major"].includes(level)) {
  console.error("Usage: npm run bump -- patch|minor|major");
  process.exit(1);
}

const root = resolve(import.meta.dirname, "..");
execSync(`npm version ${level} --no-git-tag-version`, { cwd: root, stdio: "ignore" });
const { version } = JSON.parse(readFileSync(resolve(root, "package.json"), "utf8"));

const cargoToml = resolve(root, "Cargo.toml");
const cargo = readFileSync(cargoToml, "utf8");
const workspaceVersion = /(\[workspace\.package\][^[]*?\nversion = )"[^"]*"/;
if (!workspaceVersion.test(cargo)) {
  console.error("Couldn't find the workspace version in Cargo.toml");
  process.exit(1);
}
writeFileSync(cargoToml, cargo.replace(workspaceVersion, `$1"${version}"`));

console.log(`Desk Upright is now ${version}. Next: npm run package`);
