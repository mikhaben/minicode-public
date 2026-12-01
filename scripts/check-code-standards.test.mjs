import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { rustComments, rustFindings } from './check-code-standards.mjs';

const require = createRequire(resolve('mobile/minicode-mobile/package.json'));
const { Linter } = require('eslint');
const standards = createRequire(import.meta.url)('./eslint-standards.cjs');
const lint = source => new Linter().verify(source, [
  { linterOptions: { noInlineConfig: true } },
  { plugins: { standards: { rules: { 'no-comments': standards.noComments } } }, rules: { 'standards/no-comments': 'error', 'max-lines': ['error', { max: 1000 }] } },
], { filename: 'fixture.js', allowInlineConfig: false });

test('TypeScript policy rejects prose and attempts to disable itself, but permits tool directives and string markers', () => {
  for (const source of ['// planted\nconst x = 1;', '/* eslint-disable */\n// planted', '/* planted */', '/** docs */']) {
    assert.ok(lint(source).some(message => message.ruleId === 'standards/no-comments'), source);
  }
  for (const source of ['const url = "https://example.test";', '// @ts-expect-error intentional bad fixture\nconst x = 1;', '/* @license MIT */\nconst x = 1;', '// prettier-ignore\nconst x = 1;']) {
    assert.deepEqual(lint(source), [], source);
  }
  assert.ok(lint('// prettier-ignore prose\nconst x = 1;').length);
  assert.ok(lint('const x = 1;\n/* @license prose */').length);
});

test('the line limit accepts 1000 and rejects 1001 lines, including empty lines', () => {
  assert.deepEqual(lint('\n'.repeat(1000)), []);
  assert.ok(lint('\n'.repeat(1001)).some(message => message.ruleId === 'max-lines'));
  assert.deepEqual(rustFindings('backend/src/x.rs', '\n'.repeat(1000)), []);
  assert.ok(rustFindings('backend/src/x.rs', '\n'.repeat(1001)).some(message => message.includes('1001 lines exceeds 1000')));
  assert.deepEqual(rustFindings('backend/src/x.rs', '\n'.repeat(1200), { lines: 1200 }), []);
  assert.ok(rustFindings('backend/src/x.rs', '\n'.repeat(1201), { lines: 1200 }).length);
});

test('Rust comment freezes are counted by exact text in one file and do not mistake literals or nested comments for code', () => {
  const file = 'backend/src/x.rs';
  const source = '/* outer /* inner */ tail */\nconst URL: &str = r###"// text /* text */"###;';
  const comments = rustComments(source);
  assert.equal(comments.length, 1);
  assert.equal(rustFindings(file, source).length, 1);
  assert.deepEqual(rustFindings(file, source, { comments }), []);
  assert.ok(rustFindings(file, `${source}\n/* outer /* inner */ tail */`, { comments }).length);
  assert.ok(rustFindings(file, source.replace('tail', 'changed'), { comments }).length);
  assert.deepEqual(rustFindings(file, `const S: &str = "// string"; let c = '/';`), []);
  assert.deepEqual(rustFindings(file, 'let c = cr#"embedded " // not a comment"#;'), []);
});

test('schema documentation remains allowed only in the protocol source, ordinary comments do not', () => {
  const protocol = 'backend/crates/core/protocol/src/types.rs';
  assert.deepEqual(rustFindings(protocol, '/// Schema description\nstruct S;'), []);
  assert.deepEqual(rustFindings(protocol, '/** Schema description */\nstruct S;'), []);
  assert.deepEqual(rustFindings(protocol, '///'), []);
  assert.ok(rustFindings(protocol, '// planted\nstruct S;').length);
  assert.ok(rustFindings('backend/src/x.rs', '/// planted\nstruct S;').length);
});

test('a doc attribute is a comment outside the protocol schema, and strings that hold one are not', () => {
  const protocol = 'backend/crates/core/protocol/src/settings.rs';
  assert.deepEqual(rustFindings(protocol, '#[doc = "Schema description"]\nstruct S;'), []);
  assert.deepEqual(rustFindings('desktop/crates/ui/src/x.rs', '#[doc = "planted"]\nstruct S;'), ['desktop/crates/ui/src/x.rs:1: comment or doc attribute; say it with a name, a type, an assertion or a test']);
  assert.ok(rustFindings('backend/src/x.rs', 'mod m {\n    #![doc = concat!("a", "b")]\n}').some(finding => finding.startsWith('backend/src/x.rs:2:')));
  assert.deepEqual(rustFindings('backend/src/x.rs', 'const S: &str = "#[doc = \\"x\\"]";\nconst R: &str = r#"#[doc = "x"]"#;\n#[doc(hidden)]\nstruct S;'), []);
});

test('the installed TypeScript parser rejects JSX comments and preserves a counted legacy baseline', async () => {
  const { ESLint } = require('eslint');
  const eslint = new ESLint({ cwd: resolve('.'), allowInlineConfig: false, overrideConfigFile: resolve('eslint.config.cjs') });
  const [jsx] = await eslint.lintText('const view = <div>{/* planted */}</div>;', { filePath: 'packages/core/src/policy-fixture.tsx' });
  assert.ok(jsx.messages.some(message => message.ruleId === 'standards/no-comments'));
  const baseline = JSON.parse(readFileSync(resolve('scripts/code-standards-baseline.json'), 'utf8'));
  const file = Object.keys(baseline.files).find(file => file.endsWith('.ts') && baseline.files[file].comments?.length);
  assert.ok(file);
  const source = readFileSync(resolve(file), 'utf8');
  const [legacy] = await eslint.lintText(source, { filePath: file });
  assert.equal(legacy.errorCount, 0);
  const [planted] = await eslint.lintText(`${source}\n// planted new violation\n`, { filePath: file });
  assert.ok(planted.messages.some(message => message.ruleId === 'standards/no-comments'));
});

test('the installed config holds JavaScript to the comment and line policy, keeps its frozen comments and skips plan references', async () => {
  const { ESLint } = require('eslint');
  const eslint = new ESLint({ cwd: resolve('.'), allowInlineConfig: false, overrideConfigFile: resolve('eslint.config.cjs') });
  const rules = async (source, filePath) => (await eslint.lintText(source, { filePath }))[0].messages.map(message => message.ruleId);
  for (const filePath of ['scripts/policy-fixture.mjs', 'desktop/scripts/policy-fixture.cjs', 'mobile/minicode-mobile/policy-fixture.js']) {
    assert.ok((await rules('// planted\nconst x = 1;\n', filePath)).includes('standards/no-comments'), filePath);
  }
  assert.ok((await rules('\n'.repeat(1001), 'scripts/policy-fixture.mjs')).includes('max-lines'));
  assert.ok(!(await rules('// planted\nconst x = 1;\n', 'docs/plans/refs/2026-01-01-fixture/a.js')).includes('standards/no-comments'));
  const frozen = readFileSync(resolve('scripts/app-release.cjs'), 'utf8');
  assert.deepEqual(await rules(frozen, 'scripts/app-release.cjs'), []);
  assert.ok((await rules(`${frozen}\n// planted new violation\n`, 'scripts/app-release.cjs')).includes('standards/no-comments'));
});

test('a TypeScript screen that words a time or calls a locale date formatter fails outside the shared time module', async () => {
  const { ESLint } = require('eslint');
  const eslint = new ESLint({ cwd: resolve('.'), allowInlineConfig: false, overrideConfigFile: resolve('eslint.config.cjs') });
  const timeErrors = async (source, filePath) => (await eslint.lintText(source, { filePath }))[0].messages.filter(message => message.ruleId === 'standards/time-wording');
  const screen = 'packages/minibot/src/time-fixture.ts';
  for (const source of [
    'export const a = (m: number) => `${m} min ago`;',
    'export const b = "Just now";',
    'export const c = (t: number) => new Date(t).toLocaleDateString(undefined, { month: "short" });',
    'export const d = (t: number) => new Date(t).toLocaleTimeString();',
    'export const e = new Intl.DateTimeFormat("en", { weekday: "long" });',
  ]) {
    assert.equal((await timeErrors(source, screen)).length, 1, source);
  }
  assert.equal((await timeErrors('export const f = () => <Text>3 days ago</Text>;', 'mobile/minibot-mobile/src/time-fixture.tsx')).length, 1);
  assert.deepEqual(await timeErrors('export const g = "Agora"; export const h = (n: number) => n.toLocaleString("en-US");', screen), []);
  assert.deepEqual(await timeErrors('export const i = new Intl.DateTimeFormat("en");', 'packages/core/src/time.ts'), []);
  assert.deepEqual(await timeErrors('export const j = "5m ago";', 'packages/core/src/time-fixture.test.ts'), []);
  assert.deepEqual(await timeErrors('export const k = "Archived just now";', 'packages/minibot/src/reducer.ts'), []);
  assert.equal((await timeErrors('export const l = "Updated just now";', 'packages/minibot/src/reducer.ts')).length, 1);
});
