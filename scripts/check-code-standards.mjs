import { createRequire } from 'node:module';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { COMMENT_MESSAGE, commentEnd, commentSignature, lexRust } from './check-native-source.mjs';

const repository = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const baseline = JSON.parse(readFileSync(join(repository, 'scripts/code-standards-baseline.json'), 'utf8'));
const ignored = new Set(['node_modules', 'target', 'vendor']);

export function rustComments(text) {
  return lexRust(text).comments.map(index => {
    const body = text.slice(index, commentEnd(text, index));
    return {
      line: text.slice(0, index).split('\n').length,
      signature: commentSignature(text, index),
      protocolDoc: body.startsWith('#') || (body.startsWith('///') && !body.startsWith('////')) || body.startsWith('//!') || (body.startsWith('/**') && !body.startsWith('/***')) || body.startsWith('/*!'),
    };
  });
}

export function rustFindings(file, text, frozen = {}) {
  const comments = rustComments(text).filter(comment => !(file.startsWith('backend/crates/core/protocol/src/') && comment.protocolDoc));
  const used = new Map();
  const findings = [];
  for (const comment of comments) {
    const count = (used.get(comment.signature) ?? 0) + 1;
    used.set(comment.signature, count);
    if (count > (frozen.comments?.filter(entry => entry.signature === comment.signature).length ?? 0)) findings.push(`${file}:${comment.line}: ${COMMENT_MESSAGE}`);
  }
  const lines = text.length ? text.split('\n').length - Number(text.endsWith('\n')) : 0;
  const limit = Math.max(1000, frozen.lines ?? 0);
  if (lines > limit) findings.push(`${file}: ${lines} lines exceeds ${limit}; split by responsibility`);
  return findings;
}

function sources(root) {
  return readdirSync(root, { withFileTypes: true }).flatMap(entry => {
    if (ignored.has(entry.name) || entry.name.startsWith('.')) return [];
    const path = join(root, entry.name);
    if (path === join(repository, 'desktop/parity/corpus')) return [];
    return entry.isDirectory() ? sources(path) : path.endsWith('.rs') ? [path] : [];
  });
}

export function checkRust(roots = ['backend', 'desktop']) {
  return roots.flatMap(root => sources(join(repository, root))).flatMap(path => {
    const file = relative(repository, path).replaceAll('\\', '/');
    return rustFindings(file, readFileSync(path, 'utf8'), baseline.files[file]);
  });
}

export async function checkTypeScript() {
  const require = createRequire(join(repository, 'mobile/minicode-mobile/package.json'));
  const { ESLint } = require('eslint');
  const eslint = new ESLint({ cwd: repository, allowInlineConfig: false, overrideConfigFile: join(repository, 'eslint.config.cjs') });
  const results = await eslint.lintFiles(['**/*.{ts,tsx,mts,cts,js,mjs,cjs}']);
  const formatter = await eslint.loadFormatter('stylish');
  const output = formatter.format(results);
  if (output) console.error(output);
  return results.reduce((count, result) => count + result.errorCount + result.warningCount, 0);
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const rustOnly = process.argv.includes('--rust');
  const findings = checkRust(process.argv.includes('--backend') ? ['backend'] : ['backend', 'desktop']);
  if (findings.length) console.error(findings.join('\n'));
  const errors = findings.length + (rustOnly ? 0 : await checkTypeScript());
  if (errors) process.exitCode = 1;
  else console.log('code-standards: ok');
}
