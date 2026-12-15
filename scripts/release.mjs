// Prepares a release: sets the version everywhere, refreshes Cargo.lock,
// commits and tags. Pushing is left to you:  git push --follow-tags
//
//   npm run release -- 0.2.0
import { execFileSync } from "node:child_process";

const version = process.argv[2];
if (!/^\d+\.\d+\.\d+(-[\w.]+)?$/.test(version ?? "")) {
  console.error("usage: npm run release -- <major.minor.patch>");
  process.exit(2);
}
const run = (cmd, args) => execFileSync(cmd, args, { stdio: "inherit" });
const out = (cmd, args) => execFileSync(cmd, args, { encoding: "utf8" }).trim();

if (out("git", ["status", "--porcelain"])) {
  console.error("Commit or stash your changes first; the release commit should only bump the version.");
  process.exit(1);
}
if (out("git", ["tag", "--list", `v${version}`])) {
  console.error(`Tag v${version} already exists.`);
  process.exit(1);
}

run("node", ["scripts/version.mjs", version]);
run("cargo", ["update", "--workspace", "--offline"]);
run("git", ["add", "package.json", "src-tauri/tauri.conf.json", "Cargo.toml", "Cargo.lock"]);
run("git", ["commit", "-m", `Release v${version}`]);
run("git", ["tag", "-a", `v${version}`, "-m", `Bench v${version}`]);
console.log(`\nTagged v${version}. Push it to build the installers on GitHub:\n\n  git push --follow-tags\n`);
