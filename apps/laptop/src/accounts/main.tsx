import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Appearance, useAppearance, useDocumentTheme } from "../ThemePicker";
import { Accounts } from "./index";
import "virtual:tailwind.css";

function App() {
  const appearance = useAppearance();
  useDocumentTheme(appearance.selected);
  return (
    <Appearance.Provider value={appearance}>
      <Accounts />
    </Appearance.Provider>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("Missing application root");
createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
