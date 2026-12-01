import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const SAMPLE_ONLY = ["Harden token refresh", "minicode-sample", "Sample Mac"];
const LIVE = "Add a machine";
const root = fileURLToPath(new URL("..", import.meta.url));
const out = mkdtempSync(join(tmpdir(), "minicode-bundle-"));
try {
  try {
    execFileSync("npx", ["expo", "export", "--platform", "ios", "--no-bytecode", "--output-dir", out], {
      cwd: root, stdio: "pipe", env: { ...process.env, EXPO_OFFLINE: "1", EXPO_NO_TELEMETRY: "1", EXPO_PUBLIC_MINICODE_SOURCE: "host-mock", EXPO_PUBLIC_MINICODE_CASE: "agents" },
    });
  } catch (error) {
    console.error(`bundle: expo export failed\n${error.stdout ?? ""}${error.stderr ?? ""}`);
    throw error;
  }
  const bundle = readFileSync(join(out, JSON.parse(readFileSync(join(out, "metadata.json"), "utf8")).fileMetadata.ios.bundle), "utf8");
  const leaked = SAMPLE_ONLY.filter(marker => bundle.includes(marker));
  if (!bundle.includes(LIVE)) {
    console.error(`bundle: the release bundle lacks the live marker "${LIVE}", so the sample-data check cannot tell what it read`);
    process.exitCode = 1;
  } else if (leaked.length) {
    console.error(`bundle: the release iOS bundle exported with EXPO_PUBLIC_MINICODE_SOURCE=host-mock contains sample-data code (${leaked.join(", ")}); keep it behind __DEV__ in src/app/sampleSourceLoader.ts`);
    process.exitCode = 1;
  } else console.log(`bundle: ok (no sample data in ${bundle.length} bytes)`);
} finally {
  rmSync(out, { recursive: true, force: true });
}
