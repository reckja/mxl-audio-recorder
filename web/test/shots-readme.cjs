// Erzeugt die README-Screenshots (1600x900, dunkel, Demozustand) in web/screenshots
const { chromium } = require('playwright');
const path = require('path');
const OUT = path.resolve(__dirname, '..', 'screenshots') + '/';
const URL = 'file://' + path.resolve(__dirname, '..', 'dist', 'index.html');
(async () => {
  const b = await chromium.launch();
  const fresh = async () => { const p = await (await b.newContext({ viewport: { width: 1600, height: 900 } })).newPage(); await p.goto(URL); await p.waitForTimeout(700); return p; };
  const menu = (p) => p.locator('.iconbtn[aria-haspopup=menu]').click();
  let p = await fresh();
  await p.locator('[data-slot=timeline-clip][data-label="Kick Take 2"]').first().click({ position: { x: 30, y: 30 }, force: true }); await p.waitForTimeout(200);
  await p.locator('[data-listen=t-kick]').click(); await p.waitForTimeout(200);
  await p.mouse.move(800, 880); await p.screenshot({ path: OUT + 'overview.png' }); await p.close();
  p = await fresh(); await p.locator('button.armall').click(); await p.locator('.tbtn.recbtn').click(); await p.waitForTimeout(1800); await p.locator('.tbtn[title^="Stop"]').click(); await p.waitForTimeout(400);
  await p.screenshot({ path: OUT + 'take-dialog.png' }); await p.close();
  p = await fresh(); await p.locator('button.armall').click(); await p.locator('.tbtn.recbtn').click(); await p.waitForTimeout(500); await p.getByRole('button', { name: 'Show-Mode' }).click(); await p.waitForTimeout(1500);
  await p.screenshot({ path: OUT + 'show-mode.png' }); await p.close();
  p = await fresh(); await p.locator('[data-export-btn]').click(); await p.waitForTimeout(300); await p.locator('[data-export-range=markers]').click(); await p.waitForTimeout(200); await p.screenshot({ path: OUT + 'export.png' }); await p.close();
  p = await fresh(); await menu(p); await p.locator('[data-menu=whep]').selectOption('ok'); await p.mouse.click(700, 520); await p.waitForTimeout(150);
  for (const id of ['t-kick', 't-pub51', 't-mod']) await p.locator(`[data-listen=${id}]`).click();
  await p.locator('[data-listen-status]').click(); await p.waitForTimeout(300); await p.screenshot({ path: OUT + 'monitoring.png' }); await p.close();
  p = await fresh(); await p.locator('button.armall').click(); await menu(p); await p.locator('[data-menu=ring]').click(); await p.waitForTimeout(250); await p.locator('.bigsw').first().click(); await p.waitForTimeout(250);
  await p.screenshot({ path: OUT + 'ring-recording.png' }); await p.close();
  p = await fresh(); await menu(p); await p.locator('[data-menu=shortcuts]').click(); await p.waitForTimeout(300); await p.screenshot({ path: OUT + 'shortcuts.png' }); await p.close();
  await b.close();
})();
