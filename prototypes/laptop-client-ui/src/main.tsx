import { Fragment, StrictMode, useState, type ComponentType, type PropsWithChildren } from "react";
import { createRoot } from "react-dom/client";
import { Appearance, useAppearance, useDocumentTheme } from "./ThemePicker";
import "virtual:tailwind.css";
import { Demo } from "./demo/Demo";
import { Everyday, type Role } from "./everyday";

function App({ Accounts }: { Accounts?: ComponentType<PropsWithChildren> }) {
  const [role, setRole] = useState<Role | null>(Accounts ? "laptop" : null);
  const [returning, setReturning] = useState(false);
  const laptop = useAppearance("laptop");
  const host = useAppearance("host");
  const appearance = role === "host" ? host : laptop;
  useDocumentTheme(appearance.selected);
  const Entry = Accounts ?? Fragment;

  return (
    <Appearance.Provider value={appearance}>
      <Entry>
        {role ? (
          <Everyday
            role={role}
            setRole={setRole}
            appearance={appearance}
            onDemo={() => {
              setReturning(true);
              setRole(null);
            }}
          />
        ) : (
          <Demo onOpen={setRole} returning={returning} />
        )}
      </Entry>
    </Appearance.Provider>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("Missing application root");
const client = createRoot(root);
// Vite eliminates this import (including the API and QR renderer) from the offline build.
if (import.meta.env.MODE === "accounts") {
  document.title = "Stream I/O";
  void import("./accounts").then(({ Accounts }) =>
    client.render(
      <StrictMode>
        <App Accounts={Accounts} />
      </StrictMode>,
    ),
  );
} else {
  client.render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
