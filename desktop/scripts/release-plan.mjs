import { readFile, readdir, writeFile } from "node:fs/promises";
import { realpathSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { readAppDescriptor } from "./app-identity.mjs";
import { BACKEND } from "./build-payload.mjs";
import { backendRevision, git, requirePayloadFrom } from "./package-macos.mjs";
import { sha256 } from "./payload.mjs";
import { runGroup } from "./process-group.mjs";
import { appcastName, releaseVersion } from "./sparkle.mjs";

const NOTICES = { LICENSE: fileURLToPath(new URL("../../LICENSE", import.meta.url)), "crates.NOTICE": fileURLToPath(new URL("../../backend/crates.NOTICE", import.meta.url)) };
export const DAEMON_ASSETS = ["manifest.json", "version.json", "LICENSE", "crates.NOTICE", "minicode-public-host-darwin-arm64", "Info.plist-darwin-arm64", "CodeResources-darwin-arm64", "minicode-public-host-linux-x64", "minicode-public-host-linux-arm64"];
export const DESKTOP_ASSETS = ["Minicode-darwin-arm64.zip", "MiniBot-darwin-arm64.zip", "appcast-minicode-darwin-arm64.xml", "appcast-minibot-darwin-arm64.xml", ...["x64", "arm64"].flatMap(arch => ["deb", "rpm", "AppImage"].map(format => `Minicode-linux-${arch}.${format}`))];

export function releasePlan() {
  return [
    { job: "daemon", target: "darwin-arm64,linux-x64,linux-arm64", assets: DAEMON_ASSETS, command: ["cargo", "xtask", "payload", "--all-available", "--out", "payload"] },
    ...["minicode", "minibot"].map(app => ({
      job: "macos", app, target: "darwin-arm64", assets: [readAppDescriptor(app).archiveName, appcastName(app)],
      command: ["node", "desktop/scripts/package-macos.mjs", "--app", app, "--identity", "release", "--payload", "<prepared-payload>", "--out", "<out>", "--distribution", "--demo"],
      finalize: ["node", "desktop/scripts/release-macos.mjs", "--app", app, "--out", "<out>", "--tag", "<release-tag>"],
    })),
    ...["x64", "arm64"].map(arch => ({ job: "linux", app: "minicode", target: `linux-${arch}`, assets: ["deb", "rpm", "AppImage"].map(format => `Minicode-linux-${arch}.${format}`), command: ["node", "desktop/scripts/package-linux.mjs", "--arch", arch, "--identity", "release", "--payload", "<prepared-payload>", "--out", "<out>"] })),
  ];
}

export function validateReleasePlan(jobs) {
  const expected = [...DAEMON_ASSETS, ...DESKTOP_ASSETS].sort();
  const actual = jobs.flatMap(job => job.assets).sort();
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`Incomplete release matrix: expected ${expected.join(", ")}; actual ${actual.join(", ")}`);
  const keys = jobs.map(job => `${job.job}/${job.app ?? "host"}/${job.target}`).sort();
  const required = ["daemon/host/darwin-arm64,linux-x64,linux-arm64", "macos/minicode/darwin-arm64", "macos/minibot/darwin-arm64", "linux/minicode/linux-x64", "linux/minicode/linux-arm64"].sort();
  if (JSON.stringify(keys) !== JSON.stringify(required)) throw new Error(`Invalid release jobs: expected ${required.join(", ")}; actual ${keys.join(", ")}`);
  for (const job of jobs.filter(job => job.job !== "daemon")) {
    if (!job.command.includes("--payload") || !job.command.includes("release") || /tauri|build:web|minicode-backend/.test(job.command.join(" "))) throw new Error(`Invalid native release command: ${job.command.join(" ")}`);
    if (job.job === "macos" && (!job.command.includes("--distribution") || !job.finalize?.includes("--tag") ||
        !job.assets.includes(appcastName(job.app)) || !job.assets.includes(readAppDescriptor(job.app).archiveName))) {
      throw new Error(`Invalid Mac distribution job for ${job.app}`);
    }
  }
  return jobs;
}

export async function validateReleaseAssets(dir, notices = NOTICES) {
  const expected = [...DAEMON_ASSETS, ...DESKTOP_ASSETS].sort();
  const actual = (await readdir(dir)).filter(name => name !== "SHA256SUMS").sort();
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`${dir}: expected assets ${expected.join(", ")}; actual ${actual.join(", ")}`);
  for (const [name, source] of Object.entries(notices)) {
    if (!(await readFile(join(dir, name))).equals(await readFile(source))) throw new Error(`${join(dir, name)} differs from ${source}; the daemon assets must carry this release's notices`);
  }
  const sums = [];
  for (const name of expected) sums.push(`${await sha256(join(dir, name))}  ${name}`);
  return `${sums.join("\n")}\n`;
}

export async function validateReleaseVersion(payload, { tag, descriptors = ["minicode", "minibot"].map(app => readAppDescriptor(app)) } = {}) {
  const path = join(payload, "version.json");
  const version = JSON.parse(await readFile(path, "utf8")).version;
  for (const app of descriptors) if (app.version !== version) throw new Error(`${app.displayName} descriptor version: expected payload ${version}, actual ${app.version}`);
  if (tag && (version.includes("-") || tag !== `v${version}`)) throw new Error(`Release tag: expected v${version} without a development suffix, actual ${tag}`);
}

export function requireNewRelease(tag, publishedTags) {
  const parts = value => releaseVersion(value).split(".").map(BigInt);
  const next = parts(tag);
  for (const published of publishedTags) {
    const existing = parts(published);
    const differing = next.findIndex((part, i) => part !== existing[i]);
    if (differing === -1 || next[differing] < existing[differing]) {
      throw new Error(`${tag} must be newer than published release ${published}`);
    }
  }
}

async function gitNetwork(repo, args, what) {
  const result = await runGroup("git", args, { cwd: repo, timeoutMs: 60_000 });
  if (result.code !== 0 || result.timedOut) throw new Error(`Could not ${what}: ${result.stderr.trim()}`);
  return result.stdout;
}

export async function resolveReleaseTag(repo, { headBranch, sha }) {
  if (!/^[a-f0-9]{40}$/.test(sha ?? "")) throw new Error("Release requires the triggering commit SHA");
  const listing = await gitNetwork(repo, ["ls-remote", "--tags", "origin", "refs/tags/v*"], "list the release tags");
  const peeled = new Map();
  for (const line of listing.split("\n").filter(Boolean)) {
    const [object, ref] = line.split("\t");
    const name = ref.replace(/^refs\/tags\//, "").replace(/\^\{\}$/, "");
    if (ref.endsWith("^{}") || !peeled.has(name)) peeled.set(name, object);
  }
  const tags = [...peeled].filter(([name, commit]) => commit === sha && /^v\d+\.\d+\.\d+$/.test(name)).map(([name]) => name).sort();
  if (tags.includes(headBranch)) return headBranch;
  if (tags.length === 1) return tags[0];
  throw new Error(`Release requires exactly one stable tag at ${sha}, actual ${tags.join(", ") || "none"}`);
}

export async function requireProductionTag(repo, { tag, sha, expectedTagObject }) {
  releaseVersion(tag);
  if (!/^[a-f0-9]{40}$/.test(sha ?? "")) throw new Error("Release requires the tagged commit SHA");
  if (git(repo, ["rev-parse", "--is-shallow-repository"]) !== "false") {
    throw new Error("Release ancestry requires complete Git history (checkout fetch-depth: 0)");
  }

  const main = "refs/remotes/origin/main";
  const fetchedTag = "refs/release/tag";
  await gitNetwork(repo, [
    "fetch", "--atomic", "--no-tags", "origin", `+refs/heads/main:${main}`, `+refs/tags/${tag}:${fetchedTag}`,
  ], `fetch production main and refs/tags/${tag}`);
  const tagObject = git(repo, ["rev-parse", "--verify", fetchedTag]);
  const tagCommit = git(repo, ["rev-parse", "--verify", `${fetchedTag}^{commit}`]);
  if (tagCommit !== sha || (expectedTagObject !== undefined && tagObject !== expectedTagObject)) {
    throw new Error(`refs/tags/${tag} no longer matches the triggering commit ${sha} or the original tag object`);
  }
  try {
    git(repo, ["merge-base", "--is-ancestor", tagCommit, main]);
  } catch (error) {
    throw new Error(`refs/tags/${tag} at ${tagCommit} must be reachable from production main`, { cause: error });
  }
  return { tagObject, commit: tagCommit };
}

const descriptorKey = (repo, revision, app) => {
  const path = `desktop/packaging/apps/${app}/app.json`;
  return JSON.parse(git(repo, ["show", `${revision}:${path}`])).sparklePublicKey ?? null;
};

export async function requireKeyContinuity(repo, commit, publishedTags) {
  const latest = [...publishedTags].sort((a, b) => {
    const [x, y] = [a, b].map(tag => releaseVersion(tag).split(".").map(BigInt));
    const differing = x.findIndex((part, i) => part !== y[i]);
    return differing === -1 ? 0 : x[differing] < y[differing] ? -1 : 1;
  }).at(-1);
  const previous = "refs/release/previous";
  if (latest) await gitNetwork(repo, ["fetch", "--no-tags", "origin", `+refs/tags/${latest}:${previous}`], `fetch the latest release tag ${latest}`);
  for (const app of ["minicode", "minibot"]) {
    const path = `desktop/packaging/apps/${app}/app.json`;
    const key = descriptorKey(repo, commit, app);
    if (key === null) throw new Error(`${path} at ${commit} pins no sparklePublicKey; commit the public key of ${app}'s Sparkle signing pair before its first release`);
    const pinned = latest ? descriptorKey(repo, `${previous}^{commit}`, app) : null;
    if (pinned !== null && pinned !== key) {
      throw new Error(`${path} at ${commit} changes ${app}'s Sparkle public key from ${latest}'s ${pinned} to ${key}; installed apps trust only ${pinned}`);
    }
  }
}

async function main(argv) {
  const { values } = parseArgs({ args: argv, options: {
    "dry-run": { type: "boolean" },
    "require-production-tag": { type: "boolean" },
    assets: { type: "string" },
    payload: { type: "string" },
    tag: { type: "string" },
    "published-tags": { type: "string" },
  } });
  if (values["require-production-tag"]) {
    const { RELEASE_HEAD_BRANCH, RELEASE_COMMIT, RELEASE_TAG, EXPECTED_TAG_OBJECT } = process.env;
    const repo = process.cwd();
    const tag = RELEASE_TAG || await resolveReleaseTag(repo, { headBranch: RELEASE_HEAD_BRANCH, sha: RELEASE_COMMIT });
    const { tagObject, commit } = await requireProductionTag(repo, { tag, sha: RELEASE_COMMIT, expectedTagObject: EXPECTED_TAG_OBJECT || undefined });
    if (values["published-tags"]) {
      const published = (await readFile(values["published-tags"], "utf8")).split(/\s+/).filter(Boolean);
      requireNewRelease(tag, published);
      await requireKeyContinuity(repo, commit, published);
    }
    console.log(`tag=${tag}\ncommit=${commit}\ntag_object=${tagObject}`);
    return;
  }
  for (const job of validateReleasePlan(releasePlan())) {
    console.log(`${job.job} ${job.app ?? "host"} ${job.target}: ${job.assets.join(", ")}\n  ${job.command.join(" ")}`);
    if (job.finalize) console.log(`  ${job.finalize.join(" ")}`);
  }
  console.log(`publish: SHA256SUMS over all ${DAEMON_ASSETS.length + DESKTOP_ASSETS.length} assets; new stable tag on production main only`);
  if (values["dry-run"]) return;
  if (values.payload) {
    await requirePayloadFrom(values.payload, backendRevision(BACKEND));
    await validateReleaseVersion(values.payload, { tag: values.tag });
  }
  if (values.assets) {
    if (!values.tag || !values["published-tags"]) throw new Error("--assets requires --tag and --published-tags");
    const published = await readFile(values["published-tags"], "utf8");
    requireNewRelease(values.tag, published.split(/\s+/).filter(Boolean));
    await validateReleaseVersion(values.assets, { tag: values.tag });
    await writeFile(join(values.assets, "SHA256SUMS"), await validateReleaseAssets(values.assets));
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch(error => { console.error(`release-plan: ${error.message}`); process.exitCode = 1; });
}
