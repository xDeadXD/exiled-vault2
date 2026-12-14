import { Component, type ErrorInfo, type ReactNode } from "react";

interface ErrorBoundaryProps {
  children: ReactNode;
  compactHud?: boolean;
  onError?: (error: Error, info: ErrorInfo) => void;
}

interface ErrorBoundaryState {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = {
    hasError: false,
    message: "",
  };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return {
      hasError: true,
      message: error?.message || "An unexpected display error occurred.",
    };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error("[ExileVault II] Caught render error:", error, info.componentStack);
    this.props.onError?.(error, info);
  }

  private handleReload = () => {
    this.setState({ hasError: false, message: "" });
  };

  render(): ReactNode {
    if (!this.state.hasError) {
      return this.props.children;
    }

    if (this.props.compactHud) {
      // Transparent click-through fallback in HUD mode so PoE 2 input is never blocked
      return null;
    }

    return (
      <div className="flex h-screen w-screen items-center justify-center bg-[#0D0C0A] p-6 text-[#EDE5D5]">
        <div className="w-full max-w-[460px] rounded-[4px] border border-[#6E5D42] bg-[#161412] p-5 shadow-[0_24px_60px_rgba(0,0,0,0.88)]">
          <h1 className="font-display text-[18px] font-semibold text-[#F2E5C6]">
            Something Went Wrong
          </h1>
          <p className="mt-2 text-[12.5px] leading-relaxed text-[#C5BCB0]">
            ExileVault II hit an unexpected interface error. Your saved settings, stash history, and
            mapping data are safe.
          </p>
          <div className="mt-4 flex items-center gap-2">
            <button
              type="button"
              onClick={this.handleReload}
              className="rounded-[3px] border border-[#8C7653] bg-[#3E362A] px-3.5 py-1.5 text-[12px] font-semibold text-[#EDE5D5] transition-colors hover:bg-[#4F4332]"
            >
              Reload View
            </button>
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="rounded-[3px] border border-[#3B3328] bg-[#1F1C18] px-3 py-1.5 text-[12px] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              Restart Window
            </button>
          </div>
        </div>
      </div>
    );
  }
}
