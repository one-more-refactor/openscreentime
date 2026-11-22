import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter } from "react-router-dom";
import { App } from "./App";
import { initTheme } from "./lib/theme";
import { setupToken } from "./lib/fragment";
// One humanist sans carries the whole product (brand/board.html); Space Mono
// survives only for literal secret codes.
import "@fontsource-variable/figtree/wght.css";
import "@fontsource/space-mono/400.css";
import "@fontsource/space-mono/700.css";
import "./theme.css";
import "./styles/family.css";
import "./styles/computers.css";
import "./styles/settings.css";
import "./styles/sign-in.css";
import "./styles/person.css";
import "./styles/focus.css";
import "./styles/kid.css";

// The first-run `/#setup=…` code leaves the address bar before the redirect
// to /login can drop it (kept for this tab in sessionStorage).
setupToken();

// Warm light by default for a brand-new visitor; any explicit prior choice
// (including "match my system") is respected.
initTheme();

const root = document.getElementById("root");
if (!root) throw new Error("#root not found");

createRoot(root).render(
  <StrictMode>
    <BrowserRouter>
      <App />
    </BrowserRouter>
  </StrictMode>,
);
