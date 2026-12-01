import { mkdtemp, readFile, rename, rm, stat, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { bundlePath, nativeApp } from "./package-macos.mjs";
import { runGroup } from "./process-group.mjs";
import { appcast, appcastName, releaseVersion, updateConfiguration, updateProperties, verifySignature } from "./sparkle.mjs";

async function run(program, args, env) {
  const timeoutMs = program === "/usr/bin/xcrun" && args[0] === "notarytool" ? 30 * 60_000 : 5 * 60_000;
  const result = await runGroup(program, args, { env, timeoutMs });
  if (result.timedOut || result.code !== 0) {
    const outcome = result.timedOut ? `exceeded its ${timeoutMs} ms deadline` : `exited with code ${result.code}`;
    throw new Error(`${program} ${outcome}\n${result.output.trim()}`);
  }
  return result.stdout.trim();
}

async function main() {
  const { values: { app, out, tag } } = parseArgs({
    options: { app: { type: "string" }, out: { type: "string" }, tag: { type: "string" } },
  });
  if (!app || !out || !tag) throw new Error("usage: release-macos.mjs --app minicode|minibot --out <dir> --tag v<version>");
  const target = await nativeApp(app, "release");
  const config = updateConfiguration(target, true);
  if (config.version !== releaseVersion(tag)) throw new Error(`${app} version ${config.version} does not match ${tag}`);
  const { NOTARY_API_KEY_BASE64, NOTARY_KEY_ID, NOTARY_ISSUER_ID, SPARKLE_PRIVATE_KEY, ...env } = process.env;
  for (const [name, value] of Object.entries({ NOTARY_API_KEY_BASE64, NOTARY_KEY_ID, NOTARY_ISSUER_ID, SPARKLE_PRIVATE_KEY })) {
    if (!value?.trim()) throw new Error(`${name} is required for Mac distribution`);
  }
  const output = resolve(out);
  const bundle = bundlePath(output, target);
  const archive = join(output, target.archiveName);
  const plist = join(bundle, "Contents", "Info.plist");
  for (const [key, expected] of Object.entries({
    CFBundleIdentifier: target.bundleIdentifier,
    CFBundleVersion: config.version,
    CFBundleShortVersionString: config.version,
    ...updateProperties(config),
  })) {
    const actual = await run("/usr/bin/plutil", ["-extract", key, "raw", "-o", "-", plist], env);
    if (actual !== String(expected)) throw new Error(`${app}: unexpected ${key} in the signed app bundle`);
  }
  const scratch = await mkdtemp(join(output, ".mac-distribution-"));
  try {
    const notaryKey = join(scratch, "notary.p8");
    const sparkleKey = join(scratch, "sparkle.key");
    await writeFile(notaryKey, Buffer.from(NOTARY_API_KEY_BASE64, "base64"), { mode: 0o600 });
    await writeFile(sparkleKey, SPARKLE_PRIVATE_KEY.trim(), { mode: 0o600 });
    const signUpdate = join(config.sparkle, "bin", "sign_update");
    const sign = (...args) => run(signUpdate, ["--ed-key-file", sparkleKey, ...args], env);

    const probe = join(scratch, "key-pair");
    await writeFile(probe, config.feedURL);
    const proof = await sign("-p", probe);
    if (!verifySignature(config.publicKey, await readFile(probe), proof)) {
      throw new Error(`${app} Sparkle private key does not match the public key in the app`);
    }

    const auth = ["--key", notaryKey, "--key-id", NOTARY_KEY_ID, "--issuer", NOTARY_ISSUER_ID];
    const submitted = await run("/usr/bin/xcrun", [
      "notarytool", "submit", archive, ...auth, "--wait", "--output-format", "json",
    ], env);
    const { id, status } = JSON.parse(submitted);
    if (status !== "Accepted") {
      const log = id && await run("/usr/bin/xcrun", ["notarytool", "log", id, ...auth], env);
      throw new Error(`Notarization ${id ?? "(no submission ID)"} returned ${status}\n${log || ""}`);
    }
    console.log(`Notarization accepted for ${target.archiveName} (${id})`);
    await run("/usr/bin/xcrun", ["stapler", "staple", bundle], env);
    await run("/usr/bin/xcrun", ["stapler", "validate", bundle], env);
    await run("/usr/bin/codesign", ["--verify", "--deep", "--strict", bundle], env);

    const finished = join(scratch, target.archiveName);
    await run("/usr/bin/ditto", ["-c", "-k", "--sequesterRsrc", "--keepParent", bundle, finished], env);
    const signature = await sign("-p", finished);
    if (!/^[A-Za-z0-9+/]{86}==$/.test(signature)) throw new Error(`Malformed Sparkle signature for ${target.archiveName}`);
    await sign("--verify", finished, signature);
    const feed = join(scratch, appcastName(app));
    await writeFile(feed, appcast(config, target, signature, (await stat(finished)).size));
    await sign(feed);
    await sign("--verify", feed);
    await rename(finished, archive);
    await rename(feed, join(output, appcastName(app)));
  } finally {
    await rm(scratch, { recursive: true, force: true });
  }
}

main().catch(error => { console.error(`release-macos: ${error.message}`); process.exitCode = 1; });
