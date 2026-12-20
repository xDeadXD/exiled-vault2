import { PoeButton, PoePanel } from "@/components/poe2";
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
        <PoePanel variant="obsidian" className="w-full max-w-[460px]">
          <h1 className="font-display text-[18px] font-semibold text-[#F2E5C6]">
            Something Went Wrong
          </h1>
          <p className="mt-2 text-[12.5px] leading-relaxed text-[#C5BCB0]">
            ExileVault II hit an unexpected interface error. Your saved settings, stash history, and
            mapping data are safe.
          </p>
          <div className="mt-4 flex items-center gap-2">
            <PoeButton
              variant="bronze"
              onClick={this.handleReload}
            >
              Reload View
            </PoeButton>
            <PoeButton
              onClick={() => window.location.reload()}
            >
              Restart Window
            </PoeButton>
          </div>
        </PoePanel>
      </div>
    );
  }
}
