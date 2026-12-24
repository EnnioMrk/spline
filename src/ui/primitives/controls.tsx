import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { AnimatePresence, motion } from 'framer-motion';
import { Icons } from '../icons';
import { EASING, MOTIONS, SPRINGS } from '../motion';
import { getPortalTarget } from '../portal';

export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className={`sp-toggle ${checked ? 'is-on' : ''}`}
      onClick={() => onChange(!checked)}
    >
      <motion.span className="sp-toggle-thumb" layout transition={SPRINGS.softSelect} />
    </button>
  );
}

export interface InputProps extends React.InputHTMLAttributes<HTMLInputElement> {
  icon?: ReactNode;
  clearable?: boolean;
  onClear?: () => void;
  error?: string;
}

export function Input({ icon, clearable, onClear, error, className = '', value, ...rest }: InputProps) {
  return (
    <div className={`sp-input-wrap ${error ? 'has-error' : ''} ${className}`}>
      {icon && <span className="sp-input-icon">{icon}</span>}
      <input className="sp-input" value={value} {...rest} />
      {clearable && value ? (
        <motion.button type="button" className="sp-input-clear" aria-label="Clear" onClick={onClear} initial={{ opacity: 0, scale: 0.85 }} animate={{ opacity: 1, scale: 1 }} transition={{ duration: MOTIONS.searchClear.duration / 1000 }}>
          <Icons.close size={15} />
        </motion.button>
      ) : null}
      {error && <div className="sp-input-error">{error}</div>}
    </div>
  );
}

export function TextArea({ error, className = '', ...rest }: React.TextareaHTMLAttributes<HTMLTextAreaElement> & { error?: string }) {
  return (
    <div className={`sp-input-wrap sp-textarea-wrap ${error ? 'has-error' : ''} ${className}`}>
      <textarea className="sp-input sp-textarea" {...rest} />
      {error && <div className="sp-input-error">{error}</div>}
    </div>
  );
}

export function Slider({
  value, min = 0, max = 1, step = 0.01, onChange, label, format, className = '', disabled
}: {
  value: number; min?: number; max?: number; step?: number; onChange: (v: number) => void; label: string; format?: (v: number) => string; className?: string; disabled?: boolean;
}) {
  const ref = useRef<HTMLDivElement | null>(null);
  const pct = Math.max(0, Math.min(1, (value - min) / (max - min || 1)));
  const update = (clientX: number) => {
    const el = ref.current;
    if (!el || disabled) return;
    const rect = el.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    const raw = min + ratio * (max - min);
    const rounded = Math.round(raw / step) * step;
    onChange(Math.max(min, Math.min(max, Number(rounded.toFixed(4)))));
  };
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') { e.preventDefault(); onChange(Math.min(max, value + step)); }
    if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') { e.preventDefault(); onChange(Math.max(min, value - step)); }
  };
  return (
    <div
      ref={ref}
      className={`sp-slider ${disabled ? 'is-disabled' : ''} ${className}`}
      role="slider"
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      aria-valuetext={format ? format(value) : String(value)}
      tabIndex={disabled ? -1 : 0}
      onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); update(e.clientX); }}
      onPointerMove={(e) => { if (e.buttons) update(e.clientX); }}
      onKeyDown={onKey}
    >
      <div className="sp-slider-track">
        <div className="sp-slider-fill" style={{ width: `${pct * 100}%` }} />
        <div className="sp-slider-thumb" style={{ left: `${pct * 100}%` }} />
      </div>
    </div>
  );
}

export interface SegmentedOption<T extends string> {
  value: T;
  label: ReactNode;
  icon?: ReactNode;
}

export function SegmentedControl<T extends string>({ options, value, onChange, label, className = '' }: { options: SegmentedOption<T>[]; value: T; onChange: (v: T) => void; label: string; className?: string }) {
  const id = useId();
  return (
    <div className={`sp-segmented ${className}`} role="tablist" aria-label={label}>
      {options.map((opt) => {
        const active = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            role="tab"
            aria-selected={active}
            className={`sp-segmented-item ${active ? 'is-active' : ''}`}
            onClick={() => onChange(opt.value)}
          >
            {active && <motion.span layoutId={`seg-${id}`} className="sp-segmented-pill" transition={SPRINGS.segmented} />}
            <span className="sp-segmented-label">{opt.icon}{opt.label}</span>
          </button>
        );
      })}
    </div>
  );
}

export interface PillTabOption {
  id: string;
  label: string;
  count?: number;
  icon?: ReactNode;
}

export function PillTabs({ tabs, active, onChange, className = '', label = 'Tabs' }: { tabs: PillTabOption[]; active: string; onChange: (id: string) => void; className?: string; label?: string }) {
  const id = useId();
  return (
    <div className={`sp-pill-tabs ${className}`} role="tablist" aria-label={label}>
      {tabs.map((tab) => {
        const isActive = tab.id === active;
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={isActive}
            className={`sp-pill-tab ${isActive ? 'is-active' : ''}`}
            onClick={() => onChange(tab.id)}
          >
            {isActive && <motion.span layoutId={`pill-${id}`} className="sp-pill-tab-bg" transition={SPRINGS.pillTabs} />}
            <span className="sp-pill-tab-label">
              {tab.icon}
              <span>{tab.label}</span>
              {typeof tab.count === 'number' && <span className="sp-pill-tab-count">{tab.count}</span>}
            </span>
          </button>
        );
      })}
    </div>
  );
}

export interface SelectOption {
  value: string;
  label: string;
}

export function Select({ options, value, onChange, label, className = '', width = 190 }: { options: SelectOption[]; value: string; onChange: (v: string) => void; label: string; className?: string; width?: number }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState({ x: 0, y: 0, width });
  const ref = useRef<HTMLButtonElement | null>(null);
  const current = options.find((o) => o.value === value) || options[0];
  const toggle = () => {
    if (!ref.current) return;
    const r = ref.current.getBoundingClientRect();
    setPos({ x: r.left, y: r.bottom + 4, width: Math.max(width, r.width) });
    setOpen((o) => !o);
  };
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      const path = typeof e.composedPath === 'function' ? e.composedPath() : [];
      if (ref.current && (path.includes(ref.current) || ref.current.contains(e.target as Node))) return;
      const target = (path[0] ?? e.target) as HTMLElement | null;
      if (target?.closest?.('.sp-select-menu')) return;
      setOpen(false);
    };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    document.addEventListener('mousedown', close);
    document.addEventListener('keydown', key);
    return () => { document.removeEventListener('mousedown', close); document.removeEventListener('keydown', key); };
  }, [open]);
  return (
    <div className={`sp-select ${className}`}>
      <button ref={ref} type="button" className="sp-select-trigger" aria-label={label} aria-haspopup="listbox" aria-expanded={open} onClick={toggle}>
        <span>{current?.label}</span>
        <Icons.down size={14} />
      </button>
      {createPortal(
        <AnimatePresence>
          {open && (
            <motion.div
              className="sp-select-menu sp-menu-surface"
              role="listbox"
              style={{ position: 'fixed', left: pos.x, top: pos.y, width: pos.width, zIndex: 2147483600 }}
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: 4 }}
              transition={{ duration: MOTIONS.selectPopover.duration / 1000, ease: EASING.calm }}
            >
              {options.map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  role="option"
                  aria-selected={opt.value === value}
                  className={`sp-menu-row ${opt.value === value ? 'is-selected' : ''}`}
                  onClick={() => { onChange(opt.value); setOpen(false); }}
                >
                  <span>{opt.label}</span>
                  {opt.value === value && <Icons.check size={14} />}
                </button>
              ))}
            </motion.div>
          )}
        </AnimatePresence>,
        getPortalTarget()
      )}
    </div>
  );
}
