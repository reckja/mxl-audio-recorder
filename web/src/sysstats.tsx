import { useEffect, useState } from 'react';
import { useApp } from './ctx';
import { t } from './i18n';
import { dataRate } from './store';

/** CPU, RAM und Schreibpuffer: im Prototyp simuliert (ruhige Schwankung, Aufnahme erhöht Last und Puffer) */
export function SysStats() {
  const { state: s } = useApp();
  const [n, setN] = useState(0);
  useEffect(() => { const id = setInterval(() => setN((x) => x + 1), 1000); return () => clearInterval(id); }, []);
  const rec = !!s.recording;
  const load = rec ? dataRate(s, s.recording!.trackIds) / 1e6 : 0;
  const w = (a: number, p: number) => Math.sin(n / p + a);
  const procCpu = Math.max(1, Math.round(4 + w(1, 3) * 1.5 + (s.playing ? 3 : 0) + load * 0.7));
  const sysCpu = Math.max(2, Math.round(17 + w(2, 5) * 4 + procCpu * 0.5));
  const procRam = Math.round(380 + w(3, 9) * 6 + (rec ? n % 120 : 0) * 0.4 + s.clips.length * 0.2);
  const sysRam = (5.8 + w(4, 11) * 0.1 + procRam / 4096).toFixed(1);
  const buf = rec ? Math.min(95, Math.round(2 + Math.abs(w(5, 2)) * 5 + load * 0.4)) : 0;
  return (
    <span className="sysstats" data-sysstats title={`${t('CPU')} ${t('Prozess')} ${procCpu} %, ${t('System')} ${sysCpu} % · ${t('RAM')} ${t('Prozess')} ${procRam} MB, ${t('System')} ${sysRam} / 16 GB · ${t('Schreibpuffer')} ${buf} % (simuliert)`}>
      <span data-stat="cpu">{t('CPU')} <b>{procCpu} %</b> <em>({t('System')} {sysCpu} %)</em></span>
      <span data-stat="ram">{t('RAM')} <b>{procRam} MB</b> <em>({t('System')} {sysRam} GB)</em></span>
      <span data-stat="buf" className={buf > 70 ? 'warnbuf' : ''}>{t('Schreibpuffer')} <b>{buf} %</b><i className="bufbar"><i style={{ width: `${buf}%` }} /></i></span>
    </span>
  );
}
