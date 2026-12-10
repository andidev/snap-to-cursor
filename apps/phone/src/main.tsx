import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import App from "./App";
import { Provider, loadTranslator, setActive } from "./i18n";

void loadTranslator(navigator.languages, window.location.search).then((translator) => {
  setActive(translator);
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <Provider translator={translator}>
        <App />
      </Provider>
    </StrictMode>,
  );
});
