import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { loadStored } from "./lib/persist";
import "./index.css";

// Los ajustes guardados se leen antes de montar la interfaz, para que arranque
// ya con ellos.
void loadStored().finally(() => {
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
});
