import React, {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
} from 'react';
import type { CpuiTheme } from '../../theme/cpuiTheme';
import {
  createTranslator,
  type Locale,
  type TranslateFn,
} from '../../i18n';

export interface ToastItem {
  id: string;
  message: string;
  tone?: 'neutral' | 'success' | 'danger';
}

interface CpuiContextValue {
  theme: CpuiTheme;
  locale: Locale;
  t: TranslateFn;
  toasts: ToastItem[];
  pushToast: (message: string, tone?: ToastItem['tone']) => void;
  dismissToast: (id: string) => void;
}

const CpuiContext = createContext<CpuiContextValue | null>(null);

export const CpuiProvider: React.FC<{
  theme: CpuiTheme;
  locale: Locale;
  children: React.ReactNode;
}> = ({ theme, locale, children }) => {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const t = useMemo(() => createTranslator(locale), [locale]);

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((toast) => toast.id !== id));
  }, []);

  const pushToast = useCallback(
    (message: string, tone: ToastItem['tone'] = 'neutral') => {
      const id = `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      setToasts((prev) => [...prev.slice(-2), { id, message, tone }]);
      window.setTimeout(() => {
        setToasts((prev) => prev.filter((toast) => toast.id !== id));
      }, 2400);
    },
    []
  );

  const value = useMemo(
    () => ({ theme, locale, t, toasts, pushToast, dismissToast }),
    [theme, locale, t, toasts, pushToast, dismissToast]
  );

  return <CpuiContext.Provider value={value}>{children}</CpuiContext.Provider>;
};

export function useCpui(): CpuiContextValue {
  const ctx = useContext(CpuiContext);
  if (!ctx) {
    throw new Error('useCpui must be used within CpuiProvider');
  }
  return ctx;
}
