// Stichprobe: Englisch-Modus darf in Hauptoberfläche, Menü und Dialogen kein deutsches Wort mehr zeigen.
// Demodaten (Namen von Spuren, Gruppen, Takes, Markern) sind ausgenommen.
const DEMO = ['Moderation', 'Gast 1', 'Gast 2', 'Kick', 'Snare', 'HiHat', 'Tom 1', 'Tom 2', 'Overhead', 'Keys', 'Gitarre', 'Sprache', 'Drums', 'Band', 'Publikum', 'Playback', 'Publikum Stereo', 'Publikum Surround', 'Raum Atmos', 'Atmos Bed', 'Front LCR', 'Playback Stem', 'Playback Stereo',
  'Soundcheck', 'Song 1 – Intro und Strophe', 'Ansage und Applaus', 'Applaus', 'Wiederholung, Einsatz verpasst', 'Take 3 · schlecht', 'Take 3 · bad', 'Intro und Strophe', 'Take 3 schlecht'];
const WORDS = /[äöüÄÖÜß]|\b(der|die|das|den|dem|und|nicht|ist|mit|für|auf|oder|wird|werden|kein|keine|einen|eine|einem|zum|zur|vom|aus|bei|nur|noch|alle|alles|Spur|Spuren|Aufnahme|Löschen|Datei|Auswahl|Bereich|gesperrt|Taste|Kanal|Kanäle|Zeit|Mithören|Schließen|Abbrechen|Fehler|jetzt|wieder|neue|neuer|gewählt|setzen|schalten|ändern|Ändern|Klicken|Klick|Einfügen|Kopieren|Ausschneiden|Rückgängig|Wiederherstellen|Marker setzen|Gruppe erstellen|Spalten|Lizenz|berechnet|Oberfläche|Beim|Im|Zeitbereich|Hinweis|Ziehen|ziehen|statt|sonst|erst|Aus|An)\b/;
const harvest = (p) => p.evaluate(() => {
  const out = new Set();
  const skip = (e) => e.closest('script,style,textarea,pre,[data-notr],.tname,.gname,.chip,.tl1 b,.aclip-title,.mflag,[data-take-name],.take-groups,.tl2');
  const tw = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); let n;
  while ((n = tw.nextNode())) { const t = n.textContent.trim(); if (t && n.parentElement && !skip(n.parentElement)) out.add('T| ' + t); }
  for (const e of document.querySelectorAll('[title],[aria-label],[placeholder]')) { if (skip(e)) continue; for (const a of ['title', 'aria-label', 'placeholder']) { const v = e.getAttribute(a); if (v) out.add(a[0].toUpperCase() + '| ' + v); } }
  for (const o of document.querySelectorAll('option')) if (!skip(o)) out.add('O| ' + o.textContent.trim());
  return [...out];
});
const clean = (s) => DEMO.reduce((a, d) => a.split(d).join(' '), s);
async function collect(p, h, all, state) {
  for (const it of await harvest(p)) { const txt = clean(it.slice(3)); if (WORDS.test(txt)) { if (!all.has(it)) all.set(it, new Set()); all.get(it).add(state); } }
}
module.exports = { harvest, collect, WORDS, DEMO };
