import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { ConfirmHost } from "../../../frontend/src/components/ConfirmDialog";
import "./index.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
    <ConfirmHost />
  </StrictMode>,
);
