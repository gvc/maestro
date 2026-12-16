import { useEffect, useState } from 'react';

export type Mode = 'dark' | 'light';

const KEY = 'maestro.theme';
const light = () => window.matchMedia('(prefers-color-scheme: light)');

function chosen(): Mode | null {
  const mode = localStorage.getItem(KEY);
  return mode === 'dark' || mode === 'light' ? mode : null;
}

/** The mode of the page: that of the system, until the user switches it. */
export function useTheme(): [Mode, () => void] {
  const [own, setOwn] = useState(chosen);
  const [system, setSystem] = useState<Mode>(() => (light().matches ? 'light' : 'dark'));
  useEffect(() => {
    const query = light();
    const follow = () => setSystem(query.matches ? 'light' : 'dark');
    query.addEventListener('change', follow);
    return () => query.removeEventListener('change', follow);
  }, []);
  const mode = own ?? system;
  useEffect(() => {
    document.documentElement.dataset.theme = mode;
  }, [mode]);
  const toggle = () => {
    const next = mode === 'dark' ? 'light' : 'dark';
    localStorage.setItem(KEY, next);
    setOwn(next);
  };
  return [mode, toggle];
}
