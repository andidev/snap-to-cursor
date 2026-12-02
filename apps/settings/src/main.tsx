import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import App from "./App";
import PairWindow from "./PairWindow";

// One page serves both windows: the Mac app opens `index.html#pair` for "Connect a phone…".
const Page = window.location.hash === "#pair" ? PairWindow : App;

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Page />
  </StrictMode>,
);
