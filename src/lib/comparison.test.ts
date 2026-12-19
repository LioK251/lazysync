import { describe, it, expect } from 'vitest';
import {
  comparisonRows,
  coloredRows,
  languages,
  highlightLines,
  languageFor,
  ignorePattern,
} from './comparison';
describe('file comparison', () => {
  it('aligns replacements, added lines, and missing versions', () => {
    expect(comparisonRows('same\nold\n', 'same\nnew\nextra\n')).toEqual([
      { cloud: 0, local: 0, changed: false },
      { cloud: 1, local: 1, changed: true },
      { cloud: null, local: 2, changed: true },
    ]);
    expect(comparisonRows('cloud\n', '')).toEqual([
      { cloud: 0, local: null, changed: true },
    ]);
  });
  it('preserves literal source text and multiline colors', async () => {
    const input = '/* one\ntwo */\nconst text = "<img onerror=alert(1)>";';
    const lines = await highlightLines(input, 'javascript');
    expect(lines[0][0].color).toBeTruthy();
    expect(lines[1][0].color).toBe(lines[0][0].color);
    expect(
      lines.map((line) => line.map((t) => t.content).join('')).join('\n'),
    ).toBe(input);
    expect(languageFor('app.rs')).toBe('rust');
    expect(languageFor('README')).toBe('text');
    expect(languages.length).toBeGreaterThan(200);
    for (const [path, id] of [
      ['test.LUAU', 'luau'],
      ['a.rb', 'ruby'],
      ['x.swift', 'swift'],
      ['a.svelte', 'svelte'],
      ['Dockerfile', 'docker'],
      ['script.ps1', 'powershell'],
    ])
      expect(languageFor(path)).toBe(id);
  });
  it('marks only changed words across syntax tokens', async () => {
    const a = 'local name = "old value"',
      b = 'local name = "new value"';
    const [pair] = await coloredRows(a, b, 'luau', comparisonRows(a, b));
    expect(
      pair.cloud
        .filter((t) => t.marked)
        .map((t) => t.content)
        .join(''),
    ).toBe('old');
    expect(
      pair.local
        .filter((t) => t.marked)
        .map((t) => t.content)
        .join(''),
    ).toBe('new');
    expect(pair.local.map((t) => t.content).join('')).toBe(b);
    expect(new Set(pair.local.map((t) => t.color)).size).toBeGreaterThan(1);
  });
  it('selects literal files without wildcard expansion', () => {
    expect(ignorePattern('notes/[draft]*.txt', false)).toBe(
      '/notes/\\[draft\\]\\*.txt',
    );
    expect(ignorePattern('private notes', true)).toBe('/private\\ notes/');
  });
});
