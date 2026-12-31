// Writes THIRD-PARTY-NOTICES.txt: the licences of everything in the installer.
// Run `npm run notices` after changing dependencies.
import { execSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";

const run = (command) => execSync(command, { encoding: "utf8", maxBuffer: 1 << 28 });

function npmPackages() {
  const folders = run("npm ls --omit=dev --all --parseable").trim().split(/\r?\n/).slice(1);
  return folders.map((folder) => {
    const { name, version, license } = JSON.parse(readFileSync(path.join(folder, "package.json")));
    return { name, version, license, folder, url: `https://www.npmjs.com/package/${name}/v/${version}` };
  });
}

/** Crates compiled into the app, without build tools and tests. */
function crates() {
  const { packages, resolve } = JSON.parse(
    run("cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc --manifest-path src-tauri/Cargo.toml"),
  );
  const nodes = new Map(resolve.nodes.map((n) => [n.id, n]));
  const used = new Set();
  const visit = (id) => {
    if (used.has(id)) return;
    used.add(id);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((k) => k.kind === null)) visit(dep.pkg);
    }
  };
  visit(resolve.root);
  used.delete(resolve.root);
  return packages
    .filter((p) => used.has(p.id))
    .map(({ name, version, license, manifest_path }) => ({
      name,
      version,
      license,
      folder: path.dirname(manifest_path),
      url: `https://crates.io/crates/${name}/${version}`,
    }));
}

const licenceTexts = (folder) =>
  !existsSync(folder)
    ? []
    : readdirSync(folder, { withFileTypes: true })
        .filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|unlicense)/i.test(f.name))
        .map((f) => readFileSync(path.join(folder, f.name), "utf8").replace(/\r\n?/g, "\n").trim());

const packages = [...npmPackages(), ...crates()].sort((a, b) =>
  `${a.name} ${a.version}` < `${b.name} ${b.version}` ? -1 : 1,
);
const seen = new Set();
const unique = packages.filter((p) => !seen.has(p.url) && seen.add(p.url));

// Many packages share the same text.
const users = new Map();
for (const p of unique) {
  for (const text of licenceTexts(p.folder)) {
    users.set(text, [...(users.get(text) ?? []), `${p.name} ${p.version}`]);
  }
}

const line = "=".repeat(78);
const output = [
  "AgentDig includes the software listed here. The source code of each package is",
  "available, unmodified, at the address next to it.",
  "",
  ...unique.map((p) => `${p.name} ${p.version} (${p.license ?? "see below"}) ${p.url}`),
  ...[...users].flatMap(([text, names]) => ["", line, names.join(", "), line, "", text]),
  "",
].join("\n");
writeFileSync("THIRD-PARTY-NOTICES.txt", output);
console.log(`${unique.length} packages, ${users.size} licence texts`);
const missing = unique.filter((p) => licenceTexts(p.folder).length === 0);
if (missing.length) console.log("Without a licence file:", missing.map((p) => `${p.name} (${p.license})`).join(", "));
