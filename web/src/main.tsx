import { createRoot } from 'react-dom/client';
import App from './App';
import './audio-theme.css';
import './styles.css';
import { startDomTranslate } from './i18nDom';
import { detectLive } from './backend/live';
// Live-Modus, wenn unter demselben Origin ein Backend antwortet (SPECIFICATION.md 13.2), sonst Demo-Modus wie bisher
detectLive().finally(() => {
  createRoot(document.getElementById('root')!).render(<App />);
  startDomTranslate();
});
