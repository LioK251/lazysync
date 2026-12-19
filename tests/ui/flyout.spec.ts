import { test, expect, type Page } from '@playwright/test';
async function mockNative(page: Page, mac = false) {
  await page.addInitScript((mac: boolean) => {
    Object.defineProperty(navigator, 'platform', {
      value: mac ? 'MacIntel' : 'Win32',
      configurable: true,
    });
    const scope = window as unknown as {
      isTauri: boolean;
      commands: { command: string; args: unknown }[];
      __TAURI_INTERNALS__: unknown;
    };
    scope.isTauri = true;
    scope.commands = [];
    scope.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: () => 1,
      invoke: async (command: string, args: unknown) => {
        scope.commands.push({ command, args });
        if (command === 'plugin:dialog|open')
          return '\\\\?\\C:\\hard drive\\Scripts';
        if (command.startsWith('plugin:')) return 0;
        const modulePath = '/src/lib/preview.ts';
        const fixture = await import(modulePath);
        const mode = location.search;
        if (mode.includes('history') && command === 'get_history') {
          return Array.from({ length: 20 }, (_, i) => ({
            oid: i.toString().padStart(40, '0'),
            summary: 'Update field notes ' + (20 - i),
            author: 'Morgan',
            timestamp: new Date(Date.now() - i * 3600000).toISOString(),
          }));
        }
        if (mode.includes('long') && command === 'get_settings') {
          const settings = await fixture.callPreview(command, args);
          settings.repositories[0].remote.fullName =
            'morgan/' + 'long'.repeat(50);
          settings.repositories[0].branch = 'feature/' + 'branch'.repeat(20);
          settings.deviceName = 'computer'.repeat(20);
          settings.automation = 'afterChanges';
          return settings;
        }
        if (mode.includes('recovery')) {
          if (command === 'get_status')
            return {
              ...(await fixture.callPreview(command, args)),
              phase: 'paused',
              recovery: true,
            };
          if (mode.includes('error') && command === 'get_recovery_status')
            throw {
              code: 'storage',
              message: 'Cannot read recovery',
              action: 'Check folder access.',
            };
        }
        if (mode.includes('large')) {
          if (
            command === 'get_comparison_files' ||
            command === 'get_comparison_page'
          ) {
            const { offset = 0, query = '' } = (args ?? {}) as {
              offset?: number;
              query?: string;
            };
            const files = Array.from({ length: 729 }, (_, i) => ({
              path: 'scripts/file-' + i + '.luau',
              status: 'modified',
              localSize: 200,
              cloudSize: 200,
            })).filter((f) => f.path.includes(query));
            return {
              snapshot: 'sample',
              cloudOid: '123456789',
              branch: 'main',
              checkedAt: new Date().toISOString(),
              total: files.length,
              files: files.slice(offset, offset + 100),
            };
          }
          if (command === 'get_file_comparison') {
            const { path } = args as { path: string };
            return {
              path,
              local: 'local count: number = 42\n-- <img src=x>\nreturn true',
              cloud: 'local count: number = 20\n-- <img src=x>\nreturn false',
              localSize: 200,
              cloudSize: 200,
              binary: false,
              truncated: false,
            };
          }
        }
        return fixture.callPreview(command, args);
      },
    };
  }, mac);
}
test.beforeEach(async ({ page }) => {
  await page.goto('/?preview');
  await expect(
    page.getByRole('button', { name: 'Sync Now', exact: true }),
  ).toBeVisible();
});
test('compact flyout, pending diff, history, and sync feedback', async ({
  page,
}) => {
  await expect(
    page.getByRole('heading', { name: 'lazysync', exact: true }),
  ).toBeVisible();
  await expect(page.getByText('Ready to sync', { exact: true })).toBeVisible();
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= 300),
  ).toBe(true);
  const toggle = await page
    .getByRole('switch', { name: 'Automatic sync' })
    .boundingBox();
  const area = await page.locator('.content').boundingBox();
  expect(toggle!.y + toggle!.height).toBeLessThanOrEqual(
    area!.y + area!.height,
  );
  await expect(
    page.getByRole('button', { name: 'Quit', exact: true }),
  ).toHaveCount(0);
  await page.screenshot({ path: test.info().outputPath('flyout.png') });
  await page.setViewportSize({ width: 1120, height: 640 });
  await page.getByRole('button', { name: 'Diff Checker', exact: true }).click();
  await expect(
    page.getByRole('region', { name: 'Diff Checker', exact: true }),
  ).toBeVisible();
  await expect(
    page.locator('.code-cell code span[style]').first(),
  ).toBeVisible();
  await expect(page.locator('.code-row.changed').first()).toBeVisible();
  const comparison = await page.locator('.difference-checker').boundingBox();
  expect(comparison!.width).toBe(1120);
  await expect(page.locator('.flyout')).toBeHidden();
  await page.getByRole('button', { name: 'Sync panel' }).click();
  await expect(page.locator('.flyout')).toHaveCSS('width', '300px');
  await expect(page.locator('.difference-checker')).toHaveCSS(
    'width',
    '1120px',
  );
  await page.keyboard.press('Escape');
  await expect(page.locator('.flyout')).toBeHidden();
  await page.screenshot({
    path: test.info().outputPath('difference-checker.png'),
  });
  await page.getByRole('button', { name: /cover.png/ }).click();
  await expect(
    page.locator('.comparison-sides').getByText('8 KiB', { exact: true }),
  ).toBeVisible();
  await expect(
    page.locator('.comparison-sides').getByText('4 KiB', { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole('heading', { name: 'Binary file' }),
  ).toBeVisible();
  await page.getByRole('button', { name: /old-notes.txt/ }).click();
  await expect(
    page.getByText('Missing locally. The cloud file is shown on the right.'),
  ).toBeVisible();
  await page.getByRole('button', { name: /ideas.md/ }).click();
  await expect(
    page.getByText('Not in the cloud. The local file is shown on the left.'),
  ).toBeVisible();
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'History', exact: true }).click();
  await page.getByRole('button', { name: /Add research notes/ }).click();
  await expect(page.getByText('a18cf73', { exact: false })).not.toBeVisible();
  await expect(page.getByText('notes/ideas.md', { exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Sync Now', exact: true }).click();
  await expect(
    page.getByText('All changes synced', { exact: true }),
  ).toBeVisible();
});

test('resized flyout and dialogs fill the window and keep the grip reachable', async ({
  page,
}) => {
  await page.setViewportSize({ width: 520, height: 720 });
  const flyout = await page.locator('.flyout').boundingBox();
  expect(flyout!.width).toBe(520);
  expect(flyout!.height).toBe(720);
  await page.getByRole('button', { name: /Repository.*field-notes/ }).click();
  const remembered = page.getByText('C:\\Projects\\field-notes', {
    exact: true,
  });
  await expect(remembered).toBeVisible();
  await expect(remembered).toHaveAttribute(
    'title',
    'C:\\Projects\\field-notes',
  );
  const dialog = await page.getByRole('dialog').boundingBox();
  expect(dialog!.width).toBe(520);
  expect(dialog!.height).toBe(720);
  const grip = page
    .getByRole('dialog')
    .getByRole('button', { name: 'Resize window', exact: true });
  await grip.focus();
  await expect(grip).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Shift+ArrowDown');
  await expect(page.getByText(/Could not resize/)).toHaveCount(0);
  await page.setViewportSize({ width: 300, height: 360 });
  await expect(grip).toBeInViewport();
  await page
    .getByRole('button', { name: 'Create private repository', exact: true })
    .click();
  await page
    .getByRole('textbox', { name: 'Local folder', exact: true })
    .fill('\\\\?\\C:\\hard drive\\Scripts');
  await expect(
    page.getByRole('textbox', { name: 'Local folder', exact: true }),
  ).toHaveValue('C:\\hard drive\\Scripts');
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 1380, height: 780 });
  await page.getByRole('button', { name: 'Diff Checker', exact: true }).click();
  await expect(
    page.getByRole('region', { name: 'Diff Checker', exact: true }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Sync panel' }).click();
  await expect(page.locator('.flyout')).toHaveCSS('width', '300px');
  await expect(page.locator('.difference-checker')).toHaveCSS(
    'width',
    '1080px',
  );
  await page.getByRole('button', { name: 'Collapse sync panel' }).click();
  await expect(page.locator('.flyout')).toBeHidden();
  expect((await page.locator('.app-shell').boundingBox())!.width).toBe(1380);
});

test('native resize commands support mouse, keyboard, dialog sizing, and saving before hide', async ({
  page,
}) => {
  await mockNative(page);
  await page.goto('/');
  const grip = page.getByRole('button', { name: 'Resize window', exact: true });
  await grip.hover();
  await expect(grip).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await expect(grip).not.toHaveAttribute('title');
  await grip.click();
  await grip.press('ArrowRight');
  await grip.press('Shift+ArrowDown');
  await grip.press('ArrowLeft');
  await grip.press('ArrowUp');
  await page.getByRole('button', { name: /Repository.*field-notes/ }).click();
  await page
    .getByRole('button', { name: 'Create private repository', exact: true })
    .click();
  await page.getByRole('button', { name: 'Choose local folder' }).click();
  await expect(
    page.getByRole('textbox', { name: 'Local folder', exact: true }),
  ).toHaveValue('C:\\hard drive\\Scripts');
  await page
    .getByRole('dialog')
    .getByRole('button', { name: 'Resize window', exact: true })
    .press('Shift+ArrowRight');
  await page.keyboard.press('Escape');
  await page
    .getByRole('button', { name: 'Hide lazysync', exact: true })
    .click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as unknown as { commands: { command: string }[] }).commands
          .filter((c) =>
            ['persist_window_size', 'plugin:window|hide'].includes(c.command),
          )
          .map((c) => c.command),
      ),
    )
    .toEqual(['persist_window_size', 'plugin:window|hide']);
  const commands = await page.evaluate(
    () =>
      (window as unknown as { commands: { command: string; args: unknown }[] })
        .commands,
  );
  expect(
    commands.some((c) => c.command === 'plugin:window|start_resize_dragging'),
  ).toBe(true);
  expect(
    commands.filter((c) => c.command === 'resize_window_by').map((c) => c.args),
  ).toEqual([
    { width: 16, height: 0 },
    { width: 0, height: 64 },
    { width: -16, height: 0 },
    { width: 0, height: -16 },
    { width: 64, height: 0 },
  ]);
  expect(
    commands
      .filter((c) =>
        ['persist_window_size', 'plugin:window|hide'].includes(c.command),
      )
      .map((c) => c.command),
  ).toEqual(['persist_window_size', 'plugin:window|hide']);
});
test('picker search, write permissions, private creation form', async ({
  page,
}) => {
  await page.getByRole('button', { name: /Repository.*field-notes/ }).click();
  await expect(
    page.getByRole('dialog', { name: 'Repositories' }),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: /team\/design-system/ }),
  ).toBeDisabled();
  await page
    .getByRole('textbox', { name: 'Search loaded repositories' })
    .fill('dotfiles');
  await expect(
    page.getByRole('button', { name: /morgan\/dotfiles/ }),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: /team\/design-system/ }),
  ).toHaveCount(0);
  await page
    .getByRole('button', { name: 'Create private repository', exact: true })
    .click();
  await expect(
    page.getByRole('dialog', { name: 'Create private repository' }),
  ).toBeVisible();
  await expect(page.getByLabel('Repository name')).toBeVisible();
  await expect(
    page.getByRole('textbox', { name: 'Local folder', exact: true }),
  ).toBeVisible();
  await page.getByText('Ignored files & folders', { exact: true }).click();
  await page
    .getByRole('textbox', { name: 'Local folder', exact: true })
    .fill('C:\\Projects\\new-project');
  await page
    .getByRole('checkbox', { name: 'Ignore .env', exact: true })
    .check();
  await expect(page.getByLabel('Ignore patterns')).toHaveValue('/.env');
});
test('ignore settings support folder browsing, presets, and safe save', async ({
  page,
}) => {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByText('Repository settings · ignored files', { exact: true })
    .click();
  await expect(
    page
      .locator('.ignore-entry')
      .filter({ hasText: 'video.mov' })
      .getByText('132 MiB', { exact: true }),
  ).toBeVisible();
  await expect(
    page
      .locator('.ignore-entry')
      .filter({ hasText: 'video.mov' })
      .getByText('Over 100 MiB', { exact: true }),
  ).toBeVisible();
  await page
    .getByRole('checkbox', { name: 'Ignore node_modules', exact: true })
    .check();
  await expect(page.getByLabel('Ignore patterns')).toHaveValue(
    '/node_modules/',
  );
  await page.getByRole('button', { name: 'Secrets', exact: true }).click();
  await expect(page.getByLabel('Ignore patterns')).toHaveValue(/\.env/);
  await page.getByRole('button', { name: 'src/', exact: true }).click();
  await expect(
    page.getByRole('checkbox', { name: 'Ignore src/sync.ts', exact: true }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Up one folder' }).click();
  await page.getByRole('button', { name: 'Save ignore rules' }).click();
  await expect(
    page.getByText('Ignore rules saved.', { exact: true }),
  ).toBeVisible();
  const saved = await page.getByLabel('Ignore patterns').inputValue();
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Sync Now', exact: true }).click();
  await expect(
    page.getByText('All changes synced', { exact: true }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByText('Repository settings · ignored files', { exact: true })
    .click();
  await expect(page.getByLabel('Ignore patterns')).toHaveValue(saved);
  await expect(
    page.getByRole('checkbox', { name: 'Ignore node_modules', exact: true }),
  ).toBeChecked();
});
test('settings, automation, and focus are keyboard accessible', async ({
  page,
}) => {
  await page.getByRole('switch', { name: 'Automatic sync' }).click();
  await expect(
    page.getByRole('switch', { name: 'Automatic sync' }),
  ).toHaveAttribute('aria-checked', 'true');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByLabel('Device name').fill('Laptop');
  await page
    .getByRole('combobox', { name: 'Automatic sync', exact: true })
    .selectOption('folderIdle');
  await page
    .getByRole('button', { name: 'Save settings', exact: true })
    .click();
  await expect(page.getByText('Laptop', { exact: true })).toBeVisible();
  await expect(page.getByText('On folder idle', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(
    page.getByRole('button', { name: 'Settings', exact: true }),
  ).toBeFocused();
});

test('macOS grip uses captured pointer movement in flyout and settings', async ({
  page,
}) => {
  await mockNative(page, true);
  await page.goto('/');
  for (const modal of [false, true]) {
    if (modal)
      await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const grip = modal
      ? page
          .getByRole('dialog')
          .getByRole('button', { name: 'Resize window', exact: true })
      : page.getByRole('button', { name: 'Resize window', exact: true });
    const box = (await grip.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(
      box.x + box.width / 2 - 80,
      box.y + box.height / 2 - 40,
      { steps: 4 },
    );
    await page.mouse.up();
  }
  await expect
    .poll(() =>
      page.evaluate(() => {
        const commands = (
          window as unknown as {
            commands: {
              command: string;
              args: { width: number; height: number };
            }[];
          }
        ).commands;
        return commands
          .filter((c) => c.command === 'resize_window_by')
          .reduce(
            (size, c) => ({
              width: size.width + c.args.width,
              height: size.height + c.args.height,
            }),
            { width: 0, height: 0 },
          );
      }),
    )
    .toEqual({ width: -160, height: -80 });
  await expect(page.getByText(/Could not resize/)).toHaveCount(0);
  expect(
    await page.evaluate(() =>
      (window as unknown as { commands: { command: string }[] }).commands.some(
        (c) => c.command === 'plugin:window|start_resize_dragging',
      ),
    ),
  ).toBe(false);
});

test('recovery cancels an interrupted backup without syncing or acting on read errors', async ({
  page,
}) => {
  await mockNative(page);
  await page.goto('/?recovery-error');
  await page.getByRole('button', { name: 'Review recovery' }).click();
  await expect(page.getByRole('alert')).toContainText('Cannot read recovery');
  await expect(
    page.getByRole('button', {
      name: /Cancel interrupted backup|Continue Sync|Finish Recovery/,
    }),
  ).toHaveCount(0);
  await page.goto('/?recovery');
  await page.getByRole('button', { name: 'Review recovery' }).click();
  await expect(
    page.getByText('Stopped while backing up local files'),
  ).toBeVisible();
  await expect(page.getByText('Continue Sync')).toHaveCount(0);
  await page.getByRole('button', { name: 'Cancel interrupted backup' }).click();
  await expect(page.getByText('Sync Now')).toBeEnabled();
  const actions = await page.evaluate(() =>
    (
      window as unknown as { commands: { command: string; args: unknown }[] }
    ).commands.filter((c) =>
      [
        'cancel_interrupted_backup',
        'sync_now',
        'continue_sync',
        'finish_recovery',
      ].includes(c.command),
    ),
  );
  expect(actions).toEqual([
    { command: 'cancel_interrupted_backup', args: { operationId: 'demo' } },
  ]);
});

test('macOS header keeps native controls clear across views', async ({
  page,
}) => {
  await mockNative(page, true);
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Hide lazysync' })).toHaveCount(
    0,
  );
  await expect(page.locator('.app-header')).toHaveCSS('padding-left', '88px');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.locator('.panel-header')).toHaveCSS('padding-left', '88px');
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 900, height: 500 });
  await page.getByText('Diff Checker', { exact: true }).click();
  await expect(page.locator('.comparison-header')).toHaveCSS(
    'padding-left',
    '88px',
  );
  await page.getByRole('button', { name: 'Sync panel' }).click();
  await expect(page.locator('.app-header')).toHaveCSS('padding-left', '16px');
});

test('search, page and navigate syntax-colored word changes in large checkouts', async ({
  page,
}) => {
  await mockNative(page);
  await page.setViewportSize({ width: 1120, height: 640 });
  await page.goto('/?large');
  await page.getByText('Diff Checker', { exact: true }).click();
  await expect(page.locator('.comparison-footer')).not.toContainText(
    /Added|Removed/,
  );
  await expect(page.locator('.comparison-file')).toHaveCount(100);
  await page.getByRole('button', { name: 'Next files' }).click();
  await expect(page.locator('.file-count')).toHaveText('101–200 of 729 files');
  const search = page.getByLabel('Search different files');
  await search.fill('missing');
  await expect(page.getByText('No matching files')).toBeVisible();
  await search.fill('728');
  await expect(page.locator('.file-toolbar')).toContainText('file-728.luau');
  await expect(page.locator('.local .word-change').first()).toHaveText('42');
  await expect(page.locator('.cloud .word-change').first()).toHaveText('20');
  await expect(page.locator('code img')).toHaveCount(0);
  const colors = () =>
    page
      .locator('.code-cell.local code span')
      .evaluateAll(
        (spans) => new Set(spans.map((s) => getComputedStyle(s).color)).size,
      );
  await expect.poll(colors).toBeGreaterThan(2);
  const background = await page
    .locator('.code-row.changed')
    .first()
    .locator('.code-cell')
    .evaluateAll((els) =>
      els.map((el) => getComputedStyle(el).backgroundColor),
    );
  expect(background[0]).not.toBe(background[1]);
  await page.getByRole('button', { name: 'Next change' }).click();
  await expect(page.locator('.change-nav')).toContainText('1 / 2');
  await page.keyboard.press('Alt+ArrowDown');
  await expect(page.locator('.change-nav')).toContainText('2 / 2');
  await page.getByRole('button', { name: 'Previous change' }).click();
  await expect(page.locator('.change-nav')).toContainText('1 / 2');
  await page.getByLabel('Syntax language').selectOption('text');
  await expect.poll(colors).toBe(1);
  await page.getByLabel('Syntax language').selectOption('ruby');
  await expect.poll(colors).toBeGreaterThan(1);
});

test('long repository names and labels fit on Mac and Windows', async ({
  page,
}) => {
  for (const mac of [true, false]) {
    await mockNative(page, mac);
    await page.goto('/?long');
    await expect(page.getByText('After file changes')).toBeVisible();
    expect(
      await page
        .locator('.content')
        .evaluate(
          (el) =>
            el.scrollHeight <= el.clientHeight &&
            el.scrollWidth <= el.clientWidth,
        ),
    ).toBe(true);
    await expect(page.getByRole('switch')).toBeInViewport({ ratio: 1 });
    await expect(page.getByText('Sync Now')).toBeInViewport({ ratio: 1 });
  }
});
test.describe('release screenshots', () => {
  test.use({ deviceScaleFactor: 2 });
  test('compact controls and checker fit at high DPI', async ({ page }) => {
    await mockNative(page);
    await page.goto('/');
    await expect(page.getByText('Ready to sync')).toBeVisible();
    await expect(page.locator('.badge')).toHaveCount(0);
    expect(
      await page
        .locator('.content')
        .evaluate((el) => [
          el.scrollHeight - el.clientHeight,
          el.scrollWidth - el.clientWidth,
        ]),
    ).toEqual([0, 0]);
    await page.screenshot({ path: test.info().outputPath('flyout.png') });
    await page.setViewportSize({ width: 1120, height: 580 });
    await page.getByRole('button', { name: 'Diff Checker' }).click();
    await expect(page.locator('.word-change').first()).toBeVisible();
    await page.screenshot({
      path: test.info().outputPath('difference-checker.png'),
    });
    await page.getByRole('button', { name: 'Close Diff Checker' }).click();
    await expect(
      page.getByRole('button', { name: 'Diff Checker' }),
    ).toBeFocused();
  });
});

test('compact history has a slim scrollbar and supports wheel and keyboard scrolling', async ({
  page,
}) => {
  await mockNative(page);
  await page.goto('/?history');
  await page.getByRole('button', { name: 'History' }).click();
  const list = page.locator('.panel-body');
  await expect(list.locator('.commit-row')).toHaveCount(20);
  expect(
    await list.evaluate(
      (el) => getComputedStyle(el, '::-webkit-scrollbar').width,
    ),
  ).toBe('10px');
  expect(
    await list.evaluate(
      (el) => getComputedStyle(el, '::-webkit-scrollbar-button').display,
    ),
  ).toBe('none');
  await list.hover();
  await page.mouse.wheel(0, 350);
  await expect
    .poll(() => list.evaluate((el) => el.scrollTop))
    .toBeGreaterThan(0);
  await list.locator('.commit-row').last().focus();
  await expect(list.locator('.commit-row').last()).toBeInViewport();
  await page.keyboard.press('Tab');
  await expect(
    page.getByRole('button', { name: 'Next', exact: true }),
  ).toBeFocused();
  await expect(
    page.getByRole('button', { name: 'Next', exact: true }),
  ).toBeInViewport();
  await page.screenshot({ path: test.info().outputPath('history.png') });
});
