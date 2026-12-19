import { createRoot } from "react-dom/client";
import { createBrowserRouter, RouterProvider } from "react-router-dom";
import { Orders } from "./Orders";
import { Settings } from "./Settings";

const router = createBrowserRouter([
  { path: "/", element: <Orders /> },
  { path: "/settings", element: <Settings /> },
]);

createRoot(document.getElementById("root")!).render(<RouterProvider router={router} />);
