import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(path.join(process.env.TOOLS, 'package.json'));
const puppeteer = (await import(require.resolve('puppeteer'))).default;
const folder = process.argv[2];
const browser = await puppeteer.launch();

for (const name of fs.readdirSync(folder).filter((file) => file.endsWith('.svg')).sort()) {
  const source = path.join(folder, name);
  const page = await browser.newPage();
  await page.setContent(`<body style="margin:0;background:white">${fs.readFileSync(source, 'utf8').replace(/<\?xml[^>]*>|<!DOCTYPE[^>]*>/g, '')}</body>`);
  const size = await page.evaluate(() => {
    const svg = document.querySelector('svg');
    const box = svg.viewBox.baseVal;
    const natural = box && box.width ? [box.width, box.height] : [svg.getBoundingClientRect().width, svg.getBoundingClientRect().height];
    const scale = Math.min(1, 4000 / Math.max(...natural));
    svg.style.maxWidth = 'none';
    svg.setAttribute('width', natural[0] * scale);
    svg.setAttribute('height', natural[1] * scale);
    return natural.map((v) => Math.ceil(v * scale));
  });
  await page.setViewport({ width: Math.max(size[0], 100), height: Math.max(size[1], 100), deviceScaleFactor: 2 });
  await (await page.$('svg')).screenshot({ path: source.replace(/svg$/, 'png') });
  await page.close();
}
await browser.close();
