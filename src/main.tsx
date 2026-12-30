import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./app.css";
import { blockBrowserKeys } from "./ui/ContextMenu";

if (!import.meta.env.DEV) blockBrowserKeys();

createRoot(document.getElementById("root")!).render(<App />);
