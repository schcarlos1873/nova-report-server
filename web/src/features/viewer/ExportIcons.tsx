// Ícones em contorno da barra do preview (imprimir e formatos de exportação). Mesmo desenho do designer
// (../nova-report/apps/desktop/src/features/preview/ExportIcons.tsx).
import type { ReactNode } from "react";
import type { ExportFormat } from "../../api/types";

const base = {
  width: 22,
  height: 22,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.6,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  "aria-hidden": true,
  focusable: false,
};

export function PrintIcon() {
  return (
    <svg {...base}>
      <path d="M7 9V3.5h10V9" />
      <rect x="3" y="9" width="18" height="8" rx="2" />
      <path d="M7 14h10v6.5H7z" />
      <path d="M17.5 12h.01" />
    </svg>
  );
}

/** Folha com canto dobrado. */
function Sheet({ children }: { children?: ReactNode }) {
  return (
    <svg {...base}>
      <path d="M14 2.5H6.5a1.5 1.5 0 0 0-1.5 1.5v16a1.5 1.5 0 0 0 1.5 1.5h11a1.5 1.5 0 0 0 1.5-1.5V7.5z" />
      <path d="M14 2.5v5h5" />
      {children}
    </svg>
  );
}

function SheetLabel({ text }: { text: string }) {
  return (
    <text
      x="12"
      y="17.6"
      textAnchor="middle"
      fontSize="5.2"
      fontWeight="700"
      fill="currentColor"
      stroke="none"
      fontFamily="system-ui, sans-serif"
    >
      {text}
    </text>
  );
}

export function ExportIcon({ format }: { format: ExportFormat }) {
  switch (format) {
    case "pdf":
      return (
        <Sheet>
          <SheetLabel text="PDF" />
        </Sheet>
      );
    case "csv":
      return (
        <Sheet>
          <path d="M8 11h8" />
          <SheetLabel text="CSV" />
        </Sheet>
      );
    case "xlsx":
      return (
        <Sheet>
          <rect x="8" y="11" width="8" height="7" rx="0.8" />
          <path d="M12 11v7M8 14.5h8" />
        </Sheet>
      );
    case "typst":
      return (
        <Sheet>
          <rect x="8" y="10.5" width="8" height="8" rx="1.2" />
          <path d="M10.3 12.8h3.4M12 12.8v3.6" />
        </Sheet>
      );
  }
}
