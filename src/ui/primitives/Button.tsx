import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from 'react';
import { motion } from 'framer-motion';
import { Icons } from '../icons';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'ghost' | 'danger' | 'pill';
  size?: 'sm' | 'md' | 'lg';
  loading?: boolean;
  icon?: ReactNode;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'secondary', size = 'md', loading, icon, children, className = '', disabled, ...rest }, ref
) {
  return (
    <button
      ref={ref}
      className={`sp-btn sp-btn-${variant} sp-btn-${size} ${className}`}
      disabled={disabled || loading}
      {...rest}
    >
      {loading ? <Icons.loader className="sp-spin" size={16} /> : icon}
      {children != null && <span className="sp-btn-label">{children}</span>}
    </button>
  );
});

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  active?: boolean;
  tooltip?: string;
  size?: 'sm' | 'md' | 'lg' | 'xl';
  round?: boolean;
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, active, className = '', children, size = 'md', round, ...rest }, ref
) {
  return (
    <button
      ref={ref}
      aria-label={label}
      title={undefined}
      className={`sp-icon-btn sp-icon-btn-${size} ${round ? 'sp-round' : ''} ${active ? 'is-active' : ''} ${className}`}
      {...rest}
    >
      {children}
    </button>
  );
});
