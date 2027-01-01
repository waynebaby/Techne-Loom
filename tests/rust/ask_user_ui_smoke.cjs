// Manual browser smoke; requires Node.js, Playwright, and Chromium.
const assert = require('node:assert/strict');
const http = require('node:http');
const path = require('node:path');
const { chromium } = require('playwright');

const appSource = require('node:fs').readFileSync(path.join(__dirname, '../../src/rust/script-engine/src/bin/loom/ask/app.js'), 'utf8');
const pixel = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l40AAAAASUVORK5CYII=',
  'base64'
);
const codeFence = String.fromCharCode(96).repeat(3);
const question = (id, extra = {}) => ({
  id, type: 'text', required: true, prompt: 'Choose **one** option',
  context: '## Background\nA *formatted* note.\n\n- First item\n- Second item\n\n' +
    codeFence + 'text\nsafe code\n' + codeFence +
    '\n\n<script>alert(1)</script>\n\n[reference](https://example.test/guide) and [unsafe](javascript:alert)',
  intent: '> Explain why this is needed.',
  helpText: '- Check the **current** value',
  ...extra
});
const ask = questions => ({
  askId: 'ui-smoke', generation: 1, attachments: [],
  contract: { version: 1, questionGroups: [{ id: 'g', title: 'Rich question', questions }] }
});
const fixture = data => JSON.stringify(data).replaceAll('<', '\\u003c').replaceAll('>', '\\u003e').replaceAll('&', '\\u0026');
const csp = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: file: http: https:; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

async function run() {
  const browser = await chromium.launch({
    headless: true,
    executablePath: process.env.CHROMIUM_PATH || '/usr/bin/chromium',
    args: ['--no-sandbox']
  });
  let server;
  try {
    const embeddedImage = 'data:image/png;base64,' + pixel.toString('base64');
    const rich = question('rich', {
      mermaidContent: 'flowchart TD\nA[Start] --> B{Ready?}\nB -->|Yes| C((Done))',
      svgContent: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 40"><rect x="2" y="2" width="116" height="36" rx="6" fill="#e8eef7"/><text x="8" y="24" fill="#111">Safe SVG</text></svg>',
      imageUrl: embeddedImage,
      imageAlt: 'Embedded reference'
    });
    const invalid = question('invalid', {
      context: '  ', intent: '', helpText: ' ',
      mermaidContent: 'flowchart TD\nA --> B invalid syntax',
      svgContent: '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>',
      imageUrl: 'javascript:alert(1)', imageAlt: 'Should not display'
    });
    const fileUrl = 'file:///tmp/ask-user-rust-ui-missing.png';
    const offlineAsk = ask([
      rich,
      invalid,
      question('local-file', { context: 'Local file reference.', intent: 'Check local URL support.', imageUrl: fileUrl }),
      question('remote-offline', { context: 'Remote image stays hidden offline.', intent: 'Check offline policy.', imageUrl: 'https://example.test/offline.png' })
    ]);
    const imageSpy = '<script>window.__askImageUrls=[];new MutationObserver(records=>{for(const record of records)for(const node of record.addedNodes)if(node.nodeType===1){if(node.tagName==="IMG")window.__askImageUrls.push(node.getAttribute("src"));for(const image of node.querySelectorAll("img"))window.__askImageUrls.push(image.getAttribute("src"))}}).observe(document,{childList:true,subtree:true});</script>';
    const offlineHtml = '<!doctype html><meta charset="utf-8">' +
      '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'; img-src data: file:; connect-src \'none\'; base-uri \'none\'; form-action \'none\'">' +
      '<p id="status"></p><form id="ask" hidden></form>' +
      '<script type="application/json" id="ask-user-bootstrap">' + fixture(offlineAsk) + '</script>' +
      imageSpy + '<script>window.AskUserAnswerValidator = { validate() {} };</script><script>' + await appSource + '</script>';
    const page = await browser.newPage();
    await page.setContent(offlineHtml);
    await page.waitForFunction(() => document.querySelector('#ask section'));
    assert.equal(await page.locator('#ask section').count(), 4);
    assert.equal(await page.locator('#ask h3 strong').first().textContent(), 'one');
    assert.equal(await page.locator('.rich-context h2').textContent(), 'Background');
    assert.equal(await page.locator('.rich-context ul li').count(), 2);
    assert.equal(await page.locator('.rich-context pre code').textContent(), 'safe code');
    assert.equal(await page.locator('.rich-context a').count(), 1);
    assert.match(await page.locator('.rich-context').first().innerText(), /<script>alert\(1\)<\/script>/);
    assert.equal(await page.locator('#ask section script').count(), 0);
    assert.equal(await page.locator('.ask-mermaid svg text').count(), 4);
    assert.equal(await page.locator('.ask-mermaid svg line').count(), 2);
    assert.equal(await page.locator('.ask-svg svg rect').count(), 1);
    assert.equal(await page.locator('.ask-svg svg text').textContent(), 'Safe SVG');
    await page.waitForFunction(() => {
      const image = document.querySelector('.ask-image img');
      return image && image.complete && image.naturalWidth > 0;
    });
    assert.equal(await page.locator('.ask-image img').getAttribute('alt'), 'Embedded reference');
    assert.equal(await page.locator('.ask-image img').getAttribute('referrerpolicy'), 'no-referrer');
    const invalidSection = page.locator('#ask section').nth(1);
    assert.equal(await invalidSection.locator('.rich-text').count(), 0);
    assert.equal(await invalidSection.locator('.ask-visual').count(), 0);
    assert.equal(await invalidSection.locator('textarea').count(), 1);
    await page.waitForFunction(url => window.__askImageUrls.includes(url), fileUrl);
    assert.equal(await page.locator('#ask section').nth(2).locator('.ask-image').count(), 0);
    assert.equal(await page.locator('#ask section').nth(3).locator('.ask-image').count(), 0);
    await page.close();

    const onlineAsk = ask([question('online', {
      context: '## Connected image', intent: 'Review this image.', helpText: '',
      imageUrl: 'https://example.test/reference.png', imageAlt: 'Remote reference'
    })]);
    const body = await appSource;
    server = http.createServer(async (request, response) => {
      response.setHeader('Cache-Control', 'no-store');
      response.setHeader('X-Content-Type-Options', 'nosniff');
      response.setHeader('Referrer-Policy', 'strict-origin');
      response.setHeader('Content-Security-Policy', csp);
      if (request.url === '/') {
        response.setHeader('Content-Type', 'text/html; charset=utf-8');
        response.end('<!doctype html><p id="status"></p><form id="ask" hidden></form><script src="/answer-validator.js" defer></script><script src="/app.js" defer></script>');
      } else if (request.url === '/app.js') {
        response.setHeader('Content-Type', 'text/javascript; charset=utf-8');
        response.end(body);
      } else if (request.url === '/answer-validator.js') {
        response.setHeader('Content-Type', 'text/javascript; charset=utf-8');
        response.end('window.AskUserAnswerValidator = { validate() {} };');
      } else if (request.url === '/api/session') {
        response.setHeader('Content-Type', 'application/json');
        response.end('{"token":"smoke"}');
      } else if (request.url === '/api/ask') {
        response.setHeader('Content-Type', 'application/json');
        response.end(JSON.stringify(onlineAsk));
      } else {
        response.statusCode = 404;
        response.end();
      }
    });
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    const port = server.address().port;
    const onlinePage = await browser.newPage();
    let remoteHeaders;
    await onlinePage.route('https://example.test/reference.png', async route => {
      remoteHeaders = route.request().headers();
      await route.fulfill({ status: 200, contentType: 'image/png', body: pixel });
    });
    await onlinePage.goto('http://127.0.0.1:' + port + '/#pair=smoke');
    await onlinePage.waitForFunction(() => {
      const image = document.querySelector('.ask-image img');
      return image && image.complete && image.naturalWidth > 0;
    });
    assert.equal(await onlinePage.locator('.ask-image img').getAttribute('alt'), 'Remote reference');
    assert.equal(remoteHeaders.referer, undefined);
    await onlinePage.close();
    console.log('Rust Ask UI smoke passed: Markdown, Mermaid, SVG, local/remote image URLs and invalid-block omission.');
  } finally {
    if (server?.listening) await new Promise(resolve => server.close(resolve));
    await browser.close();
  }
}

run().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
