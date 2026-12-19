<script lang="ts">
  import { highlightLines, languageFor } from '../lib/comparison';
  let {
    text,
    path,
    patch = false,
  }: { text: string; path: string; patch?: boolean } = $props();
  async function lines(text: string, path: string, patch: boolean) {
    const raw = text.split('\n');
    const lang = languageFor(path);
    if (!patch)
      return (await highlightLines(text, lang)).map((tokens) => ({
        tokens,
        prefix: '',
      }));
    let hunk = false;
    const prefixes = raw.map((line) => {
      if (line.startsWith('@@')) hunk = true;
      return hunk && /^[+\- ]/.test(line) ? line[0] : '';
    });
    const source = raw.map((line, i) => (prefixes[i] ? line.slice(1) : ''));
    const versions = await Promise.all(
      ['+', '-'].map((sign) =>
        highlightLines(
          source
            .map((line, i) => (prefixes[i] === sign ? '' : line))
            .join('\n'),
          lang,
        ),
      ),
    );
    return raw.map((line, i) => ({
      prefix: prefixes[i],
      tokens: prefixes[i]
        ? versions[prefixes[i] === '+' ? 1 : 0][i]
        : [{ content: line, color: '#91a6bb' }],
    }));
  }
  let colored = $derived(lines(text, path, patch));
</script>

<pre
  aria-label={patch
    ? 'Read-only diff for ' + path
    : undefined}>{#await colored}{text}{:then rows}{#each rows as row, i}<span
        class:added={row.prefix === '+'}
        class:removed={row.prefix === '-'}
        >{row.prefix}{#each row.tokens as token}<span style:color={token.color}
            >{token.content}</span
          >{/each}</span
      >{i + 1 < rows.length ? '\n' : ''}{/each}{/await}</pre>
