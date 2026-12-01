import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmod, cp, mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { DAEMON_ASSETS, DESKTOP_ASSETS, releasePlan, requireKeyContinuity, requireNewRelease, requireProductionTag, resolveReleaseTag, validateReleaseAssets, validateReleasePlan, validateReleaseVersion } from "./release-plan.mjs";
import { backendRevision, bundlePath, packageMacos } from "./package-macos.mjs";
import { packageLinux } from "./package-linux.mjs";
import { assertPayloadMatches, releaseRepository, targetFiles, unpackPayload } from "./payload.mjs";
import { readAppDescriptor } from "./app-identity.mjs";
import { buildPayload } from "./build-payload.mjs";

const repository = fileURLToPath(new URL("../../", import.meta.url));

async function placeNotices(resources) {
  await mkdir(join(resources, "licenses"), { recursive: true });
  for (const notice of ["LICENSE", "THIRD_PARTY_NOTICES.md"]) await cp(join(repository, notice), join(resources, "licenses", notice));
}
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const REVISION = "a".repeat(40);
const runGit = (_, args) => args[0] === "rev-parse" ? "false" : args[0] === "status" ? "" : REVISION;
const codesign = args => ({ status: 0, stdout: "", stderr: args[0] === "--verify" ? "" : `designated => identifier "com.minicode.desktop.public" and anchor apple generic and certificate leaf[subject.OU] = "TEST-TEAM"` });

async function scratch(t) {
  const root = await mkdtemp(join(tmpdir(), "native-release-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  return root;
}

const fixtureGit = root => (...args) => execFileSync("git", ["-C", root, ...args], {
  encoding: "utf8",
  timeout: 10_000,
  env: { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1", GIT_AUTHOR_NAME: "Test", GIT_AUTHOR_EMAIL: "test@example.invalid", GIT_COMMITTER_NAME: "Test", GIT_COMMITTER_EMAIL: "test@example.invalid" },
}).trim();

async function releaseHistory(t) {
  const root = await scratch(t);
  const origin = fixtureGit(root);
  origin("init", "-qb", "main");
  origin("commit", "--allow-empty", "-qm", "Shared root");
  origin("branch", "develop");
  origin("commit", "--allow-empty", "-qm", "Promoted release");
  origin("tag", "v1.0.0");
  origin("tag", "-a", "v1.0.1", "-m", "Annotated release");
  origin("commit", "--allow-empty", "-qm", "Later production change");
  origin("tag", "v1.1.0");
  origin("switch", "develop");
  origin("commit", "--allow-empty", "-qm", "Unpromoted work");
  origin("tag", "v1.2.0");
  origin("switch", "--orphan", "unrelated");
  origin("commit", "--allow-empty", "-qm", "Unrelated history");
  origin("tag", "v1.3.0");

  const checkout = join(root, "checkout");
  origin("clone", "-q", "--branch", "main", `file://${root}`, checkout);
  return { root, checkout, origin, git: fixtureGit(checkout) };
}


async function assets(root) {
  await mkdir(root, { recursive: true });
  const files = {};
  for (const target of ["darwin-arm64", "linux-x64", "linux-arm64"]) {
    for (const [file, mode] of targetFiles(target)) {
      const bytes = `daemon job ${target} ${file}`;
      files[`${target}/${file}`] = { sha256: sha(bytes), size: Buffer.byteLength(bytes), mode };
      await writeFile(join(root, `${file}-${target}`), bytes);
    }
  }
  const manifest = JSON.stringify({ version: 1, files });
  await writeFile(join(root, "manifest.json"), manifest);
  await writeFile(join(root, "version.json"), JSON.stringify({ version: readAppDescriptor("minicode").version, buildId: sha(manifest), stamp: { commit: REVISION, dirty: false } }));
}

test("the complete release has two Mac archives and feeds, six Linux packages and nine daemon assets", () => {
  const jobs = validateReleasePlan(releasePlan());
  assert.equal(jobs.flatMap(job => job.assets).length, 19);
  for (const defect of [
    jobs => jobs.find(job => job.target === "linux-arm64").assets.pop(),
    jobs => { jobs.find(job => job.app === "minibot").assets[0] = "Mini-darwin-arm64.zip"; },
    jobs => { jobs.find(job => job.job === "macos").command = ["pnpm", "tauri", "build"]; },
    jobs => {
      const [minicode, mini] = jobs.filter(job => job.job === "macos");
      [minicode.assets[1], mini.assets[1]] = [mini.assets[1], minicode.assets[1]];
    },
  ]) {
    const broken = structuredClone(jobs);
    defect(broken);
    assert.throws(() => validateReleasePlan(broken), /release matrix|release command|Invalid Mac distribution job/);
  }
});

test("publication refuses a missing package before writing checksums", async t => {
  const root = await scratch(t);
  const sources = await scratch(t);
  const notices = { LICENSE: join(sources, "LICENSE"), "crates.NOTICE": join(sources, "crates.NOTICE") };
  for (const [name, source] of Object.entries(notices)) await writeFile(source, name);
  for (const name of [...DAEMON_ASSETS, ...DESKTOP_ASSETS]) await writeFile(join(root, name), name);
  const sums = await validateReleaseAssets(root, notices);
  assert.equal(sums.trim().split("\n").length, 19);
  assert.ok(sums.includes(`${sha("MiniBot-darwin-arm64.zip")}  MiniBot-darwin-arm64.zip`));
  assert.ok(sums.includes(`${sha("LICENSE")}  LICENSE`));
  assert.ok(sums.includes(`${sha("crates.NOTICE")}  crates.NOTICE`));
  await rm(join(root, "appcast-minibot-darwin-arm64.xml"));
  await assert.rejects(validateReleaseAssets(root, notices), /appcast-minibot-darwin-arm64.xml/);
  await writeFile(join(root, "appcast-minibot-darwin-arm64.xml"), "appcast-minibot-darwin-arm64.xml");
  await rm(join(root, "Minicode-linux-arm64.rpm"));
  await assert.rejects(validateReleaseAssets(root, notices), /Minicode-linux-arm64.rpm/);
  await writeFile(join(root, "Minicode-linux-arm64.rpm"), "Minicode-linux-arm64.rpm");
  for (const name of Object.keys(notices)) {
    await writeFile(join(root, name), `another ${name}`);
    await assert.rejects(validateReleaseAssets(root, notices), new RegExp(`${name.replace(".", "\\.")} differs from .*this release's notices`));
    await writeFile(join(root, name), name);
  }
  assert.ok(!(await readdir(root)).includes("SHA256SUMS"));
});

test("stable publication rejects an equal or older release even when the newest tag is listed last", () => {
  assert.throws(() => requireNewRelease("v1.9.9", ["v1.1.0", "v1.10.0"]), /must be newer/);
  assert.throws(() => requireNewRelease("v1.10.0", ["v1.10.0"]), /must be newer/);
  assert.throws(() => requireNewRelease("v1.10.1-dev", []), /stable/);
  requireNewRelease("v1.10.1", ["v1.1.0", "v1.10.0"]);
  requireNewRelease("v2.0.0", ["v1.100.100"]);
});

test("a tag on production main can release after main moves ahead", async t => {
  const { checkout, origin } = await releaseHistory(t);
  const taggedCommit = origin("rev-parse", "v1.0.0^{commit}");
  assert.notEqual(taggedCommit, origin("rev-parse", "main"));
  assert.deepEqual(await requireProductionTag(checkout, { tag: "v1.0.0", sha: taggedCommit }), { tagObject: taggedCommit, commit: taggedCommit });
});

test("a develop-only tag is rejected even if the local production tracking ref contains it", async t => {
  const { checkout, git, origin } = await releaseHistory(t);
  const developCommit = origin("rev-parse", "v1.2.0");
  git("fetch", "-q", "origin", "develop");
  git("update-ref", "refs/remotes/origin/main", developCommit);
  await assert.rejects(requireProductionTag(checkout, { tag: "v1.2.0", sha: developCommit }), /reachable from production main/);
});

test("a tag from unrelated history is rejected", async t => {
  const { checkout, origin } = await releaseHistory(t);
  await assert.rejects(requireProductionTag(checkout, { tag: "v1.3.0", sha: origin("rev-parse", "v1.3.0") }), /reachable from production main/);
});

test("an annotated tag is compared by its commit and the original tag object must survive until publish", async t => {
  const { checkout, origin } = await releaseHistory(t);
  const commit = origin("rev-parse", "v1.0.1^{commit}");
  const tagObject = origin("rev-parse", "refs/tags/v1.0.1");
  assert.notEqual(tagObject, commit);
  assert.deepEqual(await requireProductionTag(checkout, { tag: "v1.0.1", sha: commit }), { tagObject, commit });
  origin("tag", "-fa", "v1.0.1", commit, "-m", "Tag replaced after validation");
  await assert.rejects(requireProductionTag(checkout, { tag: "v1.0.1", sha: commit, expectedTagObject: tagObject }), /original tag object/);
});

test("a shallow checkout is rejected even when its tagged commit is at the tip of main", async t => {
  const { root, origin } = await releaseHistory(t);
  const shallow = join(root, "shallow");
  origin("clone", "-q", "--depth", "1", "--branch", "main", `file://${root}`, shallow);
  const sha = fixtureGit(shallow)("rev-parse", "HEAD");
  await assert.rejects(requireProductionTag(shallow, { tag: "v1.1.0", sha }), /requires complete Git history/);
});

test("a development tag, a tag at another commit and a missing tag cannot authorize publication", async t => {
  const { checkout, origin } = await releaseHistory(t);
  const sha = origin("rev-parse", "v1.1.0");
  await assert.rejects(requireProductionTag(checkout, { tag: "v1.1.0-dev", sha }), /stable/);
  await assert.rejects(requireProductionTag(checkout, { tag: "v1.0.0", sha }), /no longer matches the triggering commit/);
  await assert.rejects(requireProductionTag(checkout, { tag: "v9.9.9", sha }), /Could not fetch production main and refs\/tags\/v9.9.9/);
});

test("the triggering commit names its release tag, and two tags on one commit need the triggering name", async t => {
  const { checkout, origin } = await releaseHistory(t);
  const promoted = origin("rev-parse", "v1.0.0^{commit}");
  assert.equal(await resolveReleaseTag(checkout, { headBranch: "v1.0.1", sha: promoted }), "v1.0.1");
  await assert.rejects(resolveReleaseTag(checkout, { headBranch: undefined, sha: promoted }), /exactly one stable tag at .*, actual v1.0.0, v1.0.1/);
  assert.equal(await resolveReleaseTag(checkout, { headBranch: "main", sha: origin("rev-parse", "v1.1.0") }), "v1.1.0");
  await assert.rejects(resolveReleaseTag(checkout, { headBranch: "v1.1.0", sha: origin("rev-parse", "develop~1") }), /actual none/);
});

test("a release keeps each app's pinned Sparkle key and refuses a missing first key or a changed one", async t => {
  const root = await scratch(t);
  const origin = fixtureGit(root);
  origin("init", "-qb", "main");
  const keys = { minicode: Buffer.alloc(32, 1).toString("base64"), minibot: Buffer.alloc(32, 2).toString("base64") };
  const commit = async (pins, message) => {
    for (const app of ["minicode", "minibot"]) {
      await mkdir(join(root, "desktop/packaging/apps", app), { recursive: true });
      await writeFile(join(root, "desktop/packaging/apps", app, "app.json"), JSON.stringify({ sparklePublicKey: pins[app] ?? null }));
    }
    origin("add", "desktop");
    origin("commit", "--allow-empty", "-qm", message);
    return origin("rev-parse", "HEAD");
  };
  const unpinned = await commit({}, "No key yet");
  const first = await commit(keys, "First release");
  origin("tag", "v1.0.0");
  const same = await commit(keys, "Same keys");
  const rotated = await commit({ ...keys, minibot: Buffer.alloc(32, 3).toString("base64") }, "Rotated Mini key");
  const checkout = join(root, "checkout");
  origin("clone", "-q", `file://${root}`, checkout);

  await assert.rejects(requireKeyContinuity(checkout, unpinned, []), /minicode\/app.json at .* pins no sparklePublicKey/);
  await requireKeyContinuity(checkout, first, []);
  await requireKeyContinuity(checkout, same, ["v1.0.0"]);
  await assert.rejects(requireKeyContinuity(checkout, rotated, ["v1.0.0"]), /changes minibot's Sparkle public key from v1.0.0's/);
});

test("release versions must match both descriptors, while build-only dispatch permits matching dev versions", async t => {
  const root = await scratch(t);
  await writeFile(join(root, "version.json"), JSON.stringify({ version: "0.1.0" }));
  const releaseDescriptors = [{ displayName: "Minicode", version: "0.1.0" }, { displayName: "Mini", version: "0.1.0" }];
  await validateReleaseVersion(root, { tag: "v0.1.0", descriptors: releaseDescriptors });
  await assert.rejects(validateReleaseVersion(root, { tag: "v0.2.0", descriptors: releaseDescriptors }), /Release tag/);
  await assert.rejects(validateReleaseVersion(root, { descriptors: [{ displayName: "Mini", version: "0.2.0" }] }), /expected payload 0.1.0, actual 0.2.0/);
  await writeFile(join(root, "version.json"), JSON.stringify({ version: "0.2.0-dev" }));
  const descriptors = [{ displayName: "Minicode", version: "0.2.0-dev" }, { displayName: "Mini", version: "0.2.0-dev" }];
  await validateReleaseVersion(root, { descriptors });
  await assert.rejects(validateReleaseVersion(root, { descriptors, tag: "v0.2.0-dev" }), /development suffix/);
});

test("backend provenance survives desktop-only commits and refuses a depth-one checkout", async t => {
  const root = await scratch(t);
  const git = fixtureGit(root);
  git("init", "-q");
  await mkdir(join(root, "backend"));
  await mkdir(join(root, "desktop"));
  await writeFile(join(root, "backend/source"), "B");
  git("add", "."); git("commit", "-qm", "B");
  const expected = git("rev-parse", "HEAD");
  for (const text of ["C", "D"]) {
    await writeFile(join(root, "desktop/source"), text);
    git("add", "."); git("commit", "-qm", text);
    assert.notEqual(git("rev-parse", "HEAD"), expected);
    assert.equal(backendRevision(join(root, "backend")), expected);
  }
  git("clone", "-q", "--depth", "1", `file://${root}`, join(root, "shallow"));
  assert.throws(() => backendRevision(join(root, "shallow/backend")), /complete Git history/);
  await writeFile(join(root, "backend/source"), "dirty");
  assert.throws(() => backendRevision(join(root, "backend")), /uncommitted changes/);
});

test("unpacking stages one target without changing the daemon artifact's metadata", async t => {
  const root = await scratch(t);
  const input = join(root, "assets");
  await assets(input);
  for (const target of ["darwin-arm64", "linux-arm64", "linux-x64"]) {
    const output = join(root, target);
    await unpackPayload({ assets: input, output, target });
    assert.deepEqual((await readdir(output)).sort(), ["manifest.json", "version.json", target].sort());
    for (const file of ["manifest.json", "version.json"]) assert.deepEqual(await readFile(join(output, file)), await readFile(join(input, file)));
    for (const [file] of targetFiles(target)) assert.deepEqual(await readFile(join(output, target, file)), await readFile(join(input, `${file}-${target}`)));
  }
});

test("supplied Mac payloads never call the backend builder and must survive packaging byte-for-byte", async t => {
  const root = await scratch(t);
  await assets(join(root, "assets"));
  const payload = join(root, "payload");
  await unpackPayload({ assets: join(root, "assets"), target: "darwin-arm64", output: payload });
  const out = join(root, "out");
  let packaged = 0;
  let substitute = false;
  const options = {
    apps: ["minicode"], identity: "release", backend: "/synthetic/backend", payload, out,
    run: runGit, codesign, signing: "synthetic signing identity",
    build: () => { throw new Error("The supplied-payload branch must not build the backend"); },
    execute: async (program, args) => {
      if (program !== "cargo") return;
      packaged++;
      const destination = join(bundlePath(out, { app: "minicode", identity: "release", bundleName: "Minicode Public" }), "Contents/Resources/host-payload");
      await mkdir(dirname(destination), { recursive: true });
      await cp(payload, destination, { recursive: true });
      await placeNotices(dirname(destination));
      if (substitute) {
        const manifest = JSON.parse(await readFile(join(destination, "manifest.json")));
        const bytes = "valid substituted host";
        await writeFile(join(destination, "darwin-arm64/minicode-public-host"), bytes);
        manifest.files['darwin-arm64/minicode-public-host'] = { sha256: sha(bytes), size: bytes.length, mode: 0o700 };
        const metadata = JSON.stringify(manifest);
        await writeFile(join(destination, "manifest.json"), metadata);
        const version = JSON.parse(await readFile(join(destination, "version.json")));
        version.buildId = sha(metadata);
        await writeFile(join(destination, "version.json"), JSON.stringify(version));
      }
      assert.equal(args[args.indexOf("--payload") + 1], payload);
    },
  };
  await packageMacos(options);
  assert.equal(packaged, 1);
  const destination = join(out, "minicode-release/bundle/macos/Minicode Public.app/Contents/Resources/host-payload");
  await assertPayloadMatches(payload, destination, { target: "darwin-arm64", platform: "darwin", run: codesign });
  substitute = true;
  await assert.rejects(packageMacos(options), /manifest.json: expected SHA-256 .* actual/);
  assert.equal(packaged, 2);
  const stamp = JSON.parse(await readFile(join(payload, "version.json")));
  stamp.stamp.commit = "b".repeat(40);
  await writeFile(join(payload, "version.json"), JSON.stringify(stamp));
  await assert.rejects(packageMacos(options), /not a{40}/);
  assert.equal(packaged, 2);
});

test("the supplied Linux branch mounts the artifact read-only and cannot reach a backend build", async t => {
  const root = await scratch(t);
  await assets(join(root, "assets"));
  const payload = join(root, "payload");
  await unpackPayload({ assets: join(root, "assets"), target: "linux-arm64", output: payload });
  const steps = await packageLinux({ arch: "arm64", identity: "release", backend: "/synthetic/backend", payload, out: join(root, "out"), dry: true, runGit });
  assert.ok(!steps.some(step => step.source));
  const pack = steps.find(step => step.args?.includes("/work/desktop/scripts/docker/package-linux.sh"));
  assert.ok(pack.args.includes(`${payload}:/input-payload:ro`));
  assert.equal(pack.args.at(-1), "/input-payload");
  await mkdir(join(root, "bin"));
  const log = join(root, "cargo.log");
  const cargo = join(root, "bin/cargo");
  await writeFile(cargo, `#!/bin/sh\necho "$*" >> '${log}'\ncase "$1" in nextest) exit 0 ;; run) exit 17 ;; *) echo 'Backend builder must not run' >&2; exit 99 ;; esac\n`);
  await chmod(cargo, 0o755);
  let script = await readFile(join(repository, "desktop/scripts/docker/package-linux.sh"), "utf8");
  script = script.replaceAll("/work", repository.replace(/\/$/, "")).replaceAll("/out", join(root, "out")).replace("pack=/tmp/pack", `pack='${join(root, "pack")}'`);
  const isolated = join(root, "package-linux.sh");
  await writeFile(isolated, script);
  const result = spawnSync("bash", [isolated, "linux-arm64", "release", REVISION, "Minicode", "minicode", "Minicode-linux-arm64", payload], { encoding: "utf8", timeout: 20_000, env: { ...process.env, PATH: `${join(root, "bin")}:${process.env.PATH}` } });
  assert.equal(result.status, 17, result.stdout + result.stderr);
  const calls = await readFile(log, "utf8");
  assert.match(calls, /run --locked -p minicode-package/);
  assert.doesNotMatch(calls, /xtask|zigbuild|--bin minicode-public-host/);
});

test("the public source archive excludes maintainer notes and local build files", async t => {
  const root = await scratch(t);
  const git = fixtureGit(root);
  git("init", "-q");
  await cp(join(repository, ".gitattributes"), join(root, ".gitattributes"));
  const omitted = ["TODO.md", "desktop/TODO.md", "docs/plans/fixture.md", "mobile/.env.local", "mobile/credentials.json"];
  const retained = ["README.md", "desktop/TODO.fixture.md", "mobile/.env.example"];
  for (const path of [...omitted, ...retained]) {
    const destination = join(root, path);
    await mkdir(dirname(destination), { recursive: true });
    await writeFile(destination, "synthetic fixture\n");
  }
  git("add", "-f", "--", ".gitattributes", ...omitted, ...retained);
  const archive = join(root, "export.tar");
  git("archive", "--format=tar", `--output=${archive}`, git("write-tree"));
  const entries = new Set(execFileSync("tar", ["-tf", archive], { encoding: "utf8", timeout: 10_000 }).trim().split("\n"));
  for (const path of omitted) assert.ok(!entries.has(path), `exported private path: ${path}`);
  for (const path of retained) assert.ok(entries.has(path), `missing public path: ${path}`);
});

test("the public channel does not follow a private origin or accept a different override", async t => {
  const root = await scratch(t);
  const git = fixtureGit(root);
  git("init", "-q");
  assert.equal(releaseRepository(root), "mikhaben/minicode-public");
  git("remote", "add", "origin", "git@github.com:fixture/not-public.git");
  assert.equal(releaseRepository(root), "mikhaben/minicode-public");
  assert.throws(() => releaseRepository(root, "fixture/not-public"), /must be mikhaben\/minicode-public/);
  assert.throws(() => releaseRepository(root, "fixture/other"), /must be mikhaben\/minicode-public/);
});

test("local payload builds pass the public channel to the daemon's build input", async t => {
  const root = await scratch(t);
  execFileSync("git", ["-C", root, "init", "-q"], { timeout: 10_000 });
  execFileSync("git", ["-C", root, "remote", "add", "origin", "https://github.com/fixture/renamed.git"], { timeout: 10_000 });
  await assets(join(root, "assets"));
  const output = join(root, "payload");
  await unpackPayload({ assets: join(root, "assets"), target: "linux-x64", output });
  const bin = join(root, "bin");
  await mkdir(bin);
  const log = join(root, "builder.log");
  await writeFile(join(bin, "cargo"), `#!/bin/sh\nprintf '%s\\n' "$MINICODE_RELEASE_REPO $*" >> '${log}'\n`);
  await chmod(join(bin, "cargo"), 0o755);
  const path = process.env.PATH;
  try {
    process.env.PATH = `${bin}:${path}`;
    assert.equal(await buildPayload({ backend: root, target: "linux-x64", output, targetDir: join(root, "target") }), 0);
  } finally { process.env.PATH = path; }
  const calls = (await readFile(log, "utf8")).trim().split("\n");
  assert.equal(calls.length, 2);
  assert.ok(calls.every(line => line.startsWith("mikhaben/minicode-public xtask payload ")));
  assert.ok(calls.some(line => line.includes("--check")));
});
