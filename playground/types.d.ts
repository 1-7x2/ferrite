export interface FerriteAutoFix {
  kind: string;
  description: string;
  line: number;
  col: number;
  end_line: number;
  end_col: number;
  replacement: string;
}

export interface FerriteDiagnostic {
  code: string;
  file: string;
  line: number;
  col: number;
  message: string;
  why: string;
  fix: string;
  rule: string;
  auto_fix?: FerriteAutoFix;
}

export type FerriteCompileResult =
  | { ok: true; rust: string }
  | { ok: false; error: FerriteDiagnostic; rendered: string };

export interface FerriteAutoFixResult {
  source: string;
  applied: string[];
  clean: boolean;
  error: FerriteDiagnostic | null;
}

declare global {
  interface Window {
    __FERRITE_WASM_B64?: string;
  }
}
