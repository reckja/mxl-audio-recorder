const { chromium } = require('playwright');
const path = require('path');
const URL_INDEX = 'file://' + path.resolve(__dirname, '..', 'dist', 'index.html');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1600, height: 900 } });
  const errs = [];
  p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errs.push(m.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  await p.goto(URL_INDEX); await p.waitForTimeout(800);
  await p.screenshot({ path: require('path').resolve(__dirname, '..', 'screenshots', 's1.png') });
  console.log(errs.join('\n') || 'clean');
  await b.close();
})();
