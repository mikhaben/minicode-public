import { fileIconName } from '@minicode/core';

/**
 * The names of the curated file-type icons of the approved mockup (`mockup/fileicons.js`):
 * react-material-icon-theme 1.2.0, the desktop FileTypeIcon set. Each app draws them (D16).
 */
export const FILE_ICON_NAMES: ReadonlySet<string> = new Set([
  'c', 'console', 'cpp', 'css', 'database', 'docker', 'document', 'git', 'go', 'html', 'image', 'java', 'javascript', 'json', 'kotlin', 'lock', 'markdown',
  'nodejs', 'pdf', 'pnpm', 'python', 'react', 'react_ts', 'readme', 'ruby', 'rust', 'svg', 'swift', 'table', 'toml', 'tsconfig', 'typescript', 'yaml',
]);

/** The icon name for a file path or name; `document` when the curated set has none for it. */
export function fileIcon(name: string): string { return fileIconName(name, FILE_ICON_NAMES); }

/** The mockup's file-reference test (app.js:26): a path-like name with a known file icon. */
const FILE_REF = /^[\w@.~/-]+\.[A-Za-z0-9]{1,6}(?::\d+|#L\d+)?$/;
/** The file name `text` refers to when inline code reads as a file reference with its own icon. */
export function fileRef(text: string): string | undefined {
  if (!FILE_REF.test(text)) return undefined;
  const name = text.replace(/(:\d+|#L\d+)$/, '');
  return fileIcon(name) === 'document' ? undefined : name;
}
