import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/shell.css";
import "./styles/overview.css";
import "./styles/monitor.css";
import "./styles/usage.css";
import "./styles/model-table.css";
import "./styles/model.css";
import "./styles/inspector.css";
import "./styles/sessions.css";
import "./styles/network.css";
import "./styles/history.css";
import "./styles/settings.css";
import "./styles/capture.css";
import App from "./App";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
