import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { initMonacoOffline } from '@/lib/monacoSetup';
import './index.css';
import App from './App';

initMonacoOffline();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
