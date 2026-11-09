import React from "react";
import { Sun, Moon, Monitor, Circle, Sunset } from "lucide-react";
import { useTheme } from "../context/ThemeContext";

const OPTIONS = [
  { id: "light", label: "Tema claro", Icon: Sun },
  { id: "dark", label: "Tema escuro", Icon: Moon },
  { id: "auto", label: "Tema do sistema", Icon: Monitor },
  { id: "oled", label: "Tema OLED (preto puro)", Icon: Circle },
  { id: "sunset", label: "Tema sunset", Icon: Sunset },
];

export const ThemeToggle = ({ className = "" }) => {
  const { theme, setTheme } = useTheme();
  return (
    <div className={`theme-toggle ${className}`} role="radiogroup" aria-label="Tema">
      {OPTIONS.map(({ id, label, Icon }) => (
        <button
          key={id}
          type="button"
          role="radio"
          aria-checked={theme === id}
          aria-label={label}
          title={label}
          className={`theme-toggle-btn ${theme === id ? "active" : ""}`}
          onClick={() => setTheme(id)}
        >
          <Icon size={15} />
        </button>
      ))}
    </div>
  );
};
