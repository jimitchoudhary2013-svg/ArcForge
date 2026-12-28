import { Component } from "react";
import type { ReactNode } from "react";
import { primaryButton } from "./Dialog";

interface CrashState {
  problem: string | null;
}

/**
 * Without this, one mistake while drawing a page would leave an empty window.
 * The backend carries on regardless: a running game is still being counted.
 */
export class Crash extends Component<{ children: ReactNode }, CrashState> {
  state: CrashState = { problem: null };

  static getDerivedStateFromError(error: unknown): CrashState {
    return { problem: error instanceof Error ? error.message : String(error) };
  }

  render() {
    if (this.state.problem === null) return this.props.children;
    return (
      <main className="flex h-full items-center bg-surface-0 px-10">
        <div className="max-w-lg">
          <h1 className="title text-3xl text-ink-1">This page stopped working</h1>
          <p className="mt-3 text-[15px] leading-relaxed text-ink-2">
            Your games and playtime are safe. If you are playing, ARCFORGE is still counting.
          </p>
          <button
            type="button"
            onClick={() => window.location.reload()}
            className={`${primaryButton} mt-6`}
          >
            Go back to the library
          </button>
          <p className="mt-8 select-text text-xs text-ink-3">
            If you report this, include: {this.state.problem}
          </p>
        </div>
      </main>
    );
  }
}
