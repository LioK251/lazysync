import { diffLines, diffWordsWithSpace } from 'diff';
import {
  bundledLanguagesInfo,
  bundledLanguages,
  type BundledLanguage,
} from 'shiki/langs';
import { createHighlighterCore } from 'shiki/core';
import { createJavaScriptRegexEngine } from 'shiki/engine/javascript';
import type { ThemedToken } from 'shiki/core';

export const languages = bundledLanguagesInfo;
const aliases = new Map<string, string>();
for (const lang of languages) {
  for (const key of [lang.id, ...(lang.aliases ?? [])])
    aliases.set(key, lang.id);
}
for (const [key, value] of Object.entries({
  h: 'cpp',
  hpp: 'cpp',
  cc: 'cpp',
  cxx: 'cpp',
  hh: 'cpp',
  htm: 'html',
  svg: 'xml',
  psm1: 'powershell',
  pyi: 'python',
  pyw: 'python',
  jsx: 'jsx',
  env: 'dotenv',
  gitignore: 'text',
  gitconfig: 'ini',
  m: 'objective-c',
  mm: 'objective-cpp',
  ex: 'elixir',
  exs: 'elixir',
  pl: 'perl',
  pm: 'perl',
  ml: 'ocaml',
  fsx: 'fsharp',
  sol: 'solidity',
  dockerfile: 'docker',
  cmakelists: 'cmake',
  sh: 'shellscript',
  zshrc: 'shellscript',
  bashrc: 'shellscript',
  gradle: 'groovy',
  pas: 'pascal',
  s: 'asm',
  vhd: 'vhdl',
  sv: 'system-verilog',
  rakefile: 'ruby',
  gemfile: 'ruby',
  rake: 'ruby',
  ipynb: 'json',
  lock: 'text',
  'cmakelists.txt': 'cmake',
  'cargo.lock': 'toml',
  'go.mod': 'go',
  gitattributes: 'text',
}))
  aliases.set(key, value);
export function languageFor(path: string) {
  const file = path.split(/[\\/]/).pop()!.toLowerCase();
  if (file.startsWith('.env.')) return 'dotenv';
  if (file.startsWith('dockerfile.')) return 'docker';
  return aliases.get(file) ?? aliases.get(file.split('.').pop()!) ?? 'text';
}

let highlighter: ReturnType<typeof createHighlighterCore> | undefined;
export async function highlightLines(
  text: string,
  language: string,
): Promise<ThemedToken[][]> {
  if (language !== 'text' && Object.hasOwn(bundledLanguages, language)) {
    try {
      highlighter ??= createHighlighterCore({
        themes: [import('shiki/themes/github-dark.mjs')],
        engine: createJavaScriptRegexEngine(),
      });
      const h = await highlighter;
      const lang = language as BundledLanguage;
      if (!h.getLoadedLanguages().includes(lang))
        await h.loadLanguage(bundledLanguages[lang]);
      return h.codeToTokens(text, { lang, theme: 'github-dark' }).tokens;
    } catch {
      // Older WebKit engines may not support a grammar's regular expressions.
    }
  }
  return text.split('\n').map((content) => [{ content, offset: 0 }]);
}
export type Piece = { content: string; color?: string; marked?: boolean };
export function markWords(cloud: Piece[], local: Piece[]) {
  const original = cloud.map((t) => t.content).join(''),
    current = local.map((t) => t.content).join('');
  if (!original || !current || original.length + current.length > 4096)
    return { local, cloud };
  const parts = diffWordsWithSpace(original, current, {
    timeout: 10,
    maxEditLength: 128,
  });
  if (!parts) return { local, cloud };
  function mark(tokens: Piece[], side: 'added' | 'removed') {
    const out: Piece[] = [];
    let index = 0,
      offset = 0;
    for (const part of parts!) {
      if (side === 'added' ? part.removed : part.added) continue;
      let left = part.value.length;
      while (left && index < tokens.length) {
        const token = tokens[index];
        const content = token.content.slice(offset, offset + left);
        if (content)
          out.push({ content, color: token.color, marked: part[side] });
        offset += content.length;
        left -= content.length;
        if (offset === token.content.length) {
          index++;
          offset = 0;
        }
      }
    }
    return out;
  }
  return { local: mark(local, 'added'), cloud: mark(cloud, 'removed') };
}
export async function coloredRows(
  cloud: string,
  local: string,
  lang: string,
  rows: ComparisonRow[],
): Promise<{ local: Piece[]; cloud: Piece[] }[]> {
  const [oldLines, newLines] = await Promise.all([
    highlightLines(cloud, lang),
    highlightLines(local, lang),
  ]);
  return rows.map((row) => {
    const a = row.cloud === null ? [] : (oldLines[row.cloud] ?? []);
    const b = row.local === null ? [] : (newLines[row.local] ?? []);
    return row.changed ? markWords(a, b) : { cloud: a, local: b };
  });
}
export type ComparisonRow = {
  local: number | null;
  cloud: number | null;
  changed: boolean;
};
export function comparisonRows(cloud: string, local: string): ComparisonRow[] {
  let cloudLine = 0,
    localLine = 0;
  const rows: ComparisonRow[] = [];
  const changes = diffLines(cloud, local, {
    timeout: 1000,
    maxEditLength: 2000,
  });
  if (!changes) {
    const a = cloud.split('\n'),
      b = local.split('\n');
    if (!a.at(-1)) a.pop();
    if (!b.at(-1)) b.pop();
    for (let i = 0; i < Math.max(a.length, b.length); i++)
      rows.push({
        local: i < b.length ? i : null,
        cloud: i < a.length ? i : null,
        changed:
          a[i] !== b[i] ||
          (i === a.length - 1 && cloud.endsWith('\n') !== local.endsWith('\n')),
      });
    return rows;
  }
  for (let i = 0; i < changes.length; i++) {
    const chunk = changes[i];
    if (chunk.removed && changes[i + 1]?.added) {
      const next = changes[++i];
      for (let n = 0; n < Math.max(chunk.count!, next.count!); n++)
        rows.push({
          cloud: n < chunk.count! ? cloudLine++ : null,
          local: n < next.count! ? localLine++ : null,
          changed: true,
        });
    } else {
      for (let n = 0; n < chunk.count!; n++)
        rows.push({
          cloud: chunk.added ? null : cloudLine++,
          local: chunk.removed ? null : localLine++,
          changed: !!chunk.added || !!chunk.removed,
        });
    }
  }
  return rows;
}
export function ignorePattern(path: string, directory: boolean): string {
  // Root the path and escape Git wildcards so selecting a file ignores that file.
  return '/' + path.replace(/[\\*?\[\]#! ]/g, '\\$&') + (directory ? '/' : '');
}
