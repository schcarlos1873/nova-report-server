// Impressão das páginas já renderizadas do preview pela caixa de diálogo do navegador.
// Mesma regra do designer (../nova-report/apps/desktop/src/infra/print.ts):
// - cada página vira um <img> com o SVG (ids de glifos de páginas diferentes não colidem; <img> também não
//   executa script nem segue links do SVG, como no visualizador);
// - `@page` pede o tamanho real do relatório, sem margem do navegador;
// - `@media print` (styles.css) esconde o resto do portal.
// No navegador o `window.print()` funciona (no desktop é preciso o comando nativo do webview). A área de
// impressão é descartada no `afterprint` ou, se o navegador não o disparar, na impressão seguinte.

let previous: (() => void) | undefined;

export function printStyle(widthMm: number, heightMm: number): string {
  const mm = (n: number) => +n.toFixed(2);
  return `@page { size: ${mm(widthMm)}mm ${mm(heightMm)}mm; margin: 0; }`;
}

export async function printPages(pagesSvg: string[], widthMm: number, heightMm: number): Promise<void> {
  if (!pagesSvg.length) return;
  previous?.();

  const root = document.createElement("div");
  root.className = "print-root";
  root.setAttribute("aria-hidden", "true");
  const style = document.createElement("style");
  style.textContent = printStyle(widthMm, heightMm);

  const urls = pagesSvg.map((svg) => URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" })));
  const loads = urls.map((src) => {
    const img = document.createElement("img");
    img.alt = "";
    root.appendChild(img);
    return new Promise<void>((resolve) => {
      img.onload = img.onerror = () => resolve();
      img.src = src;
    });
  });

  const cleanup = () => {
    window.removeEventListener("afterprint", cleanup);
    document.body.classList.remove("printing");
    root.remove();
    style.remove();
    urls.forEach((u) => URL.revokeObjectURL(u));
    if (previous === cleanup) previous = undefined;
  };
  previous = cleanup;

  document.head.appendChild(style);
  document.body.appendChild(root);
  document.body.classList.add("printing");

  await Promise.all(loads);
  // um quadro para o navegador aplicar o layout antes de capturar a impressão
  await new Promise((r) => requestAnimationFrame(() => r(null)));
  window.addEventListener("afterprint", cleanup);
  try {
    window.print();
  } catch (e) {
    cleanup();
    throw e;
  }
}
