import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = fileURLToPath(new URL('../dist/', import.meta.url));
const config = JSON.parse(await fs.readFile(new URL('../release.json', import.meta.url), 'utf8'));
async function files(dir) {
  const result = [];
  for (const entry of await fs.readdir(dir, { withFileTypes: true })) {
    const name = path.join(dir, entry.name);
    if (entry.isDirectory()) result.push(...await files(name)); else result.push(name);
  }
  return result;
}
// Read frame delays from GIF blocks, not byte patterns that may also occur
// inside compressed image data. No media executable is needed on the CI host.
function gifDurationMs(data) {
  assert.match(data.toString('ascii', 0, 6), /^GIF8[79]a$/);
  let offset = 13 + ((data[10] & 0x80) ? 3 * (2 << (data[10] & 7)) : 0);
  let delay = 0, duration = 0;
  const skipBlocks = () => {
    for (;;) {
      assert.ok(offset < data.length, 'truncated GIF block');
      const size = data[offset++];
      if (!size) return;
      offset += size;
      assert.ok(offset <= data.length, 'truncated GIF data');
    }
  };
  while (offset < data.length) {
    const marker = data[offset++];
    if (marker === 0x3b) return duration;
    if (marker === 0x21) {
      const label = data[offset++];
      if (label === 0xf9) {
        assert.equal(data[offset], 4);
        delay = data.readUInt16LE(offset + 2) * 10;
      }
      skipBlocks();
    } else if (marker === 0x2c) {
      const packed = data[offset + 8];
      offset += 9 + ((packed & 0x80) ? 3 * (2 << (packed & 7)) : 0);
      offset++; // LZW minimum code size.
      skipBlocks();
      duration += delay;
      delay = 0;
    } else assert.fail(`unexpected GIF block ${marker}`);
  }
  assert.fail('missing GIF trailer');
}
// Count content lines, not the blank lines Markdown uses between blocks.
const contentLines = text => text.split('\n').filter(line => line.trim()).length;
const output = await files(dist);
const htmlFiles = output.filter(f => f.endsWith('.html'));
const isEnglish = (filename) => path.relative(dist, filename).startsWith(`en${path.sep}`);

test('only explicitly public pages and static assets are built', () => {
  const relative = output.map(f => path.relative(dist, f)).sort();
  assert.deepEqual(relative, ['404.html', '_headers', '_routes.json', 'en/guide/faq.html', 'en/guide/getting-started.html', 'en/guide/index.html', 'en/guide/releases.html', 'en/index.html', 'guide/faq.html', 'guide/getting-started.html', 'guide/index.html', 'guide/releases.html', 'icon.svg', 'index.html', 'media/rallycut-demo.mp4', 'media/rallycut-poster.jpg', 'media/rallycut-preview.gif', 'media/rallycut-workbench-poster.webp', 'media/rallycut-workbench-preview.gif', 'media/rallycut-workbench.mp4', 'robots.txt', 'styles.css']);
});
test('all local URLs resolve to a file and fragments resolve to an ID', async () => {
  for (const filename of htmlFiles) {
    const html = await fs.readFile(filename, 'utf8');
    assert.equal(/\{\{\w+\}\}/.test(html), false, filename);
    for (const [, href] of html.matchAll(/(?:href|src|poster)="([^"]+)"/g)) {
      if (/^https?:|^mailto:/.test(href)) continue;
      const [url, fragment] = href.split('#');
      let target = url ? path.resolve(dist, `.${url}`) : filename;
      if (url.endsWith('/')) target = path.join(target, 'index.html');
      assert.ok(target.startsWith(dist), href);
      await fs.access(target);
      if (fragment) {
        const content = await fs.readFile(target, 'utf8');
        assert.ok(content.includes(`id="${fragment}"`), `${filename}: missing ${href}`);
      }
    }
  }
});
test('public downloads and dependency limitations remain visible', async () => {
  const html = await fs.readFile(path.join(dist, 'index.html'), 'utf8');
  assert.ok(html.includes(config.releaseUrl));
  assert.ok(html.includes('源码与安装包已公开。'));
  assert.ok(html.includes('无需邀请或登录 GitHub 即可下载'));
  assert.ok(html.includes('GitHub 公开仓库'));
  for (const term of ['Windows 安装包已含分析引擎', 'FFmpeg', '已内置模型', '后续启动跳过准备页', '正式发布者签名／Apple 公证', '内置维护者自训的 RallyBall S1617']) assert.ok(html.includes(term), term);
  assert.equal(html.includes('需自行安装 Python'), false);
  assert.ok(config.releaseUrl.endsWith(`/v${config.version}`));
  assert.equal(/<script|<iframe|<form/i.test(html), false);
});
test('public guides consistently describe the current installer and no retired download links', async () => {
  for (const filename of htmlFiles) {
    const html = await fs.readFile(filename, 'utf8');
    for (const [, tag] of html.matchAll(/github\.com\/sundy-li\/rallycut\/releases\/tag\/([^"<\s]+)/g)) {
      assert.equal(tag, `v${config.version}`, filename);
    }
    assert.equal(/尚未重新发布安装包|需自行安装 Python 3\.10/.test(html), false, filename);
    assert.equal(/下载需要 GitHub 仓库权限|不支持匿名下载|GitHub 私有仓库|接受维护者邀请|邀请你的维护者|仓库内文档，需要 GitHub 仓库权限/.test(html), false, filename);
  }
});
test('site has no private runtime artifacts, local source paths or unresolved markdown links', async () => {
  for (const filename of htmlFiles) {
    const html = await fs.readFile(filename, 'utf8');
    assert.equal(/\/Users\/|github_pat_|ghp_[A-Za-z0-9]+|<script/i.test(html), false, filename);
    assert.equal(/href="(?!https?:)[^"]+\.md"/.test(html), false, filename);
    assert.ok(html.includes('name="viewport"'));
    if (isEnglish(filename)) {
      assert.ok(html.includes('<html lang="en">'), filename);
      assert.equal(/跳转到正文|下载种子版|使用指南<|种子测试版/.test(html), false, filename);
    } else {
      assert.ok(html.includes('<html lang="zh-CN">'), filename);
      if (!filename.endsWith('404.html')) assert.equal(/SEED PREVIEW|Inside the app|Get the seed preview|Skip to content|GUIDE|Page not found|Your browser does not support/.test(html), false, filename);
    }
  }
});
test('CSP restricts the static site and excludes inline scripts', async () => {
  const headers = await fs.readFile(path.join(dist, '_headers'), 'utf8');
  assert.ok(headers.includes("default-src 'none'"));
  assert.ok(headers.includes("style-src 'self'"));
  assert.ok(headers.includes("media-src 'self'"));
  assert.ok(headers.includes("frame-ancestors 'none'"));
  assert.equal(headers.includes('unsafe-inline'), false);
});
test('real demo is accessible, opt-in to load, and within static-host file limits', async () => {
  const html = await fs.readFile(path.join(dist, 'index.html'), 'utf8');
  assert.ok(/<video\b[^>]*\bcontrols playsinline preload="none"/.test(html));
  assert.ok(html.includes('src="/media/rallycut-demo.mp4"'));
  assert.ok(html.includes('poster="/media/rallycut-poster.jpg"'));
  assert.ok(html.includes('id="demo-caption"'));
  assert.equal(/\bautoplay\b/.test(html), false);
  assert.ok((await fs.stat(path.join(dist, 'media/rallycut-demo.mp4'))).size < 20 * 1024 * 1024);
  const preview = await fs.readFile(path.join(dist, 'media/rallycut-preview.gif'));
  assert.ok(preview.length < 4 * 1024 * 1024);
  assert.ok(gifDurationMs(preview) >= 10_000, 'export preview GIF must show at least 10 seconds');
});
test('README stays concise and its demo and release links exist', async () => {
  const readme = await fs.readFile(new URL('../../README.md', import.meta.url), 'utf8');
  assert.ok(contentLines(readme) <= 50);
  assert.ok(readme.includes(config.releaseUrl));
  assert.ok(readme.includes('源码和安装包已公开'));
  assert.equal(/私有种子测试|GitHub 下载需要仓库权限/.test(readme), false);
  assert.ok(readme.includes('site/public/media/rallycut-preview.gif'));
  assert.ok(readme.includes('site/public/media/rallycut-workbench-preview.gif'));
  assert.ok(readme.includes('#workbench'));
  assert.equal(/tt[\s_-]*cut|huji/i.test(readme), false);
  assert.ok(readme.indexOf('rallycut-workbench-preview.gif') < readme.indexOf('rallycut-preview.gif'));
  assert.ok(/<details>\s*<summary>补充演示：[\s\S]*rallycut-preview\.gif[\s\S]*<\/details>/.test(readme));
});
test('workbench is the primary hero video and exported highlights are a later secondary demo', async () => {
  const html = await fs.readFile(path.join(dist, 'index.html'), 'utf8');
  const hero = html.match(/<section class="hero"[\s\S]*?<\/section>/)?.[0] || '';
  assert.ok(hero.includes('id="workbench-video"'));
  assert.ok(hero.includes('primary-demo'));
  assert.equal(hero.includes('id="export-demo-video"'), false);
  assert.ok(html.indexOf('id="workbench-video"') < html.indexOf('id="export-demo-video"'));
  assert.ok(/<section class="export-showcase"[\s\S]*secondary-demo[\s\S]*id="export-demo-video"/.test(html));
  for (const label of ['先看主界面', '补充演示', '人工回合覆盖分析回合']) assert.ok(html.includes(label), label);
});
test('trimmed workbench recording replaces the screenshot without replacing the export demo', async () => {
  const html = await fs.readFile(path.join(dist, 'index.html'), 'utf8');
  for (const term of ['id="workbench"', 'id="demo"', 'id="workbench-video"', 'id="export-demo-video"', 'src="/media/rallycut-workbench.mp4"', 'poster="/media/rallycut-workbench-poster.webp"', '只播回合', '无音轨', '回合列表', '回合时间轴', '复核与导出']) assert.ok(html.includes(term), term);
  assert.equal(html.includes('rallycut-workbench.webp'), false);
  assert.equal((html.match(/<video /g) || []).length, 2);
  assert.equal((html.match(/controls playsinline preload="none"/g) || []).length, 2);
  assert.ok((await fs.stat(path.join(dist, 'media/rallycut-workbench.mp4'))).size < 20 * 1024 * 1024);
  assert.ok((await fs.stat(path.join(dist, 'media/rallycut-workbench-preview.gif'))).size < 4 * 1024 * 1024);
  const poster = await fs.readFile(path.join(dist, 'media/rallycut-workbench-poster.webp'));
  assert.equal(poster.toString('ascii', 0, 4), 'RIFF');
  assert.equal(poster.toString('ascii', 8, 12), 'WEBP');
});
test('every page links to its counterpart in the other language', async () => {
  for (const filename of htmlFiles) {
    const relative = path.relative(dist, filename).split(path.sep).join('/');
    if (relative === '404.html') continue;
    const html = await fs.readFile(filename, 'utf8');
    const switcher = html.match(/<a class="nav-link lang-switch" href="([^"]+)"/);
    assert.ok(switcher, `${relative}: missing language switch`);
    const counterpart = isEnglish(filename) ? `/${relative.slice(3)}` : `/en/${relative}`;
    assert.equal(switcher[1], counterpart.replace(/index\.html$/, ''), relative);
    assert.ok(html.includes('hreflang="en"') && html.includes('hreflang="zh-CN"'), relative);
  }
});
test('English landing keeps the same downloads, limits and demo order', async () => {
  const html = await fs.readFile(path.join(dist, 'en/index.html'), 'utf8');
  assert.ok(html.includes(config.releaseUrl));
  assert.ok(html.includes(`v${config.version}`));
  for (const term of ['Source code and installers are public.', 'without an invitation or GitHub sign-in', 'already includes the analysis engine, model and FFmpeg', 'model built in', 'skip the setup page', 'notarized by Apple', "bundle the maintainer's self-trained RallyBall S1617", 'interface is currently in Chinese']) assert.ok(html.includes(term), term);
  assert.equal(/<script|<iframe|<form/i.test(html), false);
  assert.ok(html.indexOf('id="workbench-video"') < html.indexOf('id="export-demo-video"'));
  const hero = html.match(/<section class="hero"[\s\S]*?<\/section>/)?.[0] || '';
  assert.ok(hero.includes('id="workbench-video"'));
  assert.equal((html.match(/controls playsinline preload="none"/g) || []).length, 2);
});
test('English README mirrors the Chinese README demo order and links', async () => {
  const readme = await fs.readFile(new URL('../../README.en.md', import.meta.url), 'utf8');
  const zh = await fs.readFile(new URL('../../README.md', import.meta.url), 'utf8');
  assert.ok(zh.includes('[English](README.en.md)'));
  assert.ok(readme.includes('[中文](README.md)'));
  assert.ok(contentLines(readme) <= 50);
  assert.ok(readme.includes(config.releaseUrl));
  assert.ok(readme.indexOf('rallycut-workbench-preview.gif') < readme.indexOf('rallycut-preview.gif'));
  assert.ok(/<details>\s*<summary>More:[\s\S]*rallycut-preview\.gif[\s\S]*<\/details>/.test(readme));
  for (const doc of ['getting-started', 'faq', 'releases']) assert.ok(readme.includes(`docs/${doc}.en.md`), doc);
});
test('all pages, including 404, have the same ordered global navigation per language', async () => {
  for (const filename of htmlFiles) {
    const html = await fs.readFile(filename, 'utf8');
    const header = html.match(/<header class="site-header">[\s\S]*?<\/header>/)?.[0] || '';
    const home = isEnglish(filename) ? '/en/' : '/';
    const links = [...header.matchAll(/<a class="nav-link[^"<>]*" href="([^"]+)"/g)].map(m => m[1]);
    assert.deepEqual(links.slice(0, -1), [`${home}#how-it-works`, `${home}#agent`, `${home}guide/`, `${home}#download`, config.repository], filename);
    assert.match(header, /class="nav-link lang-switch"/);
    assert.ok(header.includes(`v${config.version}`), filename);
    const link = header.match(/<a class="nav-link nav-github" href="([^"]+)" target="_blank" rel="noopener noreferrer" aria-label="[^"]+">/);
    assert.ok(link, `${filename}: missing GitHub link`);
    assert.equal(link[1], config.repository, filename);
  }
});
