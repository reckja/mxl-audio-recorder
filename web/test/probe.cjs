const { chromium } = require('playwright');
const path = require('path');
const URL_INDEX = 'file://' + path.resolve(__dirname, '..', 'dist', 'index.html');
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1600, height: 900 } });
  await p.goto(URL_INDEX);
  await p.waitForTimeout(500);
  const r = await p.evaluate(() => {
    const v = document.querySelector('[data-slot=timeline-viewport]');
    const cs = getComputedStyle(v);
    return { sh: v.scrollHeight, ch: v.clientHeight, sw: v.scrollWidth, cw: v.clientWidth, ov: cs.overflow, ovy: cs.overflowY, disp: cs.display,
      tsb: !!document.querySelector('[data-slot=timeline-track-scrollbar]'), tsbHidden: document.querySelector('[data-slot=timeline-track-scrollbar]')?.hidden };
  });
  console.log(JSON.stringify(r));
  await p.evaluate(() => { document.querySelector('[data-slot=timeline-viewport]').scrollTop = 400; });
  console.log(await p.evaluate(() => document.querySelector('[data-slot=timeline-viewport]').scrollTop));
  await b.close();
})();
