import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { readAppDescriptor } from "./app-identity.mjs";
import { runGroup } from "./process-group.mjs";
import { appcast, updateConfiguration, updateProperties, verifySignature } from "./sparkle.mjs";

const pinned = { minicode: keyPair().publicKey, minibot: keyPair().publicKey };
const target = (app, identity = "release", version = "1.10.0", sparklePublicKey = pinned[app]) => ({
  ...readAppDescriptor(app), app, identity, version, sparklePublicKey,
});
const sibling = app => ({ sparklePublicKey: pinned[app === "minicode" ? "minibot" : "minicode"] });

function keyPair() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  return {
    publicKey: Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url").toString("base64"),
    privateKey,
  };
}

const env = {
  MINICODE_RELEASE_REPO: "mikhaben/minicode-public",
  MINICODE_SPARKLE_DIR: "/synthetic/sparkle",
};

test("local and preview packages never turn on Sparkle even with distribution settings present", () => {
  assert.equal(updateConfiguration(target("minicode", "preview"), false, env, sibling("minicode")), undefined);
  assert.equal(updateConfiguration(target("minibot"), false, env, sibling("minibot")), undefined);
  assert.throws(() => updateConfiguration(target("minicode", "preview"), true, env, sibling("minicode")), /identity release/);
  assert.throws(() => updateConfiguration(target("minibot", "release", "1.10.0-dev"), true, env, sibling("minibot")), /stable/);
});

test("both release apps require separate pinned trust keys and point to the matching public assets", () => {
  const minicode = target("minicode");
  const mini = target("minibot");
  const minicodeConfig = updateConfiguration(minicode, true, env, sibling("minicode"));
  const miniConfig = updateConfiguration(mini, true, env, sibling("minibot"));
  assert.equal(minicodeConfig.feedURL, "https://github.com/mikhaben/minicode-public/releases/latest/download/appcast-minicode-darwin-arm64.xml");
  assert.equal(miniConfig.feedURL, "https://github.com/mikhaben/minicode-public/releases/latest/download/appcast-minibot-darwin-arm64.xml");
  assert.equal(minicodeConfig.publicKey, pinned.minicode);
  assert.equal(miniConfig.publicKey, pinned.minibot);
  assert.match(appcast(minicodeConfig, minicode, "fixture-signature", 123), /url="https:\/\/github\.com\/mikhaben\/minicode-public\/releases\/download\/v1\.10\.0\/Minicode-darwin-arm64\.zip" sparkle:edSignature="fixture-signature" length="123"/);
  assert.match(appcast(miniConfig, mini, "fixture-signature", 456), /url="https:\/\/github\.com\/mikhaben\/minicode-public\/releases\/download\/v1\.10\.0\/MiniBot-darwin-arm64\.zip" sparkle:edSignature="fixture-signature" length="456"/);
  assert.match(appcast(miniConfig, mini, "fixture-signature", 456), /<sparkle:version>1\.10\.0<\/sparkle:version>/);
  assert.throws(() => updateConfiguration(target("minibot", "release", "1.10.0", null), true, env, sibling("minibot")), /minibot\/app.json pins no sparklePublicKey/);
  assert.throws(() => updateConfiguration(mini, true, env, { sparklePublicKey: pinned.minibot }), /distinct/);
  assert.equal(readAppDescriptor("minicode").sparklePublicKey === readAppDescriptor("minibot").sparklePublicKey, readAppDescriptor("minicode").sparklePublicKey === null);
});

test("release signature verification refuses a different key or edited signed bytes", () => {
  const signer = keyPair();
  const archive = Buffer.from("test update archive");
  const signature = sign(null, archive, signer.privateKey).toString("base64");
  assert.equal(verifySignature(signer.publicKey, archive, signature), true);
  assert.equal(verifySignature(keyPair().publicKey, archive, signature), false);
  assert.equal(verifySignature(signer.publicKey, Buffer.from("test update archivE"), signature), false);
});

test("distribution permits background checks, requires an install decision and keeps verification mandatory", () => {
  const properties = updateProperties(updateConfiguration(target("minicode"), true, env, sibling("minicode")));
  assert.equal(properties.SUEnableAutomaticChecks, true);
  assert.equal(properties.SUAllowsAutomaticUpdates, false);
  assert.equal(properties.SURequireSignedFeed, true);
  assert.equal(properties.SUVerifyUpdateBeforeExtraction, true);
  assert.equal(properties.SUSignedFeedFailureExpirationInterval, 0);
});

const toolDir = process.env.MINICODE_TEST_SPARKLE_DIR;

test("Sparkle's release tools verify the generated feed and archive and reject changed bytes", {
  skip: !toolDir || process.platform !== "darwin",
}, async t => {
  const root = await mkdtemp(join(tmpdir(), "sparkle-signature-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const { privateKey, publicKey } = keyPair();
  const key = join(root, "synthetic.key");
  await writeFile(key, Buffer.from(privateKey.export({ format: "jwk" }).d, "base64url").toString("base64"), { mode: 0o600 });
  const run = (...args) => runGroup(join(toolDir, "bin", "sign_update"), ["--ed-key-file", key, ...args], { timeoutMs: 10_000 });
  const verified = async (...args) => {
    const result = await run(...args);
    assert.equal(result.timedOut, false, `sign_update ${args.join(" ")} did not finish within its 10000 ms limit`);
    assert.equal(result.code, 0, result.output);
    return result.stdout.trim();
  };
  const archive = join(root, "update.zip");
  const original = Buffer.from("fixture update archive");
  await writeFile(archive, original);
  const signature = await verified("-p", archive);
  assert.equal(verifySignature(publicKey, original, signature), true);
  const app = target("minicode", "release", "1.10.0", publicKey);
  const config = updateConfiguration(app, true, env, sibling("minicode"));
  const feed = join(root, "appcast.xml");
  await writeFile(feed, appcast(config, app, signature, original.length));
  await verified(feed);
  await verified("--verify", feed);
  await verified("--verify", archive, signature);

  await writeFile(archive, "fixture update archivE");
  assert.equal((await run("--verify", archive, signature)).code, 1);
  const signed = await readFile(feed, "utf8");
  assert.ok(signed.includes("<sparkle:version>1.10.0"));
  await writeFile(feed, signed.replace("<sparkle:version>1.10.0", "<sparkle:version>1.10.1"));
  assert.equal((await run("--verify", feed)).code, 1);
});
