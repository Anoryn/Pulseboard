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
// pnpm versions differ in whether the separator after `run test:e2e` is
// forwarded. Accept both forms so the documented command cannot try to spawn
// a literal `--` path.
const exeArg = process.argv[2] === '--' ? process.argv[3] : process.argv[2];
const exe = path.resolve(exeArg || path.join(target, 'release/pulseboard.exe'));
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
let healthChecks = 0;
let serviceReady = true;
let mode = 'hold';
let releaseStatus = 200;
let releaseBody = '{"tag_name":"v1.1.0","html_url":"https://github.com/Anoryn/Pulseboard/releases/tag/v1.1.0","draft":false,"prerelease":false}';
const delta = (text) => 'data: ' + JSON.stringify({ choices: [{ delta: { content: text } }] }) + '\r\n\r\n';
const server = http.createServer((req, res) => {
  if (req.url === '/releases/latest') {
    res.writeHead(releaseStatus, { 'Content-Type': 'application/json' });
    return res.end(releaseBody);
  }
  if (req.url === '/health') {
    healthChecks++;
    if (!serviceReady) return res.writeHead(503).end('{"status":"loading"}');
    return res.end('{"status":"ok"}');
  }
  if (req.url !== '/v1/chat/completions') {
    res.writeHead(404);
    return res.end();
  }
  let body = '';
  req.setEncoding('utf8');
  req.on('data', (part) => { body += part; });
  req.on('end', () => {
    requests.push(JSON.parse(body));
    if (mode === 'error') return res.writeHead(500).end('internal-detail ' + base);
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
      // WebView2 Runtime 154+ drops --remote-debugging-port supplied via the
      // standard environment variable; the e2e feature forwards it explicitly.
      PULSEBOARD_WEBVIEW_ARGS: '--remote-debugging-port=0 --remote-allow-origins=*',
      PULSEBOARD_RELEASES_URL: 'http://127.0.0.1:' + server.address().port + '/releases/latest',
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
    const configPath = path.join(cache, 'config.json');
    const readConfig = () => JSON.parse(fs.readFileSync(configPath, 'utf8'));
    const dashboard = () => page.evaluate(() => window.__TAURI_INTERNALS__.invoke('get_dashboard'));
    const saveAi = async () => {
      await click('保存配置');
      // The save button changes its name while the write is still in progress.
      await button('撤销修改').waitFor({ state: 'hidden' });
      await shown('本地 AI 配置已保存');
    };
    const checkWidth = async () => {
      const [content, viewport] = await page.evaluate(() => [document.documentElement.scrollWidth, window.innerWidth]);
      assert.ok(content <= viewport, `Content width ${content}px exceeds ${viewport}px viewport`);
    };
    const rows = page.locator('.drawer-todo-row');
    const summary = page.locator('.ai-insight__summary');

    const checkPresentation = async () => {
      const contents = await page.evaluate(() => [
        document.body.innerText,
        ...Array.from(document.querySelectorAll('[title], [aria-label]'), el =>
          [el.title, el.getAttribute('aria-label')].join(' ')),
      ].join('\n'));
      assert.doesNotMatch(contents, /drawer-smoke-|关注评分|复用缓存|本次重新解析|采集信息|rules\.json|增量扫描|全量扫描|达到阈值|internal-detail/i);
    };
    await button('查看项目 Harbor 详情').waitFor();
    await snapshot('overview');
    await checkPresentation();
    await page.getByLabel('搜索项目', { exact: true }).fill(path.join(root, 'Harbor'));
    await page.getByText('匹配 1 个项目', { exact: true }).waitFor();
    await page.getByTitle('列表视图').click();
    await checkPresentation();
    await page.getByTitle('卡片视图').click();
    await page.getByTitle('清除搜索').click();
    await click('查看项目 Harbor 详情');
    await shown('我的备注');
    await checkPresentation();
    await click('查看完整路径');
    await shown(path.join(root, 'Harbor').replaceAll('\\', '/'));
    await click('收起路径');
    await checkPresentation();
    console.log('PASS overview, search by full path, list and drawer presentation');
    const initial = await dashboard();
    const harborId = initial.projects.find(({ project }) => project.name === 'Harbor').project.id;
    const note = page.getByLabel('我的备注', { exact: true });
    const savedNote = '核对交付清单';
    // Simulate a stale JSON mirror after migration. Saving should modify SQLite alone.
    const legacyNotes = { [harborId]: '过期的旧备注' };
    const external = JSON.stringify({ ...readConfig(), notes: legacyNotes });
    fs.writeFileSync(configPath, external);
    await note.fill(savedNote);
    await note.press('Control+Enter');
    await shown('备注已保存');
    assert.equal(fs.readFileSync(configPath, 'utf8'), external);
    assert.equal((await dashboard()).config.notes[harborId], savedNote);
    await click('AI 洞察');
    await shown('建议先处理');
    assert.ok(requests[0].messages.at(-1).content.includes(savedNote));
    assert.ok(!requests[0].messages.at(-1).content.includes(legacyNotes[harborId]));
    console.log('PASS saved note available to dashboard and local AI, JSON mirror untouched');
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
    mode = 'error';
    await click('重新生成');
    await shown('暂时无法生成摘要，请重试或检查本地 AI 设置。');
    await checkPresentation();
    mode = 'legacy';
    await click('重新生成');
    await shown('兼容完整响应');
    console.log('PASS incomplete stream rejected, service error kept private and plain JSON accepted');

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
    await search.press('Escape');
    assert.equal(await search.inputValue(), '');
    assert.equal(await page.getByRole('dialog').isVisible(), true);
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
    assert.equal(await note.inputValue(), '');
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

    await page.keyboard.press('Escape');
    await click('本地 AI');
    await shown('已连接本机服务');
    assert.equal(await button('启动模型').count() + await button('停止模型').count(), 0);
    await snapshot('ai-connected');
    await page.getByText('高级设置', { exact: true }).click();
    await page.locator('#ai-port').fill('0');
    await click('保存配置');
    await page.getByRole('alert').filter({ hasText: '服务端口' }).waitFor();
    await page.locator('#ai-enabled').click();
    await saveAi();
    assert.equal(readConfig().ai.enabled, false);
    assert.equal(readConfig().ai.port, server.address().port);
    assert.equal(readConfig().ai.models_dir, base);
    assert.equal(await button('刷新状态').count(), 0);
    assert.equal(await page.locator('#ai-port, #ai-model, #ai-models-dir').count(), 0);
    const checksWhenOff = healthChecks;
    await snapshot('ai-off');
    console.log('PASS external service controls, invalid hidden draft discarded, saved AI parameters retained');

    await page.setViewportSize({ width: 900, height: 600 });
    await click('根目录与忽略');
    const ignore = page.locator('#ignore-name-input');
    const seconds = page.getByLabel('刷新间隔秒数');
    await shown('项目根目录');
    assert.equal(await ignore.isVisible() || await seconds.isVisible(), false);
    await checkWidth();
    await snapshot('roots');
    await page.getByText('忽略规则', { exact: true }).click();
    await ignore.fill('example/subdir');
    await ignore.press('Enter');
    await page.getByRole('alert').filter({ hasText: '不支持通配符' }).waitFor();
    await ignore.fill('archive');
    await ignore.press('Enter');
    await button('移除忽略名称 archive').waitFor();
    await page.getByText('定时刷新间隔', { exact: true }).click();
    await seconds.fill('9');
    await click('保存间隔');
    await page.getByRole('alert').filter({ hasText: '86400' }).waitFor();
    // Exercise native validation independently of the form's range checks.
    const active = (await dashboard()).config;
    const beforeInvalid = fs.readFileSync(configPath, 'utf8');
    for (const seconds of [9, 86401]) {
      const error = await page.evaluate((config) => window.__TAURI_INTERNALS__
        .invoke('update_config', { config }).then(() => '', String), { ...active, refresh_interval_sec: seconds });
      assert.match(error, /^刷新间隔/);
    }
    assert.equal(fs.readFileSync(configPath, 'utf8'), beforeInvalid);
    await click('5 分钟');
    await checkWidth();
    await snapshot('roots-expanded');

    await click('规则设置');
    const threshold = page.locator('#rule-todo-threshold');
    await threshold.fill('301');
    assert.equal(await button('保存规则').isDisabled(), true);
    assert.equal(await threshold.getAttribute('aria-invalid'), 'true');
    await threshold.fill('300');
    await page.locator('#rule-check-tests').click();
    await click('根目录与忽略');
    assert.equal(await seconds.inputValue(), '300');
    await click('保存间隔');
    await shown('刷新间隔已保存');
    await click('总览');
    await button('刷新').waitFor();
    // Rule edits should reassess the saved 62-item snapshot, not pick up this
    // new TODO until the next explicit filesystem refresh.
    fs.appendFileSync(source, '\n// TODO 等待下一次扫描');
    await click('规则设置');
    assert.equal(await threshold.inputValue(), '300');
    assert.equal(await page.locator('#rule-check-tests').getAttribute('aria-checked'), 'false');
    await page.locator('#rule-check-readme').click();
    await click('保存规则');
    await shown('规则已保存');
    assert.equal(await button('保存规则').isDisabled(), true);
    await checkWidth();
    await snapshot('rules');
    assert.deepEqual(readConfig().ignore.names, ['archive']);
    assert.equal(readConfig().refresh_interval_sec, 300);
    assert.equal(readConfig().rules.todo_threshold, 300);
    assert.equal(readConfig().ai.enabled, false);
    console.log('PASS collapsed settings, narrow layout, ignore and interval checks, drafts across pages, 300-item threshold');

    await click('本地 AI');
    assert.equal(await button('刷新状态').count(), 0);
    await click('总览');
    await page.locator('.auto-refresh--on').waitFor();
    await button('刷新').waitFor();
    for (const width of [600, 440]) {
      await page.setViewportSize({ width, height: width === 600 ? 480 : 500 });
      await checkWidth();
      await snapshot('overview-' + width);
      await page.getByTitle('列表视图').click();
      await checkWidth();
      await page.getByTitle('卡片视图').click();
    }
    console.log('PASS compact card and list layouts at 600x480 and 440x500');
    await page.setViewportSize({ width: 1366, height: 768 });
    await page.getByTitle('列表视图').click();
    assert.equal(await page.locator('.project-table th').filter({ hasText: '提示' }).count(), 0);
    await page.getByTitle('卡片视图').click();
    await click('查看项目 Harbor 详情');
    await shown('我的备注');
    const drawer = page.getByRole('dialog');
    await shown('62 处标记');
    assert.doesNotMatch(await drawer.innerText(), /AI 洞察|设置本地 AI|未启用检查|缺少测试|依赖清单|最近提交/);
    assert.equal(await drawer.locator('.check-chip').count(), 0);
    assert.equal(await button('保存备注').isDisabled(), true);
    assert.equal(await note.inputValue(), savedNote);
    assert.deepEqual(readConfig().notes, legacyNotes);
    await snapshot('drawer-off');
    await page.keyboard.press('Escape');
    assert.equal(healthChecks, checksWhenOff);
    await click('本地 AI');
    await page.locator('#ai-enabled').click();
    await shown('已连接本机服务');
    await saveAi();
    assert.equal(readConfig().ai.enabled, true);
    await click('总览');
    await click('查看项目 Harbor 详情');
    await button('AI 洞察').waitFor();
    mode = 'legacy';
    await click('AI 洞察');
    await shown('兼容完整响应');
    const prompt = requests.at(-1).messages.at(-1).content;
    assert.match(prompt, /当前状态：活跃中/);
    assert.doesNotMatch(prompt, /缺少测试|已达到提醒数量/);
    assert.ok(prompt.includes(savedNote));
    await note.fill('');
    await click('保存备注');
    await shown('备注已保存');
    assert.equal((await dashboard()).config.notes[harborId], undefined);
    assert.deepEqual(readConfig().notes, legacyNotes);
    await page.keyboard.press('Escape');
    assert.deepEqual(errors, []);
    console.log('PASS disabled checks, no AI probes when off, re-enable without losing settings');

    fs.writeFileSync(path.join(cache, 'rules.json'), JSON.stringify({
      ...readConfig().rules, todo_threshold: 4200,
    }));
    await click('刷新');
    await button('刷新').waitFor();
    await click('查看项目 Harbor 详情');
    await shown('63 处标记');
    assert.equal(await note.inputValue(), '');
    console.log('PASS settings preserve notes and refresh does not restore deleted notes from JSON');
    await page.keyboard.press('Escape');
    await click('规则设置');
    await page.locator('#todo-warning').waitFor();
    assert.equal(await threshold.inputValue(), '4200');
    await page.locator('#rule-check-readme').click();
    await click('保存规则');
    await shown('规则已保存');
    assert.equal(readConfig().rules.todo_threshold, 4200);
    // A settings save can pick up external rule edits. The status should then
    // reflect the new rules but still use the existing filesystem snapshot.
    fs.appendFileSync(source, '\n// TODO 尚未刷新');
    fs.writeFileSync(path.join(cache, 'rules.json'), JSON.stringify({
      ...readConfig().rules, todo_threshold: 63,
    }));
    await click('根目录与忽略');
    await click('关闭定时');
    await click('保存间隔');
    await shown('刷新间隔已保存');
    assert.equal(readConfig().refresh_interval_sec, 0);
    await click('总览');
    assert.equal(await page.locator('.auto-refresh').count(), 0);
    await button('刷新').waitFor();
    await click('查看项目 Harbor 详情');
    await shown('README 已检测到');
    assert.equal(await drawer.locator('.check-chip').count(), 1);
    await shown('63 处标记');
    await drawer.getByText('有 63 条待办，已达到提醒数量（63 条）', { exact: true }).waitFor();
    assert.deepEqual(errors, []);
    console.log('PASS cached reassessment, legacy threshold retained, external rules, single check displayed');

    await page.keyboard.press('Escape');
    const oldConfig = readConfig();
    await click('根目录与忽略');
    await click('5 分钟');
    await seconds.fill('0');
    assert.equal(await button('保存间隔').isDisabled(), true);
    await click('本地 AI');
    const aiSwitch = page.locator('#ai-enabled');
    await aiSwitch.click();
    await aiSwitch.click();
    await shown('已连接本机服务');
    assert.equal(await button('保存配置').count(), 0);
    await click('总览');
    fs.writeFileSync(path.join(cache, 'config.json'), JSON.stringify({
      ...oldConfig, refresh_interval_sec: 60, ai: { ...oldConfig.ai, enabled: false },
    }));
    await click('根目录与忽略');
    await click('5 分钟');
    await click('保存间隔');
    await page.getByRole('alert').filter({ hasText: '配置已变化' }).waitFor();
    assert.equal(readConfig().refresh_interval_sec, 60);
    assert.equal(readConfig().ai.enabled, false);
    await seconds.fill('0');
    await click('总览');
    await click('刷新');
    await button('刷新').waitFor();
    await click('根目录与忽略');
    assert.equal(await seconds.inputValue(), '60');
    assert.equal(await button('保存间隔').isDisabled(), true);
    await click('本地 AI');
    assert.equal(await aiSwitch.getAttribute('aria-checked'), 'false');
    assert.equal(await button('刷新状态').count(), 0);
    await click('总览');
    console.log('PASS stale settings rejected and reverted drafts follow changes from disk');

    const oldModels = path.join(base, 'old-models');
    const newModels = path.join(base, 'new-models');
    fs.mkdirSync(path.join(oldModels, 'sub'), { recursive: true });
    fs.mkdirSync(newModels);
    fs.writeFileSync(path.join(oldModels, 'sub', 'manual.gguf'), '');
    fs.writeFileSync(path.join(oldModels, 'preferred-chat.gguf'), '');
    fs.writeFileSync(path.join(newModels, 'new-chat.gguf'), '');
    const legacyAi = { ...oldConfig.ai, port: 0, models_dir: oldModels, model: 'sub/manual.gguf' };
    fs.writeFileSync(path.join(cache, 'config.json'), JSON.stringify({ ...oldConfig, ai: legacyAi }));
    await click('刷新');
    await button('刷新').waitFor();
    await click('本地 AI');
    await page.locator('#ai-enabled').click();
    await saveAi();
    assert.deepEqual(readConfig().ai, { ...legacyAi, enabled: false });
    await page.locator('#ai-enabled').click();
    await click('保存配置');
    await page.getByRole('alert').filter({ hasText: '服务端口' }).waitFor();
    assert.equal(readConfig().ai.enabled, false);
    assert.deepEqual(errors, []);
    console.log('PASS disable with invalid saved port, validate again before enabling');

    // Keep the fixture port reserved but report it as unready. This exposes
    // the model picker without starting a real llama process.
    serviceReady = false;
    await page.locator('#ai-port').fill(String(server.address().port));
    await saveAi();
    await shown('端口已占用，服务未就绪');
    const model = page.locator('#ai-model');
    assert.equal(await model.locator('option:checked').innerText(), 'manual.gguf');
    await model.selectOption('');
    assert.doesNotMatch(await page.locator('main').innerText(), /自动选择 · manual\.gguf/);
    await saveAi();
    await shown('自动选择 · preferred-chat.gguf');
    await page.getByText('程序和模型目录', { exact: true }).click();
    await page.locator('#ai-models-dir').fill(newModels);
    await model.waitFor({ state: 'hidden' });
    await saveAi();
    await shown('自动选择 · new-chat.gguf');
    assert.doesNotMatch(await model.innerText(), /manual\.gguf|preferred-chat\.gguf/);
    assert.equal(readConfig().ai.models_dir, newModels);
    assert.equal(readConfig().ai.model, null);
    assert.deepEqual(errors, []);
    console.log('PASS relative model, automatic selection and model directory change');

    fs.writeFileSync(configPath, JSON.stringify({ ...readConfig(), refresh_interval_sec: 86401 }));
    await click('总览');
    await click('刷新');
    await button('刷新').waitFor();
    await click('根目录与忽略');
    const warning = page.locator('.settings-warning').filter({ hasText: '刷新间隔超出范围' });
    await warning.waitFor();
    assert.equal(await seconds.inputValue(), '86400');
    assert.equal(readConfig().refresh_interval_sec, 86401);
    await click('保存间隔');
    await shown('刷新间隔已保存');
    await warning.waitFor({ state: 'hidden' });
    assert.equal(readConfig().refresh_interval_sec, 86400);
    assert.deepEqual(errors, []);
    console.log('PASS out-of-range IPC updates rejected, invalid disk interval corrected only on save');

    await click('检查更新');
    await shown('发现新版本 v1.1.0');
    assert.ok((await page.locator('.settings-update').innerText()).includes('https://github.com/Anoryn/Pulseboard/releases/tag/v1.1.0'));
    releaseBody = '{"tag_name":"v1.0.1","html_url":"https://github.com/Anoryn/Pulseboard/releases/tag/v1.0.1","draft":false,"prerelease":false}';
    await click('检查更新');
    await page.locator('.settings-update').filter({ hasText: '当前已是最新版本（v1.0.1）' }).waitFor();
    releaseStatus = 500;
    releaseBody = 'internal-detail secret-release-token';
    await click('检查更新');
    await page.getByRole('alert').filter({ hasText: '暂时无法连接更新服务' }).waitFor();
    assert.doesNotMatch(await page.locator('body').innerText(), /internal-detail|secret-release-token/);
    assert.deepEqual(errors, []);
    console.log('PASS update check, latest version and private error filtering');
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
