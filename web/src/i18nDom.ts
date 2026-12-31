import { getLang, tx } from './i18n';

/**
 * Englische Oberfläche für Texte, die nicht über t() laufen: Textknoten und Attribute (title, aria-label, placeholder) werden
 * beim Aufbau und bei jeder Änderung übersetzt. Nutzer- und Demodaten (Namen) sind per data-notr / bekannter Klasse ausgenommen.
 * Im Deutschen ist das ein No-op (die Oberfläche baut beim Sprachwechsel komplett neu auf).
 */
const SKIP = 'script,style,textarea,pre,[data-notr],.tname,.gname,.chip,.tl1 b,.aclip-title,.mflag,.mt,.mname,.tnote,.take-name,.gnm,.tl2,[data-take-name]';
const seen = new WeakMap<Node, string>();
const ATTRS = ['title', 'aria-label', 'placeholder'];

function doText(n: Text) {
  const v = n.nodeValue ?? ''; if (!v.trim()) return;
  if (seen.get(n) === v) return;
  const p = n.parentElement; if (!p || p.closest(SKIP)) return;
  const o = tx(v); if (o !== v) { n.nodeValue = o; seen.set(n, o); }
}
function doAttr(e: Element, a: string) {
  const v = e.getAttribute(a); if (!v) return;
  if (e.closest('[data-notr]')) return;
  const o = tx(v); if (o !== v) e.setAttribute(a, o);
}
function walk(root: Node) {
  if (root.nodeType === 3) { doText(root as Text); return; }
  if (root.nodeType !== 1) return;
  const el = root as Element;
  if (el.matches?.('script,style')) return;
  const tw = document.createTreeWalker(el, NodeFilter.SHOW_TEXT); let n: Node | null;
  while ((n = tw.nextNode())) doText(n as Text);
  for (const e of [el, ...Array.from(el.querySelectorAll('[title],[aria-label],[placeholder]'))]) for (const a of ATTRS) doAttr(e, a);
}
let obs: MutationObserver | null = null;
export function startDomTranslate() {
  if (obs || typeof document === 'undefined') return;
  walk(document.body);
  obs = new MutationObserver((recs) => {
    if (getLang() !== 'en') return;
    for (const r of recs) {
      if (r.type === 'characterData') doText(r.target as Text);
      else if (r.type === 'attributes') doAttr(r.target as Element, r.attributeName!);
      else r.addedNodes.forEach((n) => walk(n));
    }
  });
  obs.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRS });
}
export function refreshDomTranslate() { if (getLang() === 'en') walk(document.body); }
