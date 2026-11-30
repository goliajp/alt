import { Component } from 'react';
import type { ErrorInfo, ReactNode } from 'react';

type Props = { title: string; body: string; retry: string; children: ReactNode; resetKey?: string };
type State = { failed: boolean; resetKey?: string };

/**
 * What a part of the page shows when drawing it threw: that it did, and a way
 * to draw it again. The parts beside it are drawn as before. Another page, told
 * by `resetKey`, starts whole.
 */
export class Boundary extends Component<Props, State> {
  state: State = { failed: false, resetKey: this.props.resetKey };
  static getDerivedStateFromError(): Partial<State> { return { failed: true }; }
  static getDerivedStateFromProps(props: Props, state: State): Partial<State> | null {
    return props.resetKey !== state.resetKey ? { failed: false, resetKey: props.resetKey } : null;
  }
  componentDidCatch(error: unknown, info: ErrorInfo) { console.error(error, info.componentStack); }
  render() {
    if (!this.state.failed) return this.props.children;
    return <div className="empty" role="alert" data-state="broken">
      <h3>{this.props.title}</h3><p>{this.props.body}</p>
      <div className="acts"><button type="button" className="button button-secondary button-small" onClick={() => this.setState({ failed: false })}>{this.props.retry}</button></div>
    </div>;
  }
}
