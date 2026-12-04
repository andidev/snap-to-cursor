import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import App from "./App";
import PairWindow from "./PairWindow";
import Picker from "./screenshot/Picker";

// One page serves every window: the Mac app opens `index.html#pair` for "Connect a phone…" and
// `index.html?display=<id>#picker` for the screenshot picker on each display, and
// `index.html#editor` for the screenshot editor.
function page() {
  if (window.location.hash === "#pair") return <PairWindow />;
  // The editor itself comes later; until then its window stays empty.
  if (window.location.hash === "#editor") return null;
  if (window.location.hash === "#picker") {
    // The overlay window is transparent until the frozen image arrives.
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    const display = Number(new URLSearchParams(window.location.search).get("display"));
    return <Picker display={display} />;
  }
  return <App />;
}

createRoot(document.getElementById("root")!).render(<StrictMode>{page()}</StrictMode>);
