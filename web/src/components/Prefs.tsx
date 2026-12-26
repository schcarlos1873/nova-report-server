// Preferências de aparência (locais do navegador, mesmas chaves do designer):
// tema em controle segmentado com ícones (Claro · Escuro · Sistema) e idioma em lista logo abaixo.
import { LOCALES, setLocale, useLocale, useT, type Locale, type MessageKey } from "../i18n";
import { setTheme, useTheme, type ThemePref } from "../state/theme";
import { MonitorIcon, MoonIcon, SunIcon } from "./Icons";

const THEMES: { value: ThemePref; label: MessageKey; Icon: typeof SunIcon }[] = [
  { value: "light", label: "prefs.themeLight", Icon: SunIcon },
  { value: "dark", label: "prefs.themeDark", Icon: MoonIcon },
  { value: "system", label: "prefs.themeSystem", Icon: MonitorIcon },
];

export function Prefs({ className = "prefs" }: { className?: string }) {
  const t = useT();
  const locale = useLocale();
  const theme = useTheme();

  // radiogroup: setas movem a seleção (padrão WAI-ARIA)
  const onKey = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const i = THEMES.findIndex((x) => x.value === theme);
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const next = THEMES[(i + step + THEMES.length) % THEMES.length];
    setTheme(next.value);
    e.currentTarget.querySelector<HTMLButtonElement>(`[data-value="${next.value}"]`)?.focus();
  };

  return (
    <div className={className}>
      <div className="segmented" role="radiogroup" aria-label={t("prefs.theme")} onKeyDown={onKey}>
        {THEMES.map(({ value, label, Icon }) => (
          <button
            key={value}
            type="button"
            role="radio"
            data-value={value}
            aria-checked={theme === value}
            aria-label={t(label)}
            title={t(label)}
            tabIndex={theme === value ? 0 : -1}
            className={theme === value ? "active" : ""}
            onClick={() => setTheme(value)}
          >
            <Icon size={18} />
          </button>
        ))}
      </div>
      <select
        className="locale-select"
        aria-label={t("prefs.language")}
        title={t("prefs.language")}
        value={locale}
        onChange={(e) => setLocale(e.target.value as Locale)}
      >
        {LOCALES.map((l) => (
          <option key={l.value} value={l.value}>
            {l.label}
          </option>
        ))}
      </select>
    </div>
  );
}
