import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';

const ui = new URL('../desktop/crates/ui/', import.meta.url);
const source = readFileSync(new URL('src/website_icons.rs', ui), 'utf8');
const entries = [...source.matchAll(/&\[(.+)\],\s*"minicode\/websites\/(.+)\.svg",\s*include_bytes!\("\.\.\/(.+)"\)/g)];
if (!entries.length || entries.length !== source.split('include_bytes!').length - 1) {
  throw new Error('Could not read all desktop website marks');
}
const folder = new URL('../packages/ui-native/src/markdown/', import.meta.url);
const output = new URL('websiteMarks.json', folder);
const cell = 14;
const columns = Math.ceil(Math.sqrt(entries.length));
const side = columns * cell;
const marks = entries.map(([, aliases, name]) => [JSON.parse(`[${aliases}]`), name]);
const svg = entries.map(([, , name, path], index) => {
  const source = readFileSync(new URL(path, ui), 'utf8').trim();
  const root = /^<svg\b([^>]*)>/.exec(source);
  if (!root || !/\bviewBox=/.test(root[1])) throw new Error(`Missing SVG viewBox for ${name}`);
  const attributes = root[1].replace(/\s(?:width|height)="[^"]*"/g, '');
  const x = (index % columns) * cell;
  const y = Math.floor(index / columns) * cell;
  return `<svg x="${x}" y="${y}" width="${cell}" height="${cell}"${attributes}>${source.slice(root[0].length)}`;
}).join('');
const atlas = `<svg xmlns="http://www.w3.org/2000/svg" width="${side}" height="${side}" viewBox="0 0 ${side} ${side}" color="black">${svg}</svg>`;
const globeWidth = cell + 3;
const globe = readFileSync(new URL('assets/icons/hugeicons/globe.svg', ui), 'utf8').trim()
  .replace('<svg', '<svg x="0" y="0"')
  .replace(/width="24" height="24"/, `width="${cell}" height="${cell}"`);
const fallback = `<svg xmlns="http://www.w3.org/2000/svg" width="${globeWidth}" height="${cell}">${globe}</svg>`;
const hash = data => createHash('sha256').update(data).digest('hex');
const check = process.argv.includes('--check');
const sources = [['website-marks', atlas], ['website-globe', fallback]];
const images = sources.flatMap(([label, source]) => [1, 4].map(scale => {
  const name = `${label}${scale === 1 ? '' : '@4x'}.png`;
  const path = new URL(name, folder);
  const bytes = check
    ? readFileSync(path)
    : execFileSync('rsvg-convert', ['--zoom', String(scale)], { input: source });
  return { name, path, bytes };
}));
const sourceHash = hash(sources.map(([, source]) => source).join(''));
const json = `{\n  "cell": ${cell},\n  "columns": ${columns},\n  "globeWidth": ${globeWidth},\n  "source": "${sourceHash}",\n  "images": ${JSON.stringify(Object.fromEntries(images.map(({ name, bytes }) => [name, hash(bytes)])))},\n  "marks": [\n    ${marks.map(mark => JSON.stringify(mark)).join(',\n    ')}\n  ]\n}\n`;
if (check) {
  if (readFileSync(output, 'utf8') !== json) throw new Error('Run node scripts/generate-feed-website-marks.mjs');
} else {
  for (const { path, bytes } of images) writeFileSync(path, bytes);
  writeFileSync(output, json);
}
