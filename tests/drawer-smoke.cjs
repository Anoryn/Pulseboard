// Windows desktop regression test. Use a private WebView2 profile, test projects
// and a loopback HTTP fixture. No real editor, model, or user cache is touched.
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { setTimeout: wait } = require('node:timers/promises');
const { chromium } = require('playwright-core');

const target = path.resolve(__dirname, '../src-tauri/target');
const exe = path.resolve(process.argv[2] || path.join(target, 'release/pulseboard.exe'));
const base = fs.mkdtempSync(path.join(target, 'drawer-smoke-'));
const cache = path.join(base, 'cache');
const root = path.join(base, 'projects');
const output = path.join(base, 'output/playwright');
const editor = path.join(base, 'editor.cjs');
const location = path.join(base, 'location.txt');
const project = path.join(root, 'Harbor', 'src');
const source = path.join(project, 'index.ts');
for (const dir of [cache, output, project, path.join(root, 'Meadow')]) {
  fs.mkdirSync(dir, { recursive: true });
}
fs.writeFileSync(editor, "require('node:fs').writeFileSync(process.argv[2], process.argv[3]);");
fs.writeFileSync(path.join(root, 'Harbor/README.md'), 'Harbor');
fs.writeFileSync(path.join(root, 'Meadow/README.md'), 'Meadow');
fs.writeFileSync(source, [
  ...Array.from({ length: 60 }, (_, i) => '// TODO 整理工作项 ' + (i + 1)),
  '// FIXME 修复归档状态',
  '// HACK 特殊分支',
].join('\n'));

const streams = [];
const requests = [];
let mode = 'hold';
const delta = (text) => 'data: ' + JSON.stringify({ choices: [{ delta: { content: text } }] }) + '\r\n\r\n';
const server = http.createServer((req, res) => {
  if (req.url === '/health') return res.end('{"status":"ok"}');
  if (req.url !== '/v1/chat/completions') {
    res.writeHead(404);
    return res.end();
  }
  let body = '';
  req.setEncoding('utf8');
  req.on('data', (part) => { body += part; });
  req.on('end', () => {
    requests.push(JSON.parse(body));
    if (mode === 'legacy') {
      res.writeHead(200, { 'Content-Type': 'application/json' });
      return res.end(JSON.stringify({ choices: [{ message: { content: '兼容完整响应' } }] }));
    }
    res.writeHead(200, { 'Content-Type': 'text/event-stream; charset=utf-8' });
    streams.push(res);
    if (mode === 'silent') return;
    res.write(delta('建议先处理'));
    if (mode === 'interrupt') res.end();
  });
});

async function until(read, description) {
  for (let n = 0; n < 120; n++) {
    const result = read();
    if (result) return result;
    await wait(100);
  }
  throw new Error('Timed out waiting for ' + description);
}

async function run() {
  console.log('Artifacts', base);
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  fs.writeFileSync(path.join(cache, 'config.json'), JSON.stringify({
    roots: [root],
    refresh_interval_sec: 0,
    ai: { enabled: true, port: server.address().port, models_dir: base },
  }));
  const app = spawn(exe, [], {
    cwd: base,
    windowsHide: true,
    stdio: ['ignore', 'ignore', 'inherit'],
    env: {
      ...process.env,
      PULSEBOARD_CACHE: cache,
      PULSEBOARD_EDITOR: '"' + process.execPath + '" "' + editor + '" "' + location + '"',
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=0',
    },
  });
  let browser, page;
  try {
    const portFile = path.join(cache, 'webview/EBWebView/DevToolsActivePort');
    const port = await until(() => fs.existsSync(portFile) && fs.readFileSync(portFile, 'utf8').split(/\r?\n/)[0], 'WebView2');
    browser = await chromium.connectOverCDP('http://127.0.0.1:' + port);
    const context = browser.contexts()[0];
    page = context.pages()[0] ?? await context.waitForEvent('page', { timeout: 8000 });
    page.setDefaultTimeout(6500);
    const errors = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error' || msg.text().includes('未能取消')) errors.push(msg.text());
    });
    page.on('pageerror', (error) => errors.push(error.message));
    const button = (name) => page.getByRole('button', { name, exact: true });
    const click = (name) => button(name).click();
    const shown = (text) => page.getByText(text, { exact: true }).waitFor();
    const snapshot = (name) => page.screenshot({ path: path.join(output, name + '.png'), animations: 'disabled' });
    const rows = page.locator('.drawer-todo-row');
    const summary = page.locator('.ai-insight__summary');

    await click('查看项目 Harbor 详情');
    await click('AI 洞察');
    await shown('建议先处理');
    assert.equal(requests[0].stream, true);
    assert.equal(streams[0].writableEnded, false);
    await snapshot('stream');
    await click('停止生成');
    await shown('已停止 · 以下为未完成的内容');
    await until(() => streams[0].destroyed, 'cancelled connection');
    await click('重新生成');
    await shown('正在生成…');
    streams[1].end(delta('归档问题。') + 'data: [DONE]\n\n');
    await shown('AI 洞察已生成');
    assert.equal(await summary.innerText(), '建议先处理归档问题。');
    console.log('PASS first delta, cancel, connection closed, retry, complete');

    mode = 'interrupt';
    await click('重新生成');
    await page.getByText(/输出意外中断/).first().waitFor();
    assert.equal(await summary.count(), 0);
    mode = 'legacy';
    await click('重新生成');
    await shown('兼容完整响应');
    console.log('PASS incomplete stream rejected and plain JSON accepted');

    assert.equal(await rows.count(), 30);
    await click('加载更多 · 还剩 32 条');
    assert.equal(await rows.count(), 60);
    await click('加载更多 · 还剩 2 条');
    assert.equal(await rows.count(), 62);
    const search = page.getByLabel('搜索待办内容或文件路径');
    const kind = page.getByLabel('标记类型');
    await search.fill('归档');
    assert.equal(await rows.count(), 1);
    await kind.selectOption('HACK');
    await shown('没有符合筛选条件的标记');
    await search.fill('SRC\\INDEX.ts:62');
    assert.equal(await rows.count(), 1);
    await rows.first().click();
    await until(() => fs.existsSync(location) && fs.readFileSync(location, 'utf8'), 'editor location');
    assert.equal(fs.readFileSync(location, 'utf8'), source + ':62');
    await kind.selectOption('FIXME');
    await search.fill('归档');
    assert.equal(await rows.count(), 1);
    await snapshot('filtered');
    console.log('PASS 30/60/62 rows, search, filter, empty result, editor line 62');

    mode = 'hold';
    await click('重新生成');
    await shown('正在生成…');
    const previous = streams.at(-1);
    await page.keyboard.press('Escape');
    await page.getByRole('dialog').waitFor({ state: 'detached' });
    await until(() => previous.destroyed, 'drawer close disconnect');
    await click('查看项目 Meadow 详情');
    await shown('未发现 TODO / FIXME / HACK 标记');
    assert.equal(await summary.count(), 0);
    assert.equal(await search.count(), 0);
    mode = 'legacy';
    await click('AI 洞察');
    await shown('兼容完整响应');
    console.log('PASS close cancels, no stale result, second project, no page errors');

    mode = 'silent';
    const count = streams.length;
    await click('重新生成');
    await until(() => streams.length > count, 'silent request');
    const silent = streams.at(-1);
    await click('停止生成');
    await shown('已停止生成');
    await until(() => silent.destroyed, 'cancel before first byte');
    assert.equal(await summary.count(), 0);
    assert.deepEqual(errors, []);
    console.log('PASS cancel before first byte, no stale text or WebView errors');
  } catch (error) {
    console.error('Desktop process', app.exitCode, app.signalCode);
    if (page && !page.isClosed()) {
      console.error((await page.locator('body').ariaSnapshot().catch(() => '')).slice(0, 2500));
      await page.screenshot({ path: path.join(output, 'failure.png') }).catch(() => {});
    }
    throw error;
  } finally {
    await browser?.close();
    if (app.exitCode === null) app.kill();
  }
}

run().catch((e) => {
  console.error(e);
  process.exitCode = 1;
}).finally(() => {
  server.close();
  server.closeAllConnections();
});
