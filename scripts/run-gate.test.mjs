import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { GATES, runGate, spawnStep } from './run-gate.mjs';

const repository = join(dirname(fileURLToPath(import.meta.url)), '..');

const scripted = codes => {
  const ran = [];
  return { ran, execute: async step => { ran.push(step.name); return { code: codes[step.name] ?? 0 }; } };
};

test('an early failing step leaves the later independent steps running and the closing list names it with its exit code', async () => {
  const { ran, execute } = scripted({ lint: 2 });
  const lines = [];
  const steps = [{ name: 'catalog', run: ['a'] }, { name: 'lint', run: ['b'] }, { name: 'test', run: ['c'] }];
  const { code } = await runGate('check', steps, { execute, log: line => lines.push(line) });
  assert.deepEqual(ran, ['catalog', 'lint', 'test']);
  assert.equal(code, 1);
  const closing = lines.slice(lines.findIndex(line => line.includes('did not pass')));
  assert.deepEqual(closing, ['\ncheck gate: 1 of 3 steps did not pass:', '  failed   lint: exit 2']);
});

test('a step whose needed step failed is reported as not run, never as passed', async () => {
  const { ran, execute } = scripted({ 'cargo check': 101 });
  const lines = [];
  const steps = [
    { name: 'cargo check', run: ['a'] },
    { name: 'nextest', run: ['b'], needs: 'cargo check' },
    { name: 'icons', run: ['c'] },
  ];
  const { code, results } = await runGate('native', steps, { execute, log: line => lines.push(line) });
  assert.deepEqual(ran, ['cargo check', 'icons']);
  assert.equal(code, 1);
  assert.equal(results.get('nextest').status, 'not run');
  assert.ok(lines.includes('  not run  nextest: needs cargo check, which did not pass'));
});

test('a gate whose steps all pass exits zero and says so', async () => {
  const lines = [];
  const { code } = await runGate('check', [{ name: 'lint', run: ['a'] }], { execute: scripted({}).execute, log: line => lines.push(line) });
  assert.equal(code, 0);
  assert.equal(lines.at(-1), '\ncheck gate: all 1 steps passed');
});

test('a gate interrupted by a signal runs no further steps and lists them as not run', async () => {
  const ran = [];
  const execute = async step => { ran.push(step.name); return { code: null, signal: 'SIGTERM', interrupted: 'SIGTERM' }; };
  const lines = [];
  const { code } = await runGate('check', [{ name: 'test', run: ['a'] }, { name: 'capabilities', run: ['b'] }], { execute, log: line => lines.push(line) });
  assert.deepEqual(ran, ['test']);
  assert.equal(code, 143);
  assert.ok(lines.includes('  not run  capabilities: the gate was interrupted by SIGTERM'));
});

test('a step that needs a later or unknown step is refused before anything runs', async () => {
  const { ran, execute } = scripted({});
  await assert.rejects(runGate('native', [{ name: 'nextest', run: ['a'], needs: 'cargo check' }, { name: 'cargo check', run: ['b'] }], { execute, log: () => {} }), /needs "cargo check", which is not an earlier step/);
  assert.deepEqual(ran, []);
});

test('every needed step in both gates is an earlier step of the same gate', () => {
  for (const steps of Object.values(GATES)) {
    steps.forEach((step, index) => {
      if (step.needs) assert.ok(steps.slice(0, index).some(earlier => earlier.name === step.needs), step.name);
    });
  }
});

test('a real step reports its exit code, a signal, and a command that cannot start', async () => {
  const root = mkdtempSync(join(tmpdir(), 'run-gate-'));
  assert.deepEqual(await spawnStep({ run: [process.execPath, '-e', 'process.exit(3)'] }, root), { code: 3, signal: null, interrupted: undefined });
  assert.equal((await spawnStep({ run: [process.execPath, '-e', 'process.kill(process.pid, "SIGKILL")'] }, root)).signal, 'SIGKILL');
  assert.equal((await spawnStep({ run: ['run-gate-missing-command'] }, root)).code, 127);
});

function runTestStep(failing) {
  const root = mkdtempSync(join(tmpdir(), 'run-gate-test-step-'));
  const record = join(root, 'suites.log');
  const { test: script } = JSON.parse(readFileSync(join(repository, 'package.json'), 'utf8')).scripts;
  writeFileSync(join(root, 'package.json'), JSON.stringify({ name: 'test-step-probe', private: true, scripts: { test: script } }));
  writeFileSync(join(root, 'pnpm-workspace.yaml'), 'packages:\n  - "suites/*"\n');
  writeFileSync(join(root, 'suite.mjs'), `import { appendFileSync } from 'node:fs';
const [name, failing] = process.argv.slice(2);
appendFileSync(${JSON.stringify(record)}, 'start ' + name + '\\n');
setTimeout(() => { appendFileSync(${JSON.stringify(record)}, 'end ' + name + '\\n'); process.exitCode = name === failing ? 1 : 0; }, 300);
`);
  for (const name of SUITES) {
    mkdirSync(join(root, 'suites', name), { recursive: true });
    writeFileSync(join(root, 'suites', name, 'package.json'), JSON.stringify({ name, private: true, scripts: { test: `node ../../suite.mjs ${name} ${failing}` } }));
  }
  const step = GATES.check.find(candidate => candidate.name === 'test');
  const ran = spawnSync(step.run[0], step.run.slice(1), { cwd: root, encoding: 'utf8' });
  return { ran, events: readFileSync(record, 'utf8').trim().split('\n') };
}
const SUITES = ['first', 'second', 'third'];
const started = events => events.filter(event => event.startsWith('start')).map(event => event.split(' ')[1]).sort();

test("the check gate's test step runs one package's suite at a time, so the phone suites never share the runner", () => {
  const { ran, events } = runTestStep('none');
  assert.equal(ran.status, 0, ran.stderr + ran.stdout);
  assert.equal(events.length, SUITES.length * 2, events.join(', '));
  for (let index = 0; index < events.length; index += 2) {
    const [start, end] = [events[index].split(' '), events[index + 1].split(' ')];
    assert.deepEqual([start[0], end[0], end[1]], ['start', 'end', start[1]], `suites overlapped: ${events.join(', ')}`);
  }
  assert.deepEqual(started(events), SUITES);
});

test("a failing package suite fails the check gate's test step without skipping the suites after it", () => {
  const { ran, events } = runTestStep('first');
  assert.notEqual(ran.status, 0, 'the test step passed although a suite failed');
  assert.deepEqual(started(events), SUITES, `suites run: ${events.join(', ')}`);
});
