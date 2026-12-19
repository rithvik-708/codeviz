import { useEffect, useState } from "react";
import { Route, Routes } from "react-router-dom";
import { api } from "./api";

export function Orders() {
  const [orders, setOrders] = useState([]);
  useEffect(() => {
    api.get("/orders").then((r) => setOrders(r.data));
  }, []);
  const cancel = (id: string) => api.post(`/orders/${id}/cancel`);
  return (
    <Routes>
      <Route path="/orders/:id" element={<pre>{JSON.stringify(orders)}</pre>} />
    </Routes>
  );
}
