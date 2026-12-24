import { Component, type ErrorInfo, type ReactNode } from 'react';

interface Props {
  children: ReactNode;
  onFailSafe: (reason: string) => void;
}

interface State {
  crashed: boolean;
}

export class CrashGuard extends Component<Props, State> {
  static crashes = 0;
  state: State = { crashed: false };

  static getDerivedStateFromError(): State {
    return { crashed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    CrashGuard.crashes += 1;
    try {
      console.error('[spline] render error', error.message, info.componentStack);
    } catch {}
    try {
      this.props.onFailSafe(`render-crash-${CrashGuard.crashes}`);
    } catch {}
  }

  render() {
    if (this.state.crashed) return null;
    return this.props.children;
  }
}
