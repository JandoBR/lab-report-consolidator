import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { loadStored } from "./lib/persist";
import "./index.css";

// The saved settings are read before mounting the interface, so it starts
// up with them already applied.
void loadStored().finally(() => {
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
});
