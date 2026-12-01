import { createPublicKey, verify } from "node:crypto";
import { copyFile, mkdir } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { readAppDescriptor } from "./app-identity.mjs";
import { releaseRepository } from "./payload.mjs";

export const MINIMUM_MACOS = "12.0.0";
export const appcastName = app => `appcast-${app}-darwin-arm64.xml`;

export function releaseVersion(tag) {
  if (!/^v(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/.test(tag ?? "")) {
    throw new Error(`Expected a stable v<major>.<minor>.<patch> release tag, actual ${tag}`);
  }
  return tag.slice(1);
}

export function updateConfiguration(target, distribution, env = process.env, sibling = readAppDescriptor(target.app === "minicode" ? "minibot" : "minicode")) {
  if (!distribution) return undefined;
  if (target.identity !== "release") throw new Error("Sparkle distribution requires --identity release");
  const version = releaseVersion(`v${target.version}`);
  const repo = releaseRepository(undefined, env.MINICODE_RELEASE_REPO);
  const sparkle = env.MINICODE_SPARKLE_DIR;
  if (!sparkle) throw new Error("MINICODE_SPARKLE_DIR must point to the verified Sparkle distribution");
  const descriptor = `desktop/packaging/apps/${target.app}/app.json`;
  const publicKey = target.sparklePublicKey;
  if (publicKey === null) {
    throw new Error(`${descriptor} pins no sparklePublicKey; commit the public key of ${target.displayName}'s Sparkle signing pair before its first release`);
  }
  if (publicKey === sibling.sparklePublicKey) throw new Error("Minicode and Mini need distinct Sparkle public keys");
  const releases = `https://github.com/${repo}/releases`;
  return {
    sparkle,
    version,
    publicKey,
    feedURL: `${releases}/latest/download/${appcastName(target.app)}`,
    archiveURL: `${releases}/download/v${version}/${target.archiveName}`,
  };
}

export function verifySignature(publicKey, bytes, signature) {
  const key = createPublicKey({
    format: "jwk",
    key: { kty: "OKP", crv: "Ed25519", x: Buffer.from(publicKey, "base64").toString("base64url") },
  });
  return verify(null, bytes, key, Buffer.from(signature, "base64"));
}

export function appcast(config, target, signature, length) {
  return `<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>${target.displayName} Updates</title>
    <item>
      <title>${config.version}</title>
      <sparkle:version>${config.version}</sparkle:version>
      <sparkle:shortVersionString>${config.version}</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>${MINIMUM_MACOS}</sparkle:minimumSystemVersion>
      <sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>
      <enclosure url="${config.archiveURL}" sparkle:edSignature="${signature}" length="${length}" type="application/octet-stream" />
    </item>
  </channel>
</rss>
`;
}

export function updateProperties(config) {
  return {
    LSMinimumSystemVersion: MINIMUM_MACOS,
    SUFeedURL: config.feedURL,
    SUPublicEDKey: config.publicKey,
    SUEnableAutomaticChecks: true,
    SUAllowsAutomaticUpdates: false,
    SUVerifyUpdateBeforeExtraction: true,
    SURequireSignedFeed: true,
    SUSignedFeedFailureExpirationInterval: 0,
  };
}

export async function embedSparkle(bundle, target, config, signing, execute) {
  const contents = join(bundle, "Contents");
  const framework = join(contents, "Frameworks", "Sparkle.framework");
  await mkdir(dirname(framework), { recursive: true });
  await execute("/usr/bin/ditto", [join(config.sparkle, "Sparkle.framework"), framework]);
  await copyFile(join(config.sparkle, "LICENSE"), join(contents, "Resources", "Sparkle-LICENSE.txt"));
  const plist = join(contents, "Info.plist");
  const types = { string: "-string", boolean: "-bool", number: "-integer" };
  for (const [name, value] of Object.entries(updateProperties(config))) {
    await execute("/usr/bin/plutil", ["-insert", name, types[typeof value], String(value), plist]);
  }

  const sign = (path, options = []) => execute("/usr/bin/codesign", [
    "--force", "--sign", signing, "--options", "runtime", "--timestamp", ...options, path,
  ]);
  const version = join(framework, "Versions", "B");
  await sign(join(version, "XPCServices", "Installer.xpc"));
  await sign(join(version, "XPCServices", "Downloader.xpc"), ["--preserve-metadata=entitlements"]);
  await sign(join(version, "Autoupdate"));
  await sign(join(version, "Updater.app"));
  await sign(framework);
  const descriptor = fileURLToPath(new URL(`../packaging/apps/${target.app}/`, import.meta.url));
  await sign(bundle, target.entitlements ? ["--entitlements", join(descriptor, target.entitlements)] : []);
  await execute("/usr/bin/codesign", ["--verify", "--deep", "--strict", bundle]);
}
