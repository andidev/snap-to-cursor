import { StrictMode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { createRoot } from "react-dom/client";
import "./index.css";
import App from "./App";
import { LanguageRoot } from "./i18n";
import PairWindow from "./PairWindow";
import Editor from "./screenshot/Editor";
import Picker from "./screenshot/Picker";
import Outline from "./recording/Outline";
import Ready from "./recording/Ready";
import RecPill from "./recording/RecPill";
import CardStack from "./card/Card";

// One page serves every window: the Mac app opens `index.html#pair` for "Connect a phone…" and
// `index.html?display=<id>#picker` for the screenshot picker on each display, and
// `index.html#editor` for the screenshot editor, and `#ready`, `#recpill` and `#outline` for the
// screen-recording controls, and `#editor?kind=video` for the recording editor, and `#card` for
// the capture cards in the corner.
function page() {
  // The recording controls and the cards are transparent windows: only what they draw shows.
  if (["#ready", "#recpill", "#outline", "#card"].includes(window.location.hash)) {
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    if (window.location.hash === "#ready") return <Ready />;
    if (window.location.hash === "#recpill") return <RecPill />;
    if (window.location.hash === "#card") return <CardStack />;
    return <Outline />;
  }
  if (window.location.hash === "#pair") return <PairWindow />;
  if (window.location.hash.split("?")[0] === "#editor") return <Editor />;
  if (window.location.hash === "#picker") {
    // The overlay window is transparent until the frozen image arrives.
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    const display = Number(new URLSearchParams(window.location.search).get("display"));
    return <Picker display={display} />;
  }
  return <App />;
}

// Anything the Content-Security-Policy blocks goes to the app's output, not just the console.
document.addEventListener("securitypolicyviolation", (e) => {
  console.error("CSP blocked", e.blockedURI, e.effectiveDirective);
  invoke("report_csp_violation", { directive: e.effectiveDirective, blocked: e.blockedURI }).catch(() => {});
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <LanguageRoot>{page()}</LanguageRoot>
  </StrictMode>,
);
