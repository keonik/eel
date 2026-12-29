import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(path.join(process.env.TOOLS, 'package.json'));
const puppeteer = (await import(require.resolve('puppeteer'))).default;
const mermaidBundle = path.join(process.env.TOOLS, 'node_modules/mermaid13/dist/mermaid.min.js');
const jobs = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const browser = await puppeteer.launch({ protocolTimeout: 600000 });
const failures = {};

async function draw(page, job) {
  if (job.svg) {
    await page.setContent(`<body style="margin:0;background:white">${fs.readFileSync(job.svg, 'utf8').replace(/<\?xml[^>]*>|<!DOCTYPE[^>]*>/g, '')}</body>`);
  } else {
    await page.setContent('<body style="margin:0;background:white"><div id="d"></div></body>');
    await page.addScriptTag({ path: mermaidBundle });
    await page.evaluate(async (source) => {
      window.mermaid.initialize({ startOnLoad: false, maxTextSize: 1e9, maxEdges: 1e6 });
      const { svg } = await window.mermaid.render('g', source);
      document.getElementById('d').innerHTML = svg;
    }, fs.readFileSync(job.mermaid, 'utf8'));
  }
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
  await page.setViewport({ width: Math.max(size[0], 100), height: Math.max(size[1], 100), deviceScaleFactor: Number(process.env.SCALE || 1) });
  await (await page.$('svg')).screenshot({ path: job.out });
}

for (const job of jobs) {
  const page = await browser.newPage();
  try {
    await draw(page, job);
  } catch (error) {
    failures[job.id] = String(error.message || error).split('\n')[0].slice(0, 200);
  }
  await page.close();
}
await browser.close();
fs.writeFileSync(process.argv[3], JSON.stringify(failures, null, 1));
