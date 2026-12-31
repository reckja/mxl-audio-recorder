import { createRoot } from 'react-dom/client';
import App from './App';
import './audio-theme.css';
import './styles.css';
import { startDomTranslate } from './i18nDom';
createRoot(document.getElementById('root')!).render(<App />);
startDomTranslate();
